//! Gives strengthened gear its base stats back. Owner's decision, 2026-12-27.
//!
//! Versions before W6.0.0 added the strength bonus to the stored main stat, although the client adds
//! it by itself. See `Catalog::base_before_strength_bonus` for how the old value is found.
use crate::{
    ServiceError, handlers::character_and_equipment::CharacterEquipmentRepository,
    ports::Repository,
};
use lh_catalog::Catalog;
use lh_types::PlayerId;
use serde_json::Value;

/// Returns how many pieces were repaired. Repaired gear is in range, so a second run does nothing.
pub async fn restore_base_stats_tx(
    tx: &mut (impl CharacterEquipmentRepository + Repository),
    catalog: &Catalog,
    player: PlayerId,
) -> Result<usize, ServiceError> {
    let mut repaired = 0;
    for (instance_id, mut gear) in tx.load_all_gear_map(player).await? {
        let weapon = gear.gear_category.eq_ignore_ascii_case("weapon");
        if !weapon && !gear.gear_category.eq_ignore_ascii_case("armor") {
            continue;
        }
        // Weapons from redemption codes have stats of their own.
        if gear.main_stats.get("gift").is_some() {
            continue;
        }
        let stat = |key: &str| {
            gear.main_stats
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
        };
        let key = if weapon {
            "attack"
        } else {
            "main_property_val"
        };
        let (Some(stored), Some(strength_level)) = (stat(key), stat("strength_level")) else {
            continue;
        };
        let Some(base) = catalog.base_before_strength_bonus(
            weapon,
            gear.config_id,
            gear.level,
            stat("main_property_type").unwrap_or(0),
            strength_level,
            stored,
        ) else {
            continue;
        };
        gear.main_stats[key] = base.into();
        tx.update_gear_stats_and_rank(
            player,
            instance_id,
            gear.rank,
            gear.locked,
            &gear.main_stats,
        )
        .await?;
        tracing::info!(
            player = player.0,
            instance_id,
            stored,
            base,
            "gear stat repaired"
        );
        repaired += 1;
    }
    Ok(repaired)
}
