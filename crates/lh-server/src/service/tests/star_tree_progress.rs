//! The star tree (`星云树`) hands out star symbols for tasks in each world. These tests check that
//! the tasks count, against the counts the original server sent for the owner's account.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    boot::{Query, Reply},
    handlers::{
        ability_systems::AbilitySystems, exploration::Exploration,
        progression::ProgressionRepository,
    },
    ports::{CommandContext, Repository, UnitOfWork},
    progress_engine::{consume, producer_supported, settle_world_progress_tx},
};
use std::collections::{BTreeMap, BTreeSet};

const PLAYER: PlayerId = PlayerId(42);
const FINDS: [u32; 8] = [91, 92, 93, 94, 95, 97, 98, 100];

fn star_tree_tasks(catalog: &lh_catalog::Catalog) -> Vec<(u32, u32, u32, u64)> {
    let mut tasks = Vec::new();
    for page in catalog.rows("MoonStone", "stone_reward_quest_data") {
        for entry in page["stone_reward_quest_data_group_info"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(id) = entry["achieve_condition_i_d"].as_u64() else {
                continue;
            };
            let row = catalog.achieve_row(id as u32).unwrap();
            tasks.push((
                id as u32,
                row["new_achieve_condition"].as_u64().unwrap() as u32,
                row["param"][0].as_u64().unwrap_or(0) as u32,
                row["count_param"].as_u64().unwrap(),
            ));
        }
    }
    tasks
}

async fn stored(rig: &Rig, achieve: u32) -> u64 {
    let mut tx = rig.store.begin().await.unwrap();
    let row = tx.get_achieve(PLAYER, achieve).await.unwrap();
    tx.rollback().await.unwrap();
    row.map_or(0, |row| row.count)
}

async fn tell(rig: &Rig, key: &str, event: ProgressEvent) {
    let mut tx = rig.store.begin().await.unwrap();
    let ctx = CommandContext {
        store: &rig.store,
        player: PLAYER,
        room: lh_domain::scene::SceneRoom {
            scene_id: 1,
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        },
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        request_key: key,
        dungeon_return: None,
        catalog: &rig.catalog.0,
        clock: &rig.clock,
    };
    consume(&mut tx, &ctx, key, vec![event]).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn star_tree_tasks_count_and_pay() {
    let rig = Rig::new(load_cn_catalog(), 1_793_500_000_000, 902).await;
    let catalog = &rig.catalog.0;
    let tasks = star_tree_tasks(catalog);
    assert_eq!(tasks.len(), 445);
    for (id, kind, ..) in &tasks {
        assert!(producer_supported(*kind), "{id} waits for condition {kind}");
    }
    // The easiest task of a kind in the first world.
    let first = |kind: u32| {
        tasks
            .iter()
            .filter(|task| (task.1, task.2) == (kind, 1))
            .min_by_key(|task| task.3)
            .map(|task| (task.0, task.3))
            .unwrap()
    };

    // Picking things up, through the real request.
    let of_kind = |kind: u32| {
        catalog
            .collection_item_ids_of_type(kind)
            .into_iter()
            .filter(|&id| {
                lh_catalog::Catalog::collection_region_scene(id) == Some(1)
                    && catalog.can_collect_in_scene(1, id)
            })
            .collect::<Vec<_>>()
    };
    let pick = |item_id: u32| {
        let rig = &rig;
        async move {
            let out = rig
                .run(
                    Exploration,
                    1,
                    cmd::COLLECTING_REQ,
                    &format!("pick-{item_id}"),
                    &pb::CollectingReq { item_id },
                )
                .await;
            assert_eq!(out.reply.status, OK, "{item_id}");
            out
        }
    };
    for (condition, kind) in [(91, 1), (98, 2), (93, 4), (100, 5), (92, 6), (95, 8)] {
        let (task, _) = first(condition);
        let items = of_kind(kind);
        let out = pick(items[0]).await;
        assert!(
            out.notices
                .iter()
                .any(|notice| notice.msg_id == cmd::ACHIEVE_NOTICE),
            "{condition} is announced"
        );
        pick(items[1]).await;
        assert_eq!(stored(&rig, task).await, 2, "{condition}");
    }

    // A photo counts once the book it shows is found, in either order.
    let photos: Vec<(u32, u32)> = catalog
        .rows("CollectionItem", "collection_photo_data")
        .iter()
        .filter_map(|row| {
            Some((
                u32::try_from(row["i_d"].as_u64()?).ok()?,
                u32::try_from(row["collect_item"].as_u64()?).ok()?,
            ))
        })
        .filter(|&(photo, book)| {
            catalog.can_collect_in_scene(1, photo) && catalog.can_collect_in_scene(1, book)
        })
        .collect();
    let (photo_task, _) = first(97);
    pick(photos[0].0).await;
    assert_eq!(stored(&rig, photo_task).await, 0);
    pick(photos[0].1).await;
    assert_eq!(stored(&rig, photo_task).await, 1);
    pick(photos[1].1).await;
    assert_eq!(stored(&rig, photo_task).await, 1);
    pick(photos[1].0).await;
    assert_eq!(stored(&rig, photo_task).await, 2);
    assert_eq!(stored(&rig, first(94).0).await, 2, "both books");

    // Work done in a world counts there and nowhere else.
    let gather = |scene_id, tool| ProgressEvent::Gathered {
        scene_id,
        tool,
        items: vec![(2001, 3)],
    };
    let kill = |scene_id, dungeon_id| ProgressEvent::MonsterKilled {
        scene_id,
        dungeon_id,
        monster_id: 1204,
    };
    for (condition, event, elsewhere) in [
        (107, gather(1, 0), gather(2, 0)),
        (110, gather(1, 1), gather(1, 2)),
        (109, gather(1, 2), gather(1, 1)),
        (108, gather(1, 3), gather(2, 3)),
        (111, gather(1, 4), gather(1, 3)),
        (106, kill(1, None), kill(1, Some(11_101))),
    ] {
        let (task, _) = first(condition);
        let before = stored(&rig, task).await;
        tell(&rig, &format!("else-{condition}"), elsewhere).await;
        assert_eq!(stored(&rig, task).await, before, "{condition} elsewhere");
        tell(&rig, &format!("here-{condition}"), event).await;
        assert_eq!(stored(&rig, task).await, before + 1, "{condition}");
    }
    let cleared = |dungeon_id| ProgressEvent::DungeonCleared {
        dungeon_id,
        abyss_season_id: None,
        run_id: "run".into(),
        duration: lh_types::DurationMs(1),
        stars: 0,
    };
    let (space, _) = first(105);
    tell(&rig, "space-1", cleared(11_101)).await;
    tell(&rig, "space-2", cleared(11_101)).await;
    tell(&rig, "space-3", cleared(220_101)).await;
    assert_eq!(
        stored(&rig, space).await,
        2,
        "repeats count, training does not"
    );

    // A finished task pays its star symbol once.
    let (task, goal) = first(108);
    let claim = |key: &'static str| {
        let rig = &rig;
        async move {
            rig.run(
                AbilitySystems,
                1,
                cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
                key,
                &pb::AbilityBadgeAchieveRewardReq {
                    achieve_ids: vec![task],
                },
            )
            .await
            .reply
            .status
        }
    };
    assert_ne!(claim("early").await, OK);
    for n in stored(&rig, task).await..goal {
        tell(&rig, &format!("insect-{n}"), gather(1, 3)).await;
    }
    assert_eq!(claim("paid").await, OK);
    assert_ne!(claim("again").await, OK);

    // The star tree screen reads the same numbers after logging in again.
    let reply = lh_application::boot::read(&rig.store, catalog, PLAYER, Query::Badges(0))
        .await
        .unwrap();
    let Reply::AbilityBadgeListRsp(list) = reply else {
        panic!("wrong reply")
    };
    let shown: BTreeMap<u32, u64> = list
        .ability_badge_achieves
        .iter()
        .map(|row| (row.achieve_id, row.count))
        .collect();
    assert_eq!(shown.get(&task), Some(&goal));
    assert_eq!(shown.get(&space), Some(&2));
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn star_tree_counts_match_the_original_server() {
    let catalog = load_cn_catalog().0;
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("canonical.sqlite3");
    std::fs::copy(std::env::var_os("LH_TEST_CANONICAL_SAVE").unwrap(), &copy).unwrap();
    let store = SqliteStore::open(&copy, 4).await.unwrap();
    let player = PlayerId(8_150_155);
    let mut tx = store.begin().await.unwrap();
    let original = tx.imported_star_tree_counts(player).await.unwrap();
    assert_eq!(original.len(), 436);
    let section = tx
        .read_retained_section(player, "m1_boot_v1_2.collected_items")
        .await
        .unwrap()
        .unwrap();
    let section: serde_json::Value = serde_json::from_str(&section).unwrap();
    let owned: BTreeSet<u32> = section["itemIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap() as u32)
        .collect();
    let finds = catalog.world_finds(&owned);
    let mut compared = 0;
    for (id, kind, world, goal) in star_tree_tasks(&catalog) {
        let Some(&count) = original.get(&id).filter(|_| FINDS.contains(&kind)) else {
            continue;
        };
        let found = finds.get(&(kind, world)).copied().unwrap_or(0).min(goal);
        assert_eq!(found, count, "{id}: condition {kind} in world {world}");
        compared += 1;
    }
    assert_eq!(compared, 175);

    // The first login stores those counts, so new progress goes on from them.
    settle_world_progress_tx(&mut tx, &catalog, player, 1)
        .await
        .unwrap();
    for (id, kind, _, goal) in star_tree_tasks(&catalog) {
        let Some(&count) = original.get(&id) else {
            continue;
        };
        let row = tx.get_achieve(player, id).await.unwrap();
        assert_eq!(
            row.as_ref().map_or(0, |row| row.count),
            count,
            "{id}/{kind}"
        );
        assert_eq!(row.is_some_and(|row| row.finished), count >= goal, "{id}");
    }
    tx.commit().await.unwrap();
    store.close().await;
}
