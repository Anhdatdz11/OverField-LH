//! Regressions fixed after W6.1.0: the pet bag, the reward of a Gomoku game, game coins, picking
//! single drops, the first find of a gathering item, answers that end a challenge or hide a chest, dice
//! games, and the photos of scenic spots.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        combat_and_dungeon::{CombatAndDungeon, CombatDungeonRepository, FlagBattleRow},
        exploration::{Exploration, ExplorationRepository, PendingChestItem, TreasureBoxRow},
        gacha::{Gacha, GachaRepository},
        item_ops::{BatchInventoryRepository, ITEM_GAME_COIN},
        progression::ProgressionRepository,
    },
    ports::{HandlerOutput, Repository, UnitOfWork},
};

const PLAYER: PlayerId = PlayerId(42);
const FAIR_COIN: u32 = 121;
const BOARD: usize = 15;

fn noon() -> i64 {
    lh_catalog::parse_cn_datetime("2026-12-28 12:00:00").unwrap()
}

async fn new_rig() -> Rig {
    Rig::new(load_cn_catalog(), noon() * 1_000, 621).await
}

async fn balance(store: &SqliteStore, item: u32) -> i64 {
    store
        .read_test_stackable_balance(PLAYER, item)
        .await
        .unwrap()
}

async fn set_balance(store: &SqliteStore, item: u32, wanted: i64) {
    let mut tx = store.begin().await.unwrap();
    let now = tx.stackable_balance(PLAYER, item).await.unwrap();
    tx.adjust_stackable(PLAYER, item, 9, wanted - now)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
}

async fn ask<M: Message + Default>(
    rig: &Rig,
    scene: u32,
    id: MsgId,
    key: &str,
    body: &impl Message,
) -> (M, HandlerOutput) {
    let out = rig.run(Exploration, scene, id, key, body).await;
    (M::decode(out.reply.payload.as_slice()).unwrap(), out)
}

async fn gomoku(rig: &Rig, key: &str, wins: bool, coins: bool) -> pb::GomokuSinglePlayerRewardRsp {
    let mut board = vec![0; BOARD * BOARD];
    board[..if wins { 5 } else { 4 }].fill(1);
    let body = pb::GomokuSinglePlayerRewardReq {
        board,
        self_: 1,
        last_row: 0,
        last_col: 0,
        is_use_game_coin: coins,
    };
    let id = cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ;
    ask(rig, 9999, id, key, &body).await.0
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_gomoku_game_pays_once_for_each_coin_up_to_three() {
    let rig = new_rig().await;
    set_balance(&rig.store, ITEM_GAME_COIN, 5).await;
    set_balance(&rig.store, FAIR_COIN, 0).await;
    // Pool 6003 holds 1500 for a win, pool 6002 holds 1200 for a loss.
    let mut fair = 0;
    for (key, wins, left, paid) in [
        ("s-1", true, 2, 3 * 1500),
        ("s-1", true, 2, 0),
        ("s-2", false, 0, 2 * 1200),
    ] {
        let rsp = gomoku(&rig, key, wins, true).await;
        assert_eq!((rsp.status, rsp.is_self_win), (OK, wins));
        assert_eq!(rsp.items.len(), 1);
        fair += paid;
        assert_eq!(balance(&rig.store, ITEM_GAME_COIN).await, left);
        assert_eq!(balance(&rig.store, FAIR_COIN).await, fair);
    }
    assert_ne!(gomoku(&rig, "s-3", true, true).await.status, OK);
    let unpaid = gomoku(&rig, "s-4", true, false).await;
    assert_eq!((unpaid.status, unpaid.items.len()), (OK, 0));
    assert_eq!(balance(&rig.store, FAIR_COIN).await, fair);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn game_coins_come_back_one_every_three_hours() {
    const HOUR: i64 = 3_600;
    let rig = new_rig().await;
    let mode = Mode {
        catalog: Some(load_cn_catalog()),
        ..Default::default()
    };
    let at = async |hours: i64, secs: i64| {
        let ms = (noon() + hours * HOUR + secs) * 1_000;
        let mut time = timeline::RequestTime::new(ms, false);
        let mut schedule = timeline::Schedule::default();
        schedule
            .advance(&rig.store, &mode, PLAYER, &mut time)
            .await
            .unwrap();
        balance(&rig.store, ITEM_GAME_COIN).await
    };
    set_balance(&rig.store, ITEM_GAME_COIN, 1).await;
    // The first time brings the starting coins, once.
    assert_eq!(at(0, 0).await, 6);
    set_balance(&rig.store, ITEM_GAME_COIN, 1).await;
    assert_eq!(at(0, 0).await, 1);
    assert_eq!(at(3, -1).await, 1);
    assert_eq!(at(3, 0).await, 2);
    // Half a wait is not lost.
    assert_eq!(at(7, HOUR / 2).await, 3);
    assert_eq!(at(9, 0).await, 4);
    assert_eq!(at(40, 0).await, 6);
    // More than the limit, as from a supply pack, stays.
    set_balance(&rig.store, ITEM_GAME_COIN, 20).await;
    assert_eq!(at(60, 0).await, 20);
}

fn drop_item(item_id: u32) -> Option<PendingChestItem> {
    Some(PendingChestItem {
        item_id,
        count: 1,
        gear: None,
    })
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn single_picks_count_only_the_items_still_on_the_ground() {
    let rig = new_rig().await;
    let items = [101, 102, 111, 124];
    let mut tx = rig.store.begin().await.unwrap();
    // The empty place is what older versions left behind.
    let slots = [
        drop_item(items[0]),
        None,
        drop_item(items[1]),
        drop_item(items[2]),
        drop_item(items[3]),
    ];
    let index = tx
        .insert_floor_drop(PLAYER, "scene:1:1", 7, 1205, &slots)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let pick = async |key: &str, pick_index: i32| {
        let body = pb::PickupReq {
            drop_item_index: index,
            pick_index,
        };
        let (rsp, _) = ask::<pb::PickupRsp>(&rig, 1, cmd::PICKUP_REQ, key, &body).await;
        let ids: Vec<u32> = rsp
            .items
            .iter()
            .map(|item| item.main_item.as_ref().unwrap().item_id)
            .collect();
        (rsp.status, ids)
    };
    assert_eq!(pick("s-1", 1).await, (OK, vec![items[1]]));
    assert_eq!(pick("s-2", 0).await, (OK, vec![items[0]]));
    assert_eq!(pick("s-3", 2).await.0, pb::StatusCode::BadReq as i32);
    assert_eq!(pick("s-4", 0).await, (OK, vec![items[2]]));
    assert_eq!(pick("s-5", -1).await, (OK, vec![items[3]]));
    for (key, at) in [("s-6", 0), ("s-7", -1)] {
        let gone = pb::StatusCode::AlreadyGotReward as i32;
        assert_eq!(pick(key, at).await.0, gone);
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn only_the_first_find_opens_the_reward_window() {
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    let (index, reward) = (298_531_613, 100_100_003);
    let scene = catalog
        .scenes()
        .iter()
        .map(|scene| scene.id.0)
        .find(|&scene| catalog.scene_gather_indices(scene).contains(&index))
        .unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    tx.set_player_scene_pose(PLAYER, scene, 1, 1, [0.0; 3], 0.0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let body = pb::GatherReq {
        gather_item: Some(pb::GatherItem {
            index,
            reward,
            is_lucky: false,
        }),
    };
    for (key, level) in [("s-1", 1), ("s-2", 0), ("s-3", 0)] {
        let (rsp, _) = ask::<pb::GatherRsp>(&rig, scene, cmd::GATHER_REQ, key, &body).await;
        assert_eq!((rsp.status, rsp.item_level), (OK, level), "{key}");
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn refused_challenges_and_empty_chests_say_so() {
    let rig = new_rig().await;
    // Finishing without a start, with no time.
    let body = pb::ChallengeStateUpdateReq {
        challenge_id: 400_001,
        battle_state: lh_domain::combat::BATTLE_STATE_FINISH,
        ..Default::default()
    };
    let id = cmd::CHALLENGE_STATE_UPDATE_REQ;
    let (rsp, _) = ask::<pb::ChallengeStateUpdateRsp>(&rig, 1, id, "s-1", &body).await;
    assert_ne!(rsp.status, OK);
    assert_eq!(rsp.challenge_data.unwrap().challenge_id, 400_001);

    let mut tx = rig.store.begin().await.unwrap();
    let (scope_id, box_index) = (1, 7);
    let row = TreasureBoxRow {
        scope_id,
        box_index,
        opened: true,
        ..Default::default()
    };
    tx.upsert_treasure_box(PLAYER, &row).await.unwrap();
    tx.commit().await.unwrap();
    let body = pb::TreasureBoxOpenReq {
        treasure_box_index: box_index,
        ..Default::default()
    };
    let id = cmd::TREASURE_BOX_OPEN_REQ;
    let (rsp, _) = ask::<pb::TreasureBoxOpenRsp>(&rig, scope_id, id, "s-2", &body).await;
    assert_eq!(rsp.status, pb::StatusCode::TreasureBoxNotExist as i32);
}

#[tokio::test]
async fn the_login_tells_the_pet_limit_and_whole_drop_rates() {
    let (dir, store) = setup_batch4_5().await;
    let config = serde_json::json!({"config": {"datas": [
        {"key": "PetBagOriginal", "values": ["120"]}
    ]}});
    let files = vec![("data/GlobalConfig.json", config)];
    let catalog = build_exploration_test_catalog(dir.path(), "pet_limit", files);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            credential: Some(credential()),
            catalog: Some(catalog),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (client, _, data, _, _) = boot_client(addr).await;
    let rates = data.player_drop_rate_info.unwrap();
    assert_eq!((rates.kill_drop_rate, rates.treasure_drop_rate), (100, 100));
    assert_eq!(client.pet_limit, 120);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn two_players_who_throw_together_both_see_who_won() {
    use pb::throw_dice_result::DiceWonResult::{Loss, Win};
    let (dir, store) = setup().await;
    let catalog = verified_catalog(dir.path(), &[]);
    let visitor = seed_visitor(&store, &catalog).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            local_accounts: vec![visitor],
            credential: Some(credential()),
            catalog: Some(catalog),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (mut owner, ..) = boot_client(addr).await;
    let mut visitor = visit_owner(addr).await;
    // The second die lies 5 metres away, given in centimetres.
    for (client, x, pips) in [(&mut owner, 0, 3), (&mut visitor, 500, 5)] {
        // Notices about the other player come first.
        client.drain().await;
        let rsp: pb::ThrowDiceRsp = client
            .rpc(
                cmd::THROW_DICE_REQ,
                cmd::THROW_DICE_RSP,
                pb::ThrowDiceReq {
                    dice_id: 7,
                    position: Some(pb::Vector3 {
                        x,
                        decimal_places: 2,
                        ..Default::default()
                    }),
                    pips,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
    }
    for client in [&mut owner, &mut visitor] {
        let wait = super::super::dice::GAME_LENGTH + Duration::from_secs(10);
        let result = timeout(wait, async {
            loop {
                let frame = client.next().await;
                if frame.msg_id() == cmd::THROW_DICE_RESULT_NOTICE {
                    break frame.decode_message::<pb::ThrowDiceResultNotice>().unwrap();
                }
            }
        })
        .await
        .expect("no dice result");
        assert_eq!((result.status, result.zone_result_lst.len()), (OK, 1));
        let dice = &result.zone_result_lst[0].result_lst;
        assert!(dice.iter().all(|die| !die.player_name.is_empty()));
        let rows: Vec<_> = dice
            .iter()
            .map(|die| (die.player_id, die.dice_id, die.pips, die.won_result()))
            .collect();
        assert_eq!(rows, [(42, 7, 3, Loss), (91, 7, 5, Win)]);
    }
    drop((owner, visitor));
    shutdown.cancel();
    task.await.unwrap();
}

/// Scenic spot 1001 and its photos (`Scenic` -> `Reward.world_level_pool` 201010 -> pool 201011).
const SPOT: u32 = 1001;
const PHOTOS: [u32; 4] = [10_701_001, 10_701_002, 10_701_003, 10_701_004];

async fn photos(store: &SqliteStore) -> [i64; 4] {
    let mut held = [0; 4];
    for (count, id) in held.iter_mut().zip(PHOTOS) {
        *count = balance(store, id).await;
    }
    held
}

async fn visit(rig: &Rig, spot: u32, key: &str) -> HandlerOutput {
    let body = pb::FlagBattleStateUpdateReq {
        battle_id: spot,
        battle_state: 0,
        mission_type: pb::EMissionType::ScenicSpot as i32,
    };
    let id = cmd::FLAG_BATTLE_STATE_UPDATE_REQ;
    let out = rig.run(CombatAndDungeon, 1, id, key, &body).await;
    assert_eq!(out.reply.status, OK, "{spot}");
    out
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_scenic_spot_gives_its_four_photos_once() {
    let rig = new_rig().await;
    assert_eq!(photos(&rig.store).await, [0; 4]);
    let out = visit(&rig, SPOT, "v-1").await;
    let shown: Vec<_> = out
        .notices
        .iter()
        .filter(|notice| notice.msg_id == cmd::PACK_NOTICE)
        .flat_map(|notice| {
            pb::PackNotice::decode(notice.payload.as_slice())
                .unwrap()
                .items
        })
        .filter_map(|detail| Some(detail.main_item?.item_id))
        .collect();
    assert_eq!(shown, PHOTOS);
    // The same request again, and a second visit.
    visit(&rig, SPOT, "v-1").await;
    visit(&rig, SPOT, "v-2").await;
    assert_eq!(photos(&rig.store).await, [1; 4]);

    // An imported save can hold the photos without the visit.
    let other = 10_701_005;
    set_balance(&rig.store, other, 2).await;
    visit(&rig, 1002, "v-3").await;
    assert_eq!(balance(&rig.store, other).await, 2);
    assert_eq!(balance(&rig.store, other + 1).await, 1);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn spots_visited_before_the_fix_give_their_photos_at_login() {
    let rig = new_rig().await;
    let give = async || {
        let mut tx = rig.store.begin().await.unwrap();
        let given =
            lh_application::scenic::give_missing_photos(&mut tx, &rig.catalog.0, PLAYER).await;
        tx.commit().await.unwrap();
        given.unwrap()
    };
    assert_eq!(give().await, 0);
    let mut tx = rig.store.begin().await.unwrap();
    let row = FlagBattleRow {
        battle_id: SPOT,
        mission_type: pb::EMissionType::ScenicSpot as i32,
        state: 1,
        finish_times: 1,
        ..Default::default()
    };
    tx.upsert_flag_battle(PLAYER, &row, noon()).await.unwrap();
    tx.commit().await.unwrap();
    set_balance(&rig.store, PHOTOS[0], 2).await;
    assert_eq!(give().await, 3);
    assert_eq!(photos(&rig.store).await, [2, 1, 1, 1]);
    assert_eq!(give().await, 0);
    assert_eq!(photos(&rig.store).await, [2, 1, 1, 1]);
}

/// Copies of real saves: each spot ends with all four photos, and nothing else changes.
#[tokio::test]
#[ignore = "requires pinned CN catalog and saves"]
async fn real_saves_get_only_the_photos_they_miss() {
    let catalog = load_cn_catalog().0;
    let photo = |id: i64| (10_701_001..=10_753_012).contains(&id);
    for (name, player, missing) in [
        ("LH_TEST_RICH_SAVE", 8_150_155, 3 * 4),
        ("LH_TEST_V2_LEGACY_SAVE", 1_000_002, 4 * 4),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state_v3.sqlite3");
        std::fs::copy(std::env::var_os(name).unwrap(), &path).unwrap();
        let store = SqliteStore::open(&path, 1).await.unwrap();
        let bag = async || {
            let held = store.inventory(PlayerId(player)).await.unwrap();
            let mut bag: Vec<(i64, i64)> = held
                .stackables
                .iter()
                .map(|s| (i64::from(s.item_id), s.count))
                .collect();
            bag.sort_unstable();
            bag
        };
        let before = bag().await;
        for expected in [missing, 0] {
            let mut tx = store.begin().await.unwrap();
            let given =
                lh_application::scenic::give_missing_photos(&mut tx, &catalog, PlayerId(player))
                    .await
                    .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(given, expected, "{name}");
        }
        let after = bag().await;
        let new: Vec<_> = after.iter().filter(|row| !before.contains(row)).collect();
        assert_eq!(new.len(), missing, "{name}");
        assert!(new.iter().all(|&&(id, count)| photo(id) && count == 1));
        assert_eq!(after.len(), before.len() + missing, "{name}");
        store.close().await;
    }
}

/// A claim marks the player as paid and pays in one transaction, so it only needs a reward that has
/// something to give. This checks the rewards themselves: every id the data names, at every level.
#[test]
#[ignore = "requires pinned CN catalog"]
fn every_reward_named_by_the_data_can_be_paid() {
    fn ids(value: &serde_json::Value, field: &str, out: &mut Vec<u64>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    match value.as_u64() {
                        Some(id) if key == field => out.push(id),
                        _ => ids(value, field, out),
                    }
                }
            }
            serde_json::Value::Array(list) => list.iter().for_each(|v| ids(v, field, out)),
            _ => {}
        }
    }
    let catalog = load_cn_catalog().0;
    let top = catalog.global_config_u32("Player_Level_Max").unwrap();
    for (file, table, field) in [
        ("Cooking", "cook_food", "reward_i_d"),
        ("Fishing", "fishing_info", "reward_i_d"),
        ("Make", "make_item", "reward_i_d"),
        ("Handicraft", "handicraft_item", "reward_i_d"),
        ("Spin", "spin_item", "reward_i_d"),
        ("LifeGather", "life_gather_item", "reward_i_d"),
        ("Scenic", "scenic", "first_reward_i_d"),
        ("Quest", "quest", "first_reward"),
        ("Quest", "quest", "reward"),
        ("Story", "story", "reward"),
        ("AchieveQuest", "achieve_quest", "reward_i_d"),
        ("AchieveQuest", "achieve_quest_group", "reward_i_d"),
        ("ArchaeologyAchieve", "archaeology_achieve", "reward_i_d"),
        ("Abyss", "season_achieve", "reward_i_d"),
        ("BossRush", "boss_rush_achieve", "reward_i_d"),
        ("BossRush", "boss_rush_rank", "reward_i_d"),
        ("CollectionItem", "collect_item_photo_item", "reward_i_d"),
        ("CollectionItem", "collection_item_book", "reward_i_d"),
        ("CollectionItem", "collection_item_data", "reward_i_d"),
        ("CollectionItem", "collection_item_file", "reward_i_d"),
        ("CollectionItem", "collection_item_item", "reward_i_d"),
        ("Dungeon", "dungeon", "reward_i_d"),
        ("Manual", "manual", "un_lock_reward_i_d"),
        ("Manual", "manual_dungeon", "un_lock_reward_i_d"),
    ] {
        let mut named = Vec::new();
        for row in catalog.rows(file, table) {
            ids(row, field, &mut named);
        }
        if table == "scenic" {
            let badges = catalog.global_config_u32("MoonStone_ChangeReward");
            named.push(u64::from(badges.unwrap()));
        }
        named.sort_unstable();
        named.dedup();
        // 5033290 holds only a badge its makers named "偷笑挑战徽章（测试）". Test items are never given
        // out, so its claim is refused and nothing is marked.
        named.retain(|&id| !matches!(id, 0 | 999_999_999 | 5_033_290));
        assert!(!named.is_empty(), "{file}.{table}");
        for id in named {
            let id = u32::try_from(id).unwrap();
            for level in 1..=top {
                let paid = catalog
                    .reward_specs(catalog.reward_reference(id), level)
                    .is_some_and(|items| {
                        items.iter().any(|i| i.need_items.is_empty() && i.min > 0)
                    });
                assert!(paid, "{file}.{table}: reward {id} at level {level}");
            }
        }
    }
}

/// Draws on the limited banner that is open on the test's date until both kinds of SSR have come,
/// and follows the count the way the banner's rules in the game describe it.
#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn only_the_limited_character_starts_the_count_again() {
    const BANNER: u32 = 203_017;
    const LIMITED: u32 = 302_003;
    const TICKET: u32 = 110;
    const KEY: u32 = lh_domain::gacha::PITY_KEY_LIMITED_CHAR;

    let rig = new_rig().await;
    set_balance(&rig.store, TICKET, 100_000).await;
    let (mut lost, mut won, mut longest, mut count) = (0, 0, 0_u32, 0_u32);
    for round in 0..500 {
        let out = rig
            .run(
                Gacha,
                1,
                cmd::GACHA_REQ,
                &format!("limited-{round}"),
                &pb::GachaReq {
                    gacha_id: BANNER,
                    is_single: false,
                },
            )
            .await;
        assert_eq!(out.reply.status, OK, "round {round}");
        let mut tx = rig.store.begin().await.unwrap();
        let records = tx.list_gacha_records_all(PLAYER).await.unwrap();
        let pity = tx.load_gacha_pity(PLAYER, KEY).await.unwrap().unwrap();
        tx.commit().await.unwrap();
        assert_eq!(records.len(), (round + 1) * 10);

        let limited_now = records.iter().filter(|r| r.item_id == LIMITED).count();
        let others_now = records
            .iter()
            .filter(|r| {
                r.item_id != LIMITED
                    && rig.catalog.0.character_row(r.item_id).is_some()
                    && rig.catalog.0.item_quality(r.item_id) == Some(4)
            })
            .count();
        if limited_now == won {
            count += 10;
            assert_eq!(pity.pity_count, count, "round {round}");
        } else {
            assert!(pity.pity_count < 10, "round {round}");
            count = pity.pity_count;
        }
        longest = longest.max(count);
        assert!(!pity.big_guarantee_active);
        lost = others_now;
        won = limited_now;
        if lost > 0 && won > 0 {
            break;
        }
    }
    assert!(lost > 0 && won > 0, "lost {lost}, won {won}");
    assert!(longest < 70);
}

/// Chests of the world follow `Reward.world_level_pool`, with the five mixes of gear the project owner
/// chose on 02/01/2027, in every world and at every world level.
#[test]
#[ignore = "requires pinned CN catalog"]
fn world_chests_follow_the_game_tables() {
    use std::collections::{BTreeMap, BTreeSet};
    let catalog = load_cn_catalog().0;
    let listed: BTreeSet<u64> = catalog
        .rows("Reward", "reward_item_pool")
        .iter()
        .filter(|row| {
            let id = row["i_d"].as_u64().unwrap();
            matches!(id, 1_000_001 | 1_000_011 | 1_000_041 | 1_010_103)
                || (1_020_100..1_020_400).contains(&id)
                || (1_520_300..1_520_400).contains(&id)
        })
        .flat_map(|row| row["reward_item_pool_group"].as_array().unwrap())
        .map(|item| item["item_i_d"].as_u64().unwrap())
        .collect();
    for scene in [1, 2, 3, 4, 5, 6, 1001, 1002, 1003] {
        for world_level in 0..=6 {
            let mut mixes = BTreeMap::new();
            for seed in 0..150 {
                let loot = catalog.world_chest_loot(
                    scene,
                    seed as u32 % 50,
                    10_101,
                    1 + seed as u32 % 50,
                    world_level,
                    seed,
                    &BTreeSet::new(),
                    Default::default(),
                );
                let (mut armor, mut weapons, mut gold, mut drinks) = (0, 0, 0, 0);
                for &(id, count) in &loot {
                    assert!(listed.contains(&u64::from(id)), "{id} is in no table");
                    match catalog.item_tag(id) {
                        Some(2) => weapons += count,
                        Some(3) => armor += count,
                        Some(19) => drinks += count,
                        _ if id == 101 => gold += count,
                        _ => assert!(count <= 9, "{id} x{count}"),
                    }
                    if matches!(catalog.item_tag(id), Some(2 | 3)) && world_level < 2 {
                        assert!(catalog.item_quality(id).unwrap_or(0) <= 1);
                    }
                }
                assert!((10..=90).contains(&gold) && (1..=5).contains(&drinks));
                *mixes.entry((armor, weapons)).or_insert(0) += 1;
            }
            let kinds: Vec<_> = mixes.keys().copied().collect();
            assert_eq!(kinds, [(0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]);
            assert!(mixes.values().all(|&n| n >= 12), "{scene}: {mixes:?}");
        }
    }
}
