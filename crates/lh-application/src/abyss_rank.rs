//! The ranking of the Abyss, and the title beside a player's name that comes with it.
//!
//! The rules are the client's own guide (`String_Simplified` 1004, "深渊排名指南"): each difficulty
//! ranks the total time of the three distortion zones of a season, the challenge ranks its own
//! stage, and the first 50 of the highest difficulty wear a title. The players of the original
//! server are gone, so the ranking holds the players of this server only.

use lh_catalog::{ABYSS_REGULAR_SEASON_ID, Catalog};
use lh_proto::pb::AbyssRankType;
use lh_types::PlayerId;

use crate::{
    handlers::combat_and_dungeon::{AbyssEntryRow, AbyssRankPlayer, CombatDungeonReader},
    ports::StoreError,
};

/// The last place with a title. The client has an icon for 1, 2, 3, 4-10, 11-20 and 21-50
/// (`UnitUISystem.ShowName`) and shows none for any other number.
const LAST_TITLE: usize = 50;

/// Stages whose best times add up to the result of one ranking.
pub fn ranked_stages(catalog: &Catalog, season: u32, bonus: i32) -> Vec<u32> {
    let challenge = bonus == AbyssRankType::Challenge as i32;
    catalog
        .abyss_stage_entries(season)
        .into_iter()
        .filter_map(|(id, is_challenge)| (is_challenge == challenge).then_some(id))
        .collect()
}

/// Everyone who has cleared all stages of a ranking, fastest first.
pub fn standings(
    stages: &[u32],
    bonus: i32,
    records: Vec<(AbyssRankPlayer, Vec<AbyssEntryRow>)>,
) -> Vec<(u32, AbyssRankPlayer)> {
    if stages.is_empty() {
        return Vec::new();
    }
    let mut list: Vec<_> = records
        .into_iter()
        .filter_map(|(player, entries)| {
            let total = stages.iter().try_fold(0_u32, |sum, &stage| {
                let best = entries
                    .iter()
                    .filter(|entry| entry.dungeon_id == stage && entry.bonus_type == bonus)
                    .map(|entry| entry.finish_time)
                    .filter(|&time| time > 0)
                    .min()?;
                sum.checked_add(best)
            })?;
            Some((total, player))
        })
        .collect();
    list.sort_by_key(|(total, player)| (*total, player.id));
    list
}

/// The place that a player's title shows, or 0 without a title. A player can hide it.
pub async fn title_rank(
    store: &impl CombatDungeonReader,
    catalog: &Catalog,
    player: PlayerId,
    now_secs: i64,
) -> Result<u32, StoreError> {
    // The highest difficulty (极限) is the one that gives no bonus.
    let bonus = AbyssRankType::Bonus0 as i32;
    let season = catalog.abyss_active_season_id(now_secs);
    let stages = ranked_stages(catalog, season, bonus);
    if season == ABYSS_REGULAR_SEASON_ID || stages.is_empty() {
        return Ok(0);
    }
    let records = store.abyss_rank_candidates(season).await?;
    let place = standings(&stages, bonus, records)
        .into_iter()
        .take(LAST_TITLE)
        .position(|(_, ranked)| ranked.id == player && !ranked.hides_rank);
    Ok(place
        .and_then(|index| u32::try_from(index + 1).ok())
        .unwrap_or(0))
}
