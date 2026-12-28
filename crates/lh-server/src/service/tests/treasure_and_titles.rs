//! Treasure maps with a place of their own, and the Abyss title beside a player's name.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    abyss_rank::{ranked_stages, standings, title_rank},
    handlers::{
        combat_and_dungeon::{AbyssEntryRow, AbyssRankPlayer, CombatDungeonRepository},
        exploration::Exploration,
        item_ops::{BatchInventoryRepository, grant_items},
        progression::ProgressionRepository,
    },
    ports::{Clock, HandlerOutput, Repository, UnitOfWork},
    state::{StateChange, mutate_state},
    treasure_maps::{TreasureMap, dig_find, place_all_maps},
};
use std::sync::Arc;

const PLAYER: PlayerId = PlayerId(42);
const NORMAL: u32 = 5_070_001;
const ADVANCED: u32 = 5_070_002;
const POOR_SHOVEL: u32 = 1_007_001;
const BEST_SHOVEL: u32 = 1_007_003;

fn noon() -> i64 {
    lh_catalog::parse_cn_datetime("2026-12-28 12:00:00").unwrap()
}

async fn new_rig() -> Rig {
    Rig::new(load_cn_catalog(), noon() * 1_000, 620).await
}

async fn give(rig: &Rig, item: u32, count: u32) {
    let mut tx = rig.store.begin().await.unwrap();
    grant_items(&mut tx, &rig.catalog.0, PLAYER, &[(item, count)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn maps(rig: &Rig) -> Vec<TreasureMap> {
    let extras = rig.store.main_data_extras(PLAYER).await.unwrap();
    extras.treasure_maps
}

async fn balance(rig: &Rig, item: u32) -> i64 {
    rig.store
        .read_test_stackable_balance(PLAYER, item)
        .await
        .unwrap()
}

async fn dig(rig: &Rig, map: u32, key: &str) -> (pb::TreasureDigRsp, HandlerOutput) {
    let body = pb::TreasureDigReq { treasure_id: map };
    let out = rig
        .run(Exploration, 1, cmd::TREASURE_DIG_REQ, key, &body)
        .await;
    let rsp = pb::TreasureDigRsp::decode(out.reply.payload.as_slice()).unwrap();
    (rsp, out)
}

fn found(rsp: &pb::TreasureDigRsp) -> (u32, i64) {
    assert_eq!(rsp.rewards.len(), 1, "{rsp:?}");
    let item = rsp.rewards[0].main_item.as_ref().unwrap();
    let count = match item.item.as_ref().unwrap() {
        pb::item_info::Item::BaseItem(base) => base.num,
        _ => 1,
    };
    (item.item_id, count)
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn every_map_leads_to_a_point_of_an_opened_scene() {
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    // Scene 3 opens when quest 103012 starts, scene 1 when quest 100021 is finished.
    let with_points = |quests: &[(u32, i32)]| {
        let mut scenes = catalog.treasure_map_scenes(&quests.iter().copied().collect());
        scenes.retain(|&scene| !catalog.scene_gather_indices(scene).is_empty());
        scenes
    };
    assert!(with_points(&[]).is_empty());
    assert_eq!(with_points(&[(103_012, 1), (100_021, 2)]), [3]);
    assert_eq!(with_points(&[(103_012, 1), (100_021, 3)]), [1, 3]);

    let mut tx = rig.store.begin().await.unwrap();
    for quest in lh_application::starter::access_quests(catalog) {
        tx.upsert_quest(PLAYER, &quest).await.unwrap();
    }
    let open = tx.quest_statuses(PLAYER).await.unwrap();
    let open = catalog.treasure_map_scenes(&open);
    tx.commit().await.unwrap();
    assert!(!open.is_empty());

    give(&rig, NORMAL, 40).await;
    let placed = maps(&rig).await;
    assert_eq!(placed.len(), 40);
    let mut scenes = std::collections::BTreeSet::new();
    for map in &placed {
        assert!(open.contains(&map.scene_id), "{map:?}");
        let points = catalog.scene_gather_indices(map.scene_id);
        assert!(points.contains(&map.point_index), "{map:?}");
        scenes.insert(map.scene_id);
    }
    assert!(scenes.len() > 1, "40 maps all lead to one scene");

    // More maps leave the old ones alone, and the notice shows the new ones only.
    let mut tx = rig.store.begin().await.unwrap();
    let grant = grant_items(&mut tx, catalog, PLAYER, &[(NORMAL, 2)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let after = maps(&rig).await;
    assert_eq!(after[..40], placed);
    let shown: Vec<u32> = grant
        .pack_items
        .iter()
        .filter_map(|detail| match detail.main_item.as_ref()?.item.as_ref()? {
            pb::item_info::Item::Treasure(map) => Some(map.instance_id),
            _ => None,
        })
        .collect();
    let added: Vec<u32> = after[40..].iter().map(|map| map.instance_id).collect();
    assert_eq!(shown, added);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn maps_of_an_older_save_get_a_place_once() {
    let rig = new_rig().await;
    let mut tx = rig.store.begin().await.unwrap();
    for (item, count) in [(NORMAL, 9), (ADVANCED, 2)] {
        tx.adjust_stackable(PLAYER, item, 53, count).await.unwrap();
    }
    tx.commit().await.unwrap();
    assert!(maps(&rig).await.is_empty());
    let sync = async || {
        let mut tx = rig.store.begin().await.unwrap();
        place_all_maps(&mut tx, &rig.catalog.0, PLAYER)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        maps(&rig).await
    };
    let first = sync().await;
    assert_eq!(first.iter().filter(|m| m.item_id == NORMAL).count(), 9);
    assert_eq!(first.iter().filter(|m| m.item_id == ADVANCED).count(), 2);
    assert_eq!(sync().await, first);

    // An older server only changes the count. Its maps are the newest ones that disappear.
    let mut tx = rig.store.begin().await.unwrap();
    tx.adjust_stackable(PLAYER, NORMAL, 53, -4).await.unwrap();
    tx.commit().await.unwrap();
    let left = sync().await;
    assert_eq!(left.len(), 7);
    assert!(left.iter().all(|map| first.contains(map)));
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_dig_uses_up_its_map_and_pays_once() {
    let rig = new_rig().await;
    give(&rig, NORMAL, 3).await;
    let all = maps(&rig).await;

    // Without a shovel nothing happens, and an item is not a map.
    let (rsp, _) = dig(&rig, all[1].instance_id, "no-shovel").await;
    assert_ne!(rsp.status, OK);
    give(&rig, BEST_SHOVEL, 1).await;
    for (wrong, key) in [(NORMAL, "item"), (BEST_SHOVEL, "shovel"), (0, "none")] {
        let (rsp, _) = dig(&rig, wrong, key).await;
        assert_ne!(rsp.status, OK, "{key}");
    }
    assert_eq!(balance(&rig, NORMAL).await, 3);

    let (rsp, first) = dig(&rig, all[1].instance_id, "dig").await;
    assert_eq!((rsp.status, rsp.success), (OK, true));
    assert_eq!(rsp.treasure_id, all[1].instance_id);
    let (item, count) = found(&rsp);
    assert_eq!(balance(&rig, NORMAL).await, 2);
    assert_eq!(maps(&rig).await, [all[0], all[2]]);
    assert_eq!(balance(&rig, item).await, count);

    // The same request again pays nothing, and the same map cannot be used by a new one.
    let (_, again) = dig(&rig, all[1].instance_id, "dig").await;
    assert_eq!(first.reply.payload, again.reply.payload);
    assert!(again.notices.is_empty());
    rig.clock.advance(60);
    let (rsp, _) = dig(&rig, all[1].instance_id, "used").await;
    assert_ne!(rsp.status, OK);
    assert_eq!(balance(&rig, item).await, count);

    // The shovel needs its five seconds, and a refusal keeps the map.
    let (rsp, _) = dig(&rig, all[0].instance_id, "second").await;
    assert_eq!(rsp.status, OK);
    let (rsp, _) = dig(&rig, all[2].instance_id, "too-soon").await;
    assert_ne!(rsp.status, OK);
    assert_eq!(maps(&rig).await, [all[2]]);
    rig.clock.advance(5);
    let (rsp, _) = dig(&rig, all[2].instance_id, "third").await;
    assert_eq!(rsp.status, OK);
    assert_eq!(balance(&rig, NORMAL).await, 0);

    // The handbook still knows the map after the last one is gone.
    let mut tx = rig.store.begin().await.unwrap();
    use lh_application::handlers::exploration::ExplorationRepository;
    let known = tx.load_unlocked_item_ids(PLAYER).await.unwrap();
    tx.rollback().await.unwrap();
    assert!(known.contains(&NORMAL));
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_failed_dig_uses_up_the_map_and_gives_rubble() {
    let rig = new_rig().await;
    give(&rig, POOR_SHOVEL, 1).await;
    give(&rig, NORMAL, 40).await;
    let mut results = [0; 2];
    for (index, map) in maps(&rig).await.into_iter().enumerate() {
        let (rsp, _) = dig(&rig, map.instance_id, &format!("dig-{index}")).await;
        assert_eq!(rsp.status, OK);
        let (item, count) = found(&rsp);
        let rubble = matches!(item, 9_000_001 | 9_000_002);
        assert_eq!(rubble, !rsp.success, "{item}");
        assert!(count == if rubble || item / 10_000 == 509 { 1 } else { 2 });
        results[usize::from(rsp.success)] += 1;
        rig.clock.advance(12);
    }
    assert_eq!(balance(&rig, NORMAL).await, 0);
    assert!(maps(&rig).await.is_empty());
    // 50% each: fewer than 5 of 40 on one side happens about once in ten million runs.
    assert!(results.iter().all(|&count| count >= 5), "{results:?}");
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn a_dig_finds_what_the_owner_decided() {
    let catalog = load_cn_catalog().0;
    let share = |map, success| {
        let mut kinds = std::collections::BTreeMap::<(u32, u32), u32>::new();
        for seed in 0..30_000 {
            let (item, count) = dig_find(&catalog, map, success, 50, seed).unwrap();
            *kinds.entry((item / 10_000, count)).or_default() += 1;
        }
        kinds
    };
    let near = |count: u32, share: u32| count.abs_diff(30_000 / share) < 600;
    // 506: furniture fragments, 508: utensil fragments, 509: book chapters.
    for (map, fragments) in [(NORMAL, 2), (ADVANCED, 12)] {
        let kinds = share(map, true);
        let expected = [(506, fragments), (508, fragments), (509, 1)];
        assert!(kinds.keys().copied().eq(expected), "{kinds:?}");
        assert!(kinds.values().all(|&count| near(count, 3)), "{kinds:?}");
        let rubble = share(map, false);
        assert!(rubble.keys().copied().eq([(900, 1)]), "{rubble:?}");
    }
}

fn entry(season: u32, bonus: i32, dungeon: u32, time: u32) -> AbyssEntryRow {
    AbyssEntryRow {
        season_id: season,
        bonus_type: bonus,
        dungeon_id: dungeon,
        best_star: 3,
        finish_time: time,
        ..Default::default()
    }
}

async fn clear(store: &SqliteStore, season: u32, bonus: i32, stages: &[u32]) {
    let mut tx = store.begin().await.unwrap();
    for &stage in stages {
        tx.upsert_abyss_entry(PLAYER, &entry(season, bonus, stage, 60_000))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

#[test]
fn a_ranking_needs_every_stage_and_orders_by_total_time() {
    let player = |id| AbyssRankPlayer {
        id: PlayerId(id),
        name: String::new(),
        level: 1,
        head: 0,
        hides_rank: false,
    };
    let times = |id, bonus, times: &[u32]| {
        let rows = times.iter().zip(1..);
        let rows = rows.map(|(&time, stage)| entry(47, bonus, stage, time));
        (player(id), rows.collect::<Vec<_>>())
    };
    let records = vec![
        times(1, 2, &[30, 30, 30]),
        times(2, 2, &[10, 10]),
        times(3, 2, &[20, 20, 20]),
        times(4, 0, &[1, 1, 1]),
        times(5, 2, &[20, 20, 20]),
        times(6, 2, &[5, 5, 0]),
    ];
    let list = standings(&[1, 2, 3], 2, records.clone());
    let list: Vec<_> = list.iter().map(|(time, p)| (*time, p.id.0)).collect();
    assert_eq!(list, [(60, 3), (60, 5), (90, 1)]);
    assert!(standings(&[], 2, records).is_empty());
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn only_the_highest_difficulty_of_this_season_gives_a_title() {
    let rig = new_rig().await;
    let (catalog, now) = (&rig.catalog.0, rig.clock.unix_seconds());
    let season = catalog.abyss_active_season_id(now);
    let rank = async || title_rank(&rig.store, catalog, PLAYER, now).await.unwrap();
    let stages = ranked_stages(catalog, season, 2);
    assert_eq!(stages.len(), 3);
    let challenge = ranked_stages(catalog, season, 3);
    assert_eq!(challenge.len(), 1);

    let old = ranked_stages(catalog, season - 1, 2);
    clear(&rig.store, season - 1, 2, &old).await;
    clear(&rig.store, season, 0, &stages).await;
    clear(&rig.store, season, 1, &stages).await;
    clear(&rig.store, season, 3, &challenge).await;
    clear(&rig.store, season, 2, &stages[..2]).await;
    assert_eq!(rank().await, 0);
    clear(&rig.store, season, 2, &stages).await;
    assert_eq!(rank().await, 1);

    let hide = StateChange::ToggleHide(pb::HideType::AbyssRankType as u32);
    mutate_state(&rig.store, PLAYER, hide).await.unwrap();
    assert_eq!(rank().await, 0);

    // The challenge has a ranking of its own.
    let body = pb::AbyssAllServerRankReq {
        season_id: season,
        bonus_type: 3,
    };
    let handler = lh_application::handlers::combat_and_dungeon::CombatAndDungeon;
    let id = cmd::ABYSS_ALL_SERVER_RANK_REQ;
    let out = rig.run(handler, 1, id, "rank", &body).await;
    let rsp = pb::AbyssAllServerRankRsp::decode(out.reply.payload.as_slice()).unwrap();
    assert_eq!(rsp.rank_list.len(), 1);
    assert_eq!(rsp.rank_list[0].total_time, 60_000);
}

struct Noon;
impl Clock for Noon {
    fn unix_millis(&self) -> i64 {
        noon() * 1_000
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn the_title_shows_at_login_and_follows_the_hide_setting() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("title.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-12-28T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let profile = lh_application::ProvisionPlayer {
        account_type: 0,
        sdk_uid: "canonical-42".into(),
        player: PLAYER,
        name: "Title".into(),
        tier: lh_types::UidTier::Standard,
        world_level: 1.try_into().unwrap(),
        scene: lh_domain::GardenChannel::SCENE,
        utc,
    };
    let mut random = lh_application::ports::OsUidRandom;
    lh_application::canonical::seed_profile(&store, &catalog.0, &mut random, profile)
        .await
        .unwrap();
    let season = catalog.0.abyss_active_season_id(noon());
    let stages = ranked_stages(&catalog.0, season, 2);
    clear(&store, season, 2, &stages).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            credential: Some(credential()),
            catalog: Some(catalog),
            host_clock: Some(Arc::new(Noon)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (mut client, _, _, _, scene) = boot_client(addr).await;
    assert_eq!(scene.players[0].abyss_rank, 1);
    let titles = |frames: Vec<Frame>| -> Vec<u32> {
        frames
            .iter()
            .filter(|frame| frame.msg_id() == cmd::ABYSS_SERVER_RANK_NOTICE)
            .map(|frame| {
                let notice: pb::AbyssServerRankNotice = frame.decode_message().unwrap();
                notice.rank
            })
            .collect()
    };
    assert_eq!(titles(client.drain().await), [1]);
    for rank in [0, 1] {
        let hidden: pb::ChangeHideTypeRsp = client
            .rpc(
                cmd::CHANGE_HIDE_TYPE_REQ,
                cmd::CHANGE_HIDE_TYPE_RSP,
                pb::ChangeHideTypeReq {
                    hide_type: pb::HideType::AbyssRankType as i32,
                },
            )
            .await;
        assert_eq!(hidden.status, OK);
        assert_eq!(titles(client.drain().await), [rank]);
    }
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
#[ignore = "requires the pinned CN catalog and LH_TEST_RICH_SAVE"]
async fn the_maps_of_a_real_save_get_a_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rich.sqlite3");
    std::fs::copy(std::env::var_os("LH_TEST_RICH_SAVE").unwrap(), &path).unwrap();
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let catalog = load_cn_catalog().0;
    let player = PlayerId(8_150_155);
    let before = store.main_data_extras(player).await.unwrap().treasure_maps;
    assert!(before.is_empty());
    let mut tx = store.begin().await.unwrap();
    let mut owned = 0;
    for item in [NORMAL, ADVANCED] {
        owned += tx.stackable_balance(player, item).await.unwrap();
    }
    place_all_maps(&mut tx, &catalog, player).await.unwrap();
    tx.commit().await.unwrap();
    let maps = store.main_data_extras(player).await.unwrap().treasure_maps;
    assert!(owned > 0 && maps.len() as i64 == owned, "{owned}");
    for map in maps {
        let points = catalog.scene_gather_indices(map.scene_id);
        assert!(points.contains(&map.point_index), "{map:?}");
    }
}
