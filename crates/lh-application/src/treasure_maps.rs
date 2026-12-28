//! Treasure maps: where each one leads, and what digging there gives.
//!
//! The client shows the place that the server put in the map: a scene and one of the ordinary
//! gathering points of that scene (`GatheringSystem.InitTreasureMap`). It names the map by its own
//! number when it digs, not by its item.

use std::collections::BTreeMap;

use lh_catalog::{Catalog, RewardPoolRef, reward_entropy};
use lh_types::PlayerId;

use crate::{ServiceError, handlers::item_ops::BatchInventoryRepository, ports::StoreError};

/// The most maps of one kind that get a place, which is also the most that the bag shows.
const MOST_PLACED: i64 = 1_000;

/// One owned map and the gathering point it leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreasureMap {
    pub instance_id: u32,
    pub item_id: u32,
    pub scene_id: u32,
    pub point_index: u32,
}

/// Makes the placed maps of one item match the number the player owns, and returns the new ones.
///
/// How the original server chose a place is not known. This project picks one point at random among
/// the scenes the player has opened, because the client refuses to go to any other scene.
pub async fn place_maps(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    item_id: u32,
) -> Result<Vec<TreasureMap>, ServiceError> {
    let owned = tx.stackable_balance(player, item_id).await?;
    let owned = usize::try_from(owned.clamp(0, MOST_PLACED)).unwrap_or(0);
    let mut placed = tx.treasure_maps(player).await?;
    placed.retain(|map| map.item_id == item_id);
    for extra in placed.iter().skip(owned) {
        tx.remove_treasure_map(player, extra.instance_id).await?;
    }
    if placed.len() >= owned {
        return Ok(Vec::new());
    }
    let quests = tx.quest_statuses(player).await?;
    let mut points = BTreeMap::new();
    for scene in catalog.treasure_map_scenes(&quests) {
        let found = catalog.scene_gather_indices(scene);
        if !found.is_empty() {
            points.insert(scene, found);
        }
    }
    let scenes: Vec<_> = points.iter().collect();
    let mut added = Vec::new();
    for _ in placed.len()..owned {
        let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        let (scene_id, point_index) = pick(&scenes, reward_entropy(seed, 0))
            .and_then(|(scene, points)| Some((**scene, *pick(points, reward_entropy(seed, 1))?)))
            .unwrap_or_default();
        added.push(
            tx.add_treasure_map(player, item_id, scene_id, point_index)
                .await?,
        );
    }
    Ok(added)
}

/// Places every map of the bag. Runs at login, so that maps of older saves get a place too.
pub async fn place_all_maps(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError> {
    for item_id in catalog.treasure_map_items() {
        place_maps(tx, catalog, player, item_id).await?;
    }
    Ok(())
}

/// What a dig gives, as `(item, amount)`.
///
/// Known from the game's data (`Reward.json`): the pools below. Nothing else in the data names
/// them, and they are exactly what the item texts and the public wiki promise ("可能获得家具碎片、
/// 器皿碎片、书籍章节等内容"): furniture fragments, utensil fragments, book chapters, and clods and
/// broken shards when nothing is found.
///
/// Not known, so chosen by the project's owner: every kind of find is equally likely, a normal map
/// gives 2 fragments and an advanced one 12, all of one kind, and a chapter always comes alone.
pub fn dig_find(
    catalog: &Catalog,
    map_item: u32,
    success: bool,
    player_level: u32,
    seed: u64,
) -> Option<(u32, u32)> {
    const NOTHING_FOUND: [(u32, u32); 2] = [(7_000_010, 1), (7_000_060, 1)];
    const NORMAL: [(u32, u32); 3] = [(7_000_030, 2), (7_000_040, 2), (7_000_050, 1)];
    const ADVANCED: [(u32, u32); 3] = [(7_000_080, 12), (7_000_090, 12), (7_000_100, 1)];
    let finds: &[(u32, u32)] = match (success, map_item) {
        (false, _) => &NOTHING_FOUND,
        (true, 5_070_002) => &ADVANCED,
        (true, _) => &NORMAL,
    };
    let &(pool, amount) = pick(finds, reward_entropy(seed, 1))?;
    let items = catalog.reward_specs(RewardPoolRef::Items(pool), player_level)?;
    Some((pick(&items, reward_entropy(seed, 2))?.item_id, amount))
}

fn pick<T>(from: &[T], roll: u64) -> Option<&T> {
    let count = u64::try_from(from.len()).ok().filter(|&count| count > 0)?;
    from.get(usize::try_from(roll % count).ok()?)
}
