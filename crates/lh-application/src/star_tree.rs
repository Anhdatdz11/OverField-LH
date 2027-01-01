//! Star tree (`星云树`) rewards: who may have them, and what older versions still owe.
//!
//! Up to W6.2.1 a finished task gave one prayer stone instead of the star symbol the screen shows,
//! and a finished page gave the same stone instead of its ten limited tickets. Those requests are
//! kept under their own names, so what each of them still owes is known exactly.
use crate::{
    MutationEffect, ServiceError,
    handlers::{
        ability_systems::{AbilitySystemsRepository, BadgePageRow},
        item_ops::grant_items,
    },
};
use lh_catalog::Catalog;
use lh_proto::pb;
use lh_types::PlayerId;
use prost::Message;
use std::collections::{BTreeMap, BTreeSet};

pub const TASK_CLAIM: &str = "star_task_reward";
pub const CORE_CLAIM: &str = "star_core_reward";
const OLD_TASK_CLAIM: &str = "badge_achieve_reward";
const OLD_CORE_CLAIM: &str = "badge_page_reward";

/// The screen offers the core reward once every node of the page is active.
pub fn page_finished(catalog: &Catalog, page: &BadgePageRow) -> bool {
    let active: BTreeSet<_> = page.active_box_ids.iter().collect();
    catalog
        .star_page_size(page.page_id)
        .is_some_and(|size| active.len() >= size)
}

/// Gives what older versions left out. Runs at login; each task and each page is paid once. The
/// prayer stones they gave instead stay with the player.
pub async fn give_owed_rewards(
    tx: &mut impl AbilitySystemsRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<BTreeMap<u32, u32>, ServiceError> {
    let mut owed = BTreeMap::<u32, u32>::new();
    let mut tasks = BTreeSet::new();
    for payload in tx.past_requests(player, OLD_TASK_CLAIM).await? {
        if let Ok(request) = pb::AbilityBadgeAchieveRewardReq::decode(payload.as_slice()) {
            tasks.extend(request.achieve_ids);
        }
    }
    for task in tasks {
        // A request could name tasks that were not finished yet. Those are still to be claimed.
        let Some(symbol) = catalog.star_task_symbol(task) else {
            continue;
        };
        if !tx
            .get_achieve(player, task)
            .await?
            .is_some_and(|row| row.rewarded)
        {
            continue;
        }
        if tx
            .claim(player, &format!("star-task-owed:{task}"), "star_owed", b"")
            .await?
            == MutationEffect::Applied
        {
            *owed.entry(symbol).or_default() += 1;
        }
    }
    let mut pages = BTreeSet::new();
    for payload in tx.past_requests(player, OLD_CORE_CLAIM).await? {
        if let Ok(request) = pb::AbilityBadgePageRewardReq::decode(payload.as_slice()) {
            pages.insert(request.page);
        }
    }
    for page in pages {
        let Some(reward) = catalog.star_core_reward(page) else {
            continue;
        };
        if !tx
            .load_badge_page(player, page)
            .await?
            .is_some_and(|row| row.is_rewarded && page_finished(catalog, &row))
        {
            continue;
        }
        if tx
            .claim(player, &format!("star-core-owed:{page}"), "star_owed", b"")
            .await?
            == MutationEffect::Applied
        {
            for (item, count) in reward {
                *owed.entry(item).or_default() += count;
            }
        }
    }
    let items: Vec<_> = owed.iter().map(|(&item, &count)| (item, count)).collect();
    grant_items(tx, catalog, player, &items).await?;
    Ok(owed)
}
