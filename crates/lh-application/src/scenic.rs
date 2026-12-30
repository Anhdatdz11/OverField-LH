//! What a scenic spot (`观景点`) gives the first time it is visited: four photos for the album.
//!
//! Sources: `Scenic.first_reward_i_d` names a pool of `Reward.world_level_pool` that holds the four
//! photos (game data). The owner's saves from the original server agree: every spot has all of its
//! photos or none. There a photo is held once, and a second time when the book it shows
//! (`collection_photo_data.collect_item`) was found too. That second one is picked up with
//! `CollectingReq` and does not belong here.
use crate::{
    ServiceError,
    handlers::{
        item_ops::{BatchInventoryRepository, GrantOutcome, grant_items, resolve_reward},
        progression::ProgressionRepository,
    },
};
use lh_catalog::Catalog;
use lh_types::PlayerId;
use serde_json::Value;

/// `Item.new_bag_item_tag` of everything in the album.
const ALBUM: i32 = 6;

/// The first reward of a spot. Photos the player already holds are left out: an imported save can
/// have them without the record of the visit.
async fn first_reward(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    scenic_id: u32,
    level: u32,
) -> Result<Vec<(u32, u32)>, ServiceError> {
    let Some(reward_id) = catalog
        .scenic_row(scenic_id)
        .and_then(|row| row.get("first_reward_i_d").and_then(Value::as_u64))
        .and_then(|id| u32::try_from(id).ok())
        .filter(|&id| id != 0)
    else {
        return Ok(Vec::new());
    };
    let Some(items) = resolve_reward(tx, catalog, player, reward_id, level).await? else {
        // Still counts as visited: quests and the map progress wait for it.
        tracing::warn!(scenic_id, reward_id, "scenic spot has no usable reward");
        return Ok(Vec::new());
    };
    let mut wanted = Vec::with_capacity(items.len());
    for (item_id, count) in items {
        if catalog.item_tag(item_id) != Some(ALBUM) || !tx.owns_reward_item(player, item_id).await?
        {
            wanted.push((item_id, count));
        }
    }
    Ok(wanted)
}

pub async fn grant_first_visit(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    scenic_id: u32,
) -> Result<GrantOutcome, ServiceError> {
    let (level, _) = tx.player_level_and_exp(player).await?;
    let items = first_reward(tx, catalog, player, scenic_id, level).await?;
    grant_items(tx, catalog, player, &items).await
}

/// Gives the photos of spots that were visited while the server could not yet read their
/// pool. Runs at login. Only missing photos are added, so running it again changes nothing.
pub async fn give_missing_photos(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<usize, ServiceError> {
    let (level, _) = tx.player_level_and_exp(player).await?;
    let mut missing = Vec::new();
    for scenic_id in tx.completed_scenic_ids(player).await? {
        let items = first_reward(tx, catalog, player, scenic_id, level).await?;
        missing.extend(
            items
                .into_iter()
                .filter(|&(id, _)| catalog.item_tag(id) == Some(ALBUM)),
        );
    }
    grant_items(tx, catalog, player, &missing).await?;
    Ok(missing.len())
}
