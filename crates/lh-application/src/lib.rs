#![forbid(unsafe_code)]
// A dropped `MutationEffect` means a repeated request runs twice.
#![deny(clippy::let_underscore_must_use)]

pub mod abyss_rank;
pub mod archaeology;
pub mod boot;
pub mod canonical;
pub mod character_projection;
pub mod dungeon_chest;
mod easter_eggs;
pub mod equipment;
pub mod gear_repair;
pub mod handlers;
mod json_strict;
pub mod layout;
pub mod newcomer;
pub mod onboarding;
pub mod ports;
pub mod progress_engine;
pub mod scenic;
pub mod settlement;
pub mod star_tree;
pub mod starter;
pub mod state;
pub mod treasure_maps;

#[cfg(test)]
mod tests;

use lh_domain::{DomainError, Placement, Profile, Sign};
use lh_types::{PlayerId, SceneId, UidAllocationError, UidPolicy, UidTier, WorldLevelWire};
use ports::{CatalogProvider, Repository, StoreError, UnitOfWork};

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error(transparent)]
    Uid(#[from] UidAllocationError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    DungeonReward(#[from] lh_catalog::DungeonRewardError),
}

pub struct ProvisionPlayer {
    pub account_type: u32,
    pub sdk_uid: String,
    pub player: PlayerId,
    pub name: String,
    pub tier: UidTier,
    pub world_level: WorldLevelWire,
    pub scene: SceneId,
    pub utc: String,
}

pub async fn provision(
    store: &impl UnitOfWork,
    catalog: &impl CatalogProvider,
    rng: &mut (impl ports::UidRandom + Send),
    command: ProvisionPlayer,
) -> Result<Profile, ServiceError> {
    let mut tx = store.begin().await?;
    let result = allocate_profile(&mut tx, catalog, rng, &command).await;
    finish(tx, result).await
}

async fn allocate_profile(
    tx: &mut impl Repository,
    catalog: &impl CatalogProvider,
    rng: &mut (impl ports::UidRandom + Send),
    command: &ProvisionPlayer,
) -> Result<Profile, ServiceError> {
    let mut collided = std::collections::BTreeSet::new();
    loop {
        let mut labels = tx.occupied_labels().await?;
        labels.extend(&collided);
        let label = UidPolicy::allocate(
            command.tier,
            &command.name,
            &labels,
            catalog.forbidden_labels(),
            rng,
        )?;
        let profile = Profile::new(
            command.player,
            label,
            command.tier,
            command.name.to_owned(),
            command.world_level,
            command.scene,
        )?;
        if tx
            .insert_profile(
                &profile,
                command.account_type,
                &command.sdk_uid,
                &command.utc,
            )
            .await?
        {
            return Ok(profile);
        }
        collided.insert(label);
    }
}

/// Whether a request key was claimed now or on an earlier delivery. Handlers
/// must branch on it; see `settlement::recorded` for the shared path.
#[must_use = "a repeated request must not run its mutation again"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MutationEffect {
    Applied,
    AlreadyApplied,
}

pub async fn change_sign(
    store: &impl UnitOfWork,
    player: PlayerId,
    request_key: &str,
    value: String,
) -> Result<MutationEffect, ServiceError> {
    let sign = Sign::new(value)?;
    let mut tx = store.begin().await?;
    let result = async {
        let effect = tx
            .claim(player, request_key, "change-sign", sign.as_str().as_bytes())
            .await?;
        if effect == MutationEffect::Applied {
            tx.update_sign(player, &sign).await?;
        }
        Ok(effect)
    }
    .await;
    finish(tx, result).await
}

pub async fn place_furniture(
    store: &impl UnitOfWork,
    player: PlayerId,
    request_key: &str,
    placement: Placement,
    rules: &dyn layout::FurnitureRules,
) -> Result<MutationEffect, ServiceError> {
    let change = layout::edit_layout(
        store,
        player,
        request_key,
        layout::LayoutEdit::Place(placement),
        rules,
    )
    .await?;
    Ok(if change.replay {
        MutationEffect::AlreadyApplied
    } else {
        MutationEffect::Applied
    })
}

async fn finish<T>(
    tx: impl Repository,
    result: Result<T, ServiceError>,
) -> Result<T, ServiceError> {
    match result {
        Ok(value) => {
            tx.commit().await?;
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await?;
            Err(error)
        }
    }
}
