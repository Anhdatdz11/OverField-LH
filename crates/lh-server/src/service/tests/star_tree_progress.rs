//! The star tree (`星云树`) hands out star symbols for tasks in each world. These tests check that
//! the tasks count, against the counts the original server sent for the owner's account.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    boot::{Query, Reply},
    handlers::{
        ability_systems::{AbilitySystems, AbilitySystemsRepository, BadgePageRow},
        exploration::Exploration,
        progression::{AchieveRow, ProgressionRepository},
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

/// Item and amount of every line a reward window shows.
fn shown(items: &[pb::ItemDetail]) -> Vec<(u32, i64)> {
    items
        .iter()
        .filter_map(|detail| match detail.main_item.as_ref()?.item.as_ref()? {
            pb::item_info::Item::BaseItem(item) => Some((item.item_id, item.num)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn every_claimed_task_pays_one_symbol_of_its_own_world() {
    let rig = Rig::new(load_cn_catalog(), 1_793_500_000_000, 903).await;
    for (n, worlds) in [
        vec![(1, 1)],
        vec![(1, 3)],
        vec![(5, 4)],
        vec![(1, 2), (2, 3)],
    ]
    .into_iter()
    .enumerate()
    {
        let mut ids = Vec::new();
        let mut before = Vec::new();
        for &(world, tasks) in &worlds {
            // Tasks of earlier rounds are claimed already and may not pay again.
            let done = rig.balance(300 + world).await as usize;
            let all = finish_tasks_after(&rig, world, done, tasks).await;
            ids.extend(all);
            before.push(done as i64);
        }
        let stones = rig.balance(125).await;
        let out = rig
            .run(
                AbilitySystems,
                1,
                cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
                &format!("claim-{n}"),
                &pb::AbilityBadgeAchieveRewardReq {
                    achieve_ids: ids.clone(),
                },
            )
            .await;
        assert_eq!(out.reply.status, OK);
        let rsp = pb::AbilityBadgeAchieveRewardRsp::decode(&*out.reply.payload).unwrap();
        assert_eq!(rsp.achieve_ids, ids);
        let expected: Vec<_> = worlds
            .iter()
            .map(|&(world, tasks)| (300 + world, tasks as i64))
            .collect();
        assert_eq!(shown(&rsp.items), expected);
        for (&(world, tasks), before) in worlds.iter().zip(before) {
            assert_eq!(rig.balance(300 + world).await, before + tasks as i64);
        }
        assert_eq!(rig.balance(125).await, stones, "no prayer stone");
    }
}

/// Finishes `n` tasks of a world, after the first `done`, without claiming them.
async fn finish_tasks_after(rig: &Rig, world: u32, done: usize, n: usize) -> Vec<u32> {
    let catalog = &rig.catalog.0;
    let ids: Vec<_> = star_tree_tasks(catalog)
        .into_iter()
        .map(|task| task.0)
        .filter(|&id| catalog.star_task_symbol(id) == Some(300 + world))
        .skip(done)
        .take(n)
        .collect();
    assert_eq!(ids.len(), n);
    let mut tx = rig.store.begin().await.unwrap();
    for &achieve_id in &ids {
        let row = AchieveRow {
            achieve_id,
            count: u64::from(catalog.achieve_count_param(achieve_id)),
            finished: true,
            finish_time: 1,
            rewarded: false,
        };
        tx.upsert_achieve(PLAYER, &row).await.unwrap();
    }
    tx.commit().await.unwrap();
    ids
}

fn page_nodes(catalog: &lh_catalog::Catalog, page: u32) -> Vec<u32> {
    (1..200)
        .filter(|&box_id| catalog.star_node_rewards(page, box_id).is_some())
        .collect()
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_finished_page_pays_the_ten_tickets_it_shows() {
    let rig = Rig::new(load_cn_catalog(), 1_793_500_000_000, 904).await;
    let catalog = &rig.catalog.0;
    let nodes = page_nodes(catalog, 1);
    assert_eq!(nodes.len(), catalog.star_page_size(1).unwrap());
    for (active, tickets) in [(&nodes[..1], 0), (&nodes[1..], 0), (&nodes[..], 10)] {
        let mut tx = rig.store.begin().await.unwrap();
        let page = BadgePageRow {
            page_id: 1,
            is_rewarded: false,
            active_box_ids: active.to_vec(),
        };
        tx.save_badge_page(PLAYER, &page).await.unwrap();
        tx.commit().await.unwrap();
        let before = (rig.balance(110).await, rig.balance(125).await);
        let out = rig
            .run(
                AbilitySystems,
                1,
                cmd::ABILITY_BADGE_PAGE_REWARD_REQ,
                &format!("core-{}", active.len()),
                &pb::AbilityBadgePageRewardReq { page: 1 },
            )
            .await;
        assert_eq!(
            out.reply.status == OK,
            tickets > 0,
            "{} nodes",
            active.len()
        );
        let rsp = pb::AbilityBadgePageRewardRsp::decode(&*out.reply.payload).unwrap();
        let expected: &[_] = if tickets > 0 { &[(110, tickets)] } else { &[] };
        assert_eq!(shown(&rsp.items), expected);
        assert_eq!(rig.balance(110).await, before.0 + tickets);
        assert_eq!(rig.balance(125).await, before.1, "no prayer stone");
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn what_older_versions_left_out_is_given_once() {
    let rig = Rig::new(load_cn_catalog(), 1_793_500_000_000, 905).await;
    let catalog = &rig.catalog.0;
    let first = finish_tasks_after(&rig, 1, 0, 5).await;
    let second = finish_tasks_after(&rig, 2, 0, 1).await;
    // Claimed the way W6.2.1 recorded it: three at once, then one by one. The fifth is unclaimed.
    let mut tx = rig.store.begin().await.unwrap();
    for (key, ids) in [
        ("old-1", &first[..3]),
        ("old-2", &first[3..4]),
        ("old-3", &second[..]),
    ] {
        let payload = pb::AbilityBadgeAchieveRewardReq {
            achieve_ids: ids.to_vec(),
        }
        .encode_to_vec();
        let _ = tx
            .claim(PLAYER, key, "badge_achieve_reward", &payload)
            .await
            .unwrap();
        for &id in ids {
            assert!(tx.claim_badge_achieve(PLAYER, id).await.unwrap());
            tx.mark_achieve_rewarded(PLAYER, id).await.unwrap();
        }
    }
    for (page, all) in [(1, true), (2, false)] {
        let mut active_box_ids = page_nodes(catalog, page);
        active_box_ids.truncate(if all { usize::MAX } else { 1 });
        let row = BadgePageRow {
            page_id: page,
            is_rewarded: true,
            active_box_ids,
        };
        tx.save_badge_page(PLAYER, &row).await.unwrap();
        let payload = pb::AbilityBadgePageRewardReq { page }.encode_to_vec();
        let _ = tx
            .claim(
                PLAYER,
                &format!("old-page-{page}"),
                "badge_page_reward",
                &payload,
            )
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let owed = || async {
        let mut tx = rig.store.begin().await.unwrap();
        let owed = lh_application::star_tree::give_owed_rewards(&mut tx, catalog, PLAYER)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        owed
    };
    let held = |item| rig.balance(item);
    let before = (
        held(301).await,
        held(302).await,
        held(110).await,
        held(125).await,
    );
    assert_eq!(
        owed().await,
        BTreeMap::from([(110, 10), (301, 4), (302, 1)])
    );
    assert_eq!(
        owed().await,
        BTreeMap::new(),
        "the next login gives nothing"
    );
    assert_eq!(
        (
            held(301).await,
            held(302).await,
            held(110).await,
            held(125).await
        ),
        (before.0 + 4, before.1 + 1, before.2 + 10, before.3)
    );
    // What this version pays is not owed.
    let out = rig
        .run(
            AbilitySystems,
            1,
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
            "new",
            &pb::AbilityBadgeAchieveRewardReq {
                achieve_ids: vec![first[4]],
            },
        )
        .await;
    assert_eq!(out.reply.status, OK);
    assert_eq!(held(301).await, before.0 + 5);
    assert_eq!(owed().await, BTreeMap::new());
}

/// In the owner's save every claimed task, and the symbol quest 100031 gives, is a symbol spent or
/// still held. So each task paid exactly one, of its own world.
#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn the_original_server_paid_one_symbol_a_task() {
    let catalog = load_cn_catalog().0;
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("canonical.sqlite3");
    std::fs::copy(std::env::var_os("LH_TEST_CANONICAL_SAVE").unwrap(), &copy).unwrap();
    let store = SqliteStore::open(&copy, 4).await.unwrap();
    let player = PlayerId(8_150_155);
    let Reply::AbilityBadgeListRsp(list) =
        lh_application::boot::read(&store, &catalog, player, Query::Badges(0))
            .await
            .unwrap()
    else {
        panic!("wrong reply")
    };
    let mut paid = BTreeMap::<u32, i64>::from([(301, 1)]);
    for &task in &list.ability_badge_reward_achieve_ids {
        *paid
            .entry(catalog.star_task_symbol(task).unwrap())
            .or_default() += 1;
    }
    assert_eq!(paid.len(), 8);
    let mut used = BTreeMap::<u32, i64>::new();
    for page in &list.ability_badge_pages {
        for &node in &page.active_box_ids {
            let node = catalog.moonstone_box_entry(page.page, node).unwrap();
            *used.entry(node.cost_item_id).or_default() += i64::from(node.cost_count);
        }
        assert_eq!(
            page.is_reward,
            page.active_box_ids.len() == catalog.star_page_size(page.page).unwrap(),
            "page {}",
            page.page
        );
    }
    for (&symbol, used) in &mut used {
        *used += store
            .read_test_stackable_balance(player, symbol)
            .await
            .unwrap();
    }
    assert_eq!(paid, used);
    let mut tx = store.begin().await.unwrap();
    let owed = lh_application::star_tree::give_owed_rewards(&mut tx, &catalog, player)
        .await
        .unwrap();
    assert_eq!(owed, BTreeMap::new(), "an imported save is owed nothing");
    tx.rollback().await.unwrap();
    store.close().await;
}
