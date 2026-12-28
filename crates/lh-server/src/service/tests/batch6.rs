use super::*;
use lh_application::canonical::{CanonicalImport, import_canonical};
use lh_catalog::{MANIFEST, sha256};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

async fn send_expect<R: Message + Default>(
    client: &mut Client,
    req: MsgId,
    rsp: MsgId,
    body: impl Message,
) -> R {
    let (packet, cs_seq_id) = client.counters.next(req);
    client
        .socket
        .send(Frame::message(req, packet, cs_seq_id, &body))
        .await
        .unwrap();
    loop {
        let frame = client.next().await;
        if frame.msg_id() == rsp {
            assert_eq!(frame.head.packet_id, packet);
            return frame.decode_message().unwrap();
        }
    }
}

async fn rpc_after_boot_activity_notices<R: Message + Default>(
    client: &mut Client,
    req: MsgId,
    rsp: MsgId,
    body: impl Message,
) -> R {
    let (packet, cs_seq_id) = client.counters.next(req);
    client
        .socket
        .send(Frame::message(req, packet, cs_seq_id, &body))
        .await
        .unwrap();
    loop {
        let frame = client.next().await;
        if frame.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
            || (frame.head.packet_id == 0
                && matches!(
                    frame.msg_id(),
                    cmd::ACTIVITY_CHANGE_NOTICE
                        | cmd::ACTIVITY_SIGN_IN_DATA_NOTICE
                        | cmd::ACTIVITY_QUEST_DATA_NOTICE
                        | cmd::ACTIVITY_REGULAR_DATA_NOTICE
                        | cmd::ACTIVITY_TURNTABLE_DATA_NOTICE
                        | cmd::ACTIVITY_GIFT_DATA_NOTICE
                        | cmd::SCENE_WEATHER_CHANGE_NOTICE
                        | cmd::BLESS_TREE_NOTICE
                        | cmd::PACK_NOTICE
                        | cmd::LIFE_PROFICIENCY_NOTICE
                        | cmd::LIFE_ACHIEVE_NOTICE
                        | cmd::LIFE_SKILL_LEVEL_UP_NOTICE
                        | cmd::ACHIEVE_NOTICE
                        | cmd::ACHIEVE_FINISH_NOTICE
                ))
        {
            continue;
        }
        assert_eq!(
            (frame.msg_id(), frame.head.packet_id, frame.head.seq_id),
            (rsp, packet, client.response_sequence)
        );
        return frame.decode_message().unwrap();
    }
}

const FAIL: i32 = pb::StatusCode::Fail as i32;

#[tokio::test]
async fn timeline_login_and_ping_reset_daily_quests_and_weekly_pass_on_boundary() {
    use super::super::timeline::RequestTime;
    use lh_application::{
        handlers::{
            events_and_activities::ActivitiesRepository,
            progression::{ProgressionRepository, QuestRow},
        },
        ports::{Repository, UnitOfWork},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }
    // Day 4 from the epoch is Monday. Pick a future Monday and test its exact CN 05:00.
    let boundary = ((4 + 52 * 61 * 7) * 86_400 - 10_800) * 1_000;
    let clock = Arc::new(TestClock(AtomicI64::new(boundary - 1_000)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    let mut pass = tx.load_battle_pass_tx(player, 1).await.unwrap();
    pass.claimed_quests = vec![101, 102, 103];
    pass.week_exp = 750;
    pass.total_exp = 2250;
    tx.save_battle_pass_tx(player, &pass).await.unwrap();
    for (id, kind) in [(200_011, 2), (200_012, 4)] {
        tx.upsert_quest(
            player,
            &QuestRow {
                quest_id: id,
                quest_type: kind,
                status: 3,
                complete_count: 1,
                bonus_times: 0,
                activity_id: 0,
                conditions: Vec::new(),
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(batch6_catalog(dir.path())),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move {
            run(listener, &store, mode, shutdown).await.unwrap();
        }
    });
    let (mut client, _, main, _, _) = boot_client(addr).await;
    assert!(
        main.quest_detail
            .unwrap()
            .quests
            .iter()
            .any(|q| q.quest_id == 200_012 && q.status == 3)
    );
    clock.0.store(boundary, Ordering::SeqCst);
    let _: pb::PlayerPingRsp = send_expect(
        &mut client,
        cmd::PLAYER_PING_REQ,
        cmd::PLAYER_PING_RSP,
        pb::PlayerPingReq::default(),
    )
    .await;
    clock.0.store(boundary + 1_000, Ordering::SeqCst);
    let _: pb::PlayerPingRsp = send_expect(
        &mut client,
        cmd::PLAYER_PING_REQ,
        cmd::PLAYER_PING_RSP,
        pb::PlayerPingReq::default(),
    )
    .await;
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.get_quest(player, 200_012).await.unwrap().unwrap().status,
        0
    );
    assert_eq!(
        tx.get_quest(player, 200_011).await.unwrap().unwrap().status,
        3
    );
    let pass = tx.load_battle_pass_tx(player, 1).await.unwrap();
    assert_eq!(
        (pass.week_exp, pass.total_exp, pass.claimed_quests),
        (0, 2250, vec![103])
    );
    tx.rollback().await.unwrap();
    assert_eq!(RequestTime::new(boundary, true).client_millis(), boundary);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn timeline_pinned_content_windows_cover_the_frozen_client_calendar() {
    use super::super::timeline::RequestTime;
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    for (file, table, expected) in [
        ("Activity", "activity", 18),
        ("Gacha", "info", 65),
        ("Shop", "info", 73),
    ] {
        let active: Vec<_> = catalog
            .rows(file, table)
            .iter()
            .filter_map(|row| {
                let open = row["opening_time"].as_str().unwrap_or("");
                let close = row["closing_time"].as_str().unwrap_or("9999");
                (open <= "2026-11-26 14:48:57" && close >= "2026-11-26 14:48:57")
                    .then_some((open, close))
            })
            .collect();
        assert_eq!(active.len(), expected);
        assert!(
            active
                .iter()
                .all(|&(open, close)| open <= "2026-11-26 05:00:00"
                    && close >= "2026-11-27 05:00:00")
        );
    }
    let dec_13_sec = 1_797_134_400_i64; // 2026-12-13 12:00:00 UTC+8
    let dec_13_ms = dec_13_sec * 1_000;
    assert_eq!(
        catalog.abyss_active_season_id(dec_13_sec),
        30,
        "2026-12-13 host time must select Abyss Season 30"
    );
    assert_eq!(
        catalog.open_bless_tree_ids(dec_13_sec),
        vec![10013, 20004, 50016],
        "2026-12-13 host time must open BlessingTrees 10013, 20004, 50016"
    );
    assert!(
        catalog.active_activity_ids(dec_13_sec).contains(&260730106),
        "2026-12-13 host time must have Sign-In 260730106 active"
    );
    let capture = 1_795_675_737_000;
    assert_eq!(RequestTime::new(capture, true).client_millis(), capture);
    assert_eq!(RequestTime::new(dec_13_ms, true).client_millis(), dec_13_ms);
}

#[derive(Clone, PartialEq, prost::Message)]
struct StatusOnly {
    #[prost(int32, tag = "1")]
    status: i32,
}

async fn save_found_rift(store: &SqliteStore, player: PlayerId, found_ms: i64) {
    use lh_application::handlers::companions_and_dispatch::{
        CompanionsRepository, IntervalStateRow,
    };
    use lh_application::ports::{Repository, UnitOfWork};
    let mut tx = store.begin().await.unwrap();
    tx.save_interval_tx(player, &IntervalStateRow::found(101, found_ms, 172_800_000))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn send_bytes_status(client: &mut Client, req: MsgId, rsp: MsgId, bytes: &[u8]) -> i32 {
    let (packet, cs_seq_id) = client.counters.next(req);
    client
        .socket
        .send(Frame {
            head: pb::PacketHead {
                msg_id: req.0,
                packet_id: packet,
                seq_id: cs_seq_id,
                ..pb::PacketHead::default()
            },
            body: bytes.to_vec().into(),
        })
        .await
        .unwrap();
    loop {
        let frame = client.next().await;
        if frame.msg_id() == rsp {
            assert_eq!(frame.head.packet_id, packet);
            return frame.decode_message::<StatusOnly>().unwrap().status;
        }
    }
}

pub(super) fn batch6_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("batch6_catalog");
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut files = BTreeMap::new();
    let mut add = |name: &str, value: Value| {
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(cat_dir.join(name), &bytes).unwrap();
        files.insert(
            name.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    };

    add(
        "data/GlobalConfig.json",
        json!({
            "config": {
                "datas": [
                    {"key": "MaxPublicChannelId", "values": ["10000"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_Level_Max", "values": ["50"]},
                    {"key": "Gacha_Record_Page_Count", "values": ["5"]},
                    {"key": "Gacha_Character_Quality4_Reward", "values": ["111:16"]},
                    {"key": "Gacha_Character_Quality3_Reward", "values": ["111:3"]},
                    {"key": "BattlePass_BuyExp_Currency", "values": ["102:50:1000"]},
                    {"key": "Mail_CollectMax_Count", "values": ["30"]},
                    {"key": "GardenPasswordLen", "values": ["4"]},
                    {"key": "GardenPasswordExpireTime", "values": ["259200"]},
                    {"key": "HomeLikesNum", "values": ["10"]},
                    {"key": "Fashion_ColoringPlan_Count", "values": ["3"]},
                    {"key": "Fashion_ColoringPlan_Price", "values": ["102:100"]},
                    {"key": "WishListsMaximumNumber", "values": ["2"]}
                ]
            }
        }),
    );

    let items = vec![
        json!({"i_d": 1, "new_bag_item_tag": 27}),
        json!({"i_d": 10, "new_bag_item_tag": 9}),
        json!({"i_d": 11, "new_bag_item_tag": 25}),
        json!({"i_d": 5030, "new_bag_item_tag": 33}),
        json!({"i_d": 5113, "new_bag_item_tag": 33}),
        json!({"i_d": 12, "new_bag_item_tag": 31}),
        json!({"i_d": 101, "new_bag_item_tag": 9}),
        json!({"i_d": 102, "new_bag_item_tag": 9}),
        json!({"i_d": 104, "new_bag_item_tag": 9}),
        json!({"i_d": 108, "new_bag_item_tag": 9}),
        json!({"i_d": 110, "new_bag_item_tag": 9}),
        json!({"i_d": 111, "new_bag_item_tag": 9}),
        json!({"i_d": 112, "new_bag_item_tag": 9}),
        json!({"i_d": 117, "new_bag_item_tag": 9}),
        json!({"i_d": 601, "new_bag_item_tag": 2}),
        json!({"i_d": 678, "new_bag_item_tag": 2}),
        json!({"i_d": 679, "new_bag_item_tag": 3}),
        json!({"i_d": 681, "new_bag_item_tag": 3}),
        json!({"i_d": 602, "new_bag_item_tag": 9}),
        json!({"i_d": 603, "new_bag_item_tag": 9}),
        json!({"i_d": 6044, "new_bag_item_tag": 9}),
        json!({"i_d": 777, "new_bag_item_tag": 20, "relate_i_d": 777}),
        json!({"i_d": 8001, "new_bag_item_tag": 21, "relate_i_d": 8001}),
        json!({"i_d": 10_040, "new_bag_item_tag": 5, "quality": 4}),
        json!({"i_d": 31_000, "new_bag_item_tag": 9}),
        json!({"i_d": 30_001, "new_bag_item_tag": 9}),
        json!({"i_d": 54_000_001, "new_bag_item_tag": 5, "quality": 4}),
        json!({"i_d": 101_001, "new_bag_item_tag": 7, "quality": 3}),
        json!({"i_d": 401_004, "new_bag_item_tag": 7, "quality": 4}),
        json!({"i_d": 5_023_046, "new_bag_item_tag": 9}),
        json!({"i_d": 100_000_022, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_032, "new_bag_item_tag": 22}),
    ];
    add("data/Item.json", json!({"item": {"datas": items}}));

    add(
        "data/PlayerUnlock.json",
        json!({
            "player_unlock": {
                "datas": [
                    {"i_d": 100_000_022, "item_i_d": 100_000_022, "new_unlock_function_type": 23},
                    {"i_d": 100_000_032, "item_i_d": 100_000_032, "new_unlock_function_type": 0}
                ]
            }
        }),
    );

    add(
        "data/Character.json",
        json!({
            "character": {
                "datas": [
                    {"i_d": 101, "new_weapon_system_type": 7},
                    {"i_d": 102, "new_weapon_system_type": 7},
                    {"i_d": 101_001, "hair": 1, "clothes": 1, "hat": 0, "ornament": 0},
                    {"i_d": 401_004, "hair": 2, "clothes": 2, "hat": 0, "ornament": 0}
                ]
            }
        }),
    );
    add(
        "data/Weapon.json",
        json!({"weapon": {"datas": [{"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1}, {"i_d": 678, "new_weapon_system_type": 7, "weapon_property_i_d": 1}]}}),
    );
    add(
        "data/Armor.json",
        json!({"armor": {"datas": [{"i_d": 679, "new_equip_type": 3, "armor_property_i_d": 1}, {"i_d": 681, "new_equip_type": 2, "armor_property_i_d": 1}]}}),
    );
    add(
        "data/Poster.json",
        json!({
            "poster": {"datas": [{"i_d": 10_040, "item_i_d": 10_040, "illustration_i_d": 10_040, "property_i_d": 1}, {"i_d": 54_000_001, "item_i_d": 54_000_001, "illustration_i_d": 54_000_001, "property_i_d": 1}]},
            "poster_illustration": {"datas": [{"i_d": 54_000_001}]},
            "poster_property": {"datas": []}
        }),
    );
    add(
        "data/Fashion.json",
        json!({"fashion_info": {"datas": [{"i_d": 8001}]}}),
    );
    add("data/Head.json", json!({"head": {"datas": [{"i_d": 777}]}}));
    add(
        "data/Manual.json",
        json!({
            "manual": {"datas": [{"manual_items": [{"flag_i_d": 7, "un_lock_reward_i_d": 0}]}]},
            "manual_dungeon": {"datas": []}
        }),
    );
    add(
        "data/Achieve.json",
        json!({"achieve": {"datas": [{"i_d": 88}, {"i_d":101,"new_achieve_condition":82,"new_function_of_achievement":19,"count_param":1},
            {"i_d": 91_001, "param": [602], "count_param": 1},
            {"i_d": 91_002, "param": [602], "count_param": 2}]}}),
    );

    add(
        "data/Reward.json",
        json!({
            "reward_pool": {
                "datas": [
                    {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 30}]}
                ]
            }
        }),
    );

    add(
        "data/Gacha.json",
        json!({
            "info": {
                "datas": [
                    {"i_d": 1000, "new_u_i_gacha_type": 1, "method1_i_d": 2000,
                     "consume_item2_i_d": 104, "method2_count": 10, "consume_item2_num": 8,
                     "max_times": 50, "big_guarantee_pool_i_d": 400},
                    {"i_d": 9901, "new_u_i_gacha_type": 2, "method1_i_d": 2000,
                     "consume_item1_i_d": 104, "method1_count": 1, "consume_item1_num": 1,
                     "closing_time": "2026-10-31 23:59:59"},
                    {"i_d": 9902, "new_u_i_gacha_type": 2, "method1_i_d": 2000,
                     "consume_item1_i_d": 104, "method1_count": 1, "consume_item1_num": 1,
                     "closing_time": "2026-11-01 00:00:00"},
                    {"i_d": 9903, "new_u_i_gacha_type": 2, "method1_i_d": 2000,
                     "consume_item1_i_d": 104, "method1_count": 1, "consume_item1_num": 1,
                     "closing_time": "2026-11-01 00:00:01"},
                    {"i_d": 990_004, "new_u_i_gacha_type": 2, "method1_i_d": 2000,
                     "consume_item1_i_d": 104, "method1_count": 1, "consume_item1_num": 1,
                     "closing_time": "2026-10-31 23:59:59"},
                    {
                        "i_d": 2000,
                        "new_u_i_gacha_type": 2,
                        "new_show_type": 1,
                        "method1_i_d": 2000,
                        "consume_item1_i_d": 104,
                        "method1_count": 1,
                        "consume_item1_num": 1,
                        "consume_item2_i_d": 104,
                        "method2_count": 10,
                        "consume_item2_num": 10,
                        "optional_num": 10,
                        "optional_pool_i_d": 500,
                        "big_guarantee_pool_i_d": 400
                    },
                    {
                        "i_d": 903_000,
                        "opening_time": "2026-11-01 00:00:00",
                        "closing_time": "2027-02-09 23:59:59",
                        "new_u_i_gacha_type": 3,
                        "new_show_type": 1,
                        "method1_i_d": 3000,
                        "consume_item1_i_d": 110,
                        "method1_count": 1,
                        "consume_item1_num": 1,
                        "consume_item2_i_d": 110,
                        "method2_count": 10,
                        "consume_item2_num": 10,
                        "character_i_d1": 401_004,
                        "big_guarantee_pool_i_d": 3000,
                        "card_pool_range": [903_000, 903_001]
                    },
                    {
                        "i_d": 903_001,
                        "opening_time": "2026-11-01 00:00:00",
                        "closing_time": "2027-02-09 23:59:59",
                        "new_u_i_gacha_type": 3,
                        "new_show_type": 1,
                        "method1_i_d": 3000,
                        "consume_item1_i_d": 110,
                        "method1_count": 1,
                        "consume_item1_num": 1,
                        "consume_item2_i_d": 110,
                        "method2_count": 10,
                        "consume_item2_num": 10,
                        "character_i_d1": 401_004,
                        "big_guarantee_pool_i_d": 3000
                    },
                    {
                        "i_d": 905_000,
                        "opening_time": "2026-11-01 00:00:00",
                        "closing_time": "2027-02-09 23:59:59",
                        "new_u_i_gacha_type": 4,
                        "new_show_type": 3,
                        "method1_i_d": 5000,
                        "consume_item1_i_d": 110,
                        "method1_count": 1,
                        "consume_item1_num": 1,
                        "consume_item2_i_d": 110,
                        "method2_count": 10,
                        "consume_item2_num": 10,
                        "poster_i_d1": 10_040,
                        "big_guarantee_pool_i_d": 5000
                    }
                ]
            },
            "pool": {
                "datas": [
                    {"i_d": 2000, "items": [{"free_gacha_pool_i_d": 100}]},
                    {"i_d": 3000, "items": [{"free_gacha_pool_i_d": 100}, {"free_gacha_pool_i_d": 3000}]},
                    {"i_d": 5000, "items": [{"free_gacha_pool_i_d": 5000}]}
                ]
            },
            "reward_pool": {
                "datas": [
                    {"i_d": 100, "items": [{"item_i_d": 101_001}]},
                    {"i_d": 400, "items": [{"item_i_d": 401_004}]},
                    {"i_d": 500, "items": [{"item_i_d": 401_004}]},
                    {"i_d": 3000, "items": [{"item_i_d": 401_004}]},
                    {"i_d": 5000, "items": [{"item_i_d": 10_040}]}
                ]
            }
        }),
    );

    add(
        "data/Cooking.json",
        json!({
            "cook_food": {
                "datas": [{
                    "i_d": 7001,
                    "cook_level": 1,
                    "need_item_i_d": 11,
                    "need_item_count": 2,
                    "cook_food_items": [{"food_item_i_d": 601, "food_item_count": 3}],
                    "get_item_i_d": 602,
                    "cook_food_quest_rewards": [{"achieve_condition_i_d": 91_001, "reward_i_d": 201},
                                                 {"achieve_condition_i_d": 91_002, "reward_i_d": 201}]
                }]
            },
            "cook_level": {
                "datas": [
                    {"i_d": 1, "upgrade_level_by_proficiency": 10, "need_item_i_d": 101, "need_item_count": 20},
                    {"i_d": 2, "upgrade_level_by_proficiency": 10, "need_item_i_d": 101, "need_item_count": 999_999},
                    {"i_d": 3, "upgrade_level_by_proficiency": 10}
                ]
            },
            "cook_spell": {
                "datas": [{
                    "i_d": 11_001,
                    "cook_spell_items": [{"level": 1, "need_cook_level": 2, "need_time": 0, "need_currency_i_d": 101, "need_currency_count": 15}]
                }]
            }
        }),
    );
    add(
        "data/Make.json",
        json!({
            "make_item": {
                "datas": [{"i_d": 7002, "make_level": 1, "need_item_i_d": 0, "need_item_count": 0, "make_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 603}]
            }
        }),
    );
    add(
        "data/Handicraft.json",
        json!({
            "handicraft_item": {
                "datas": [{"i_d": 7003, "handicraft_level": 1, "need_item_i_d": 0, "need_item_count": 0, "handicraft_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 603}]
            }
        }),
    );
    add(
        "data/Spin.json",
        json!({
            "spin_item": {
                "datas": [{"i_d": 7004, "spin_level": 1, "need_item_i_d": 0, "need_item_count": 0, "spin_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 603}]
            }
        }),
    );
    add(
        "data/Fishing.json",
        json!({"fishing_info": {"datas": [{"i_d": 5_023_046, "item_i_d": 5_023_046, "new_day_type": 2}]}}),
    );
    add(
        "data/FishPond.json",
        json!({"fish_pond": {"datas": [{"i_d": 1001, "fish_pond_pool": 1001}]}}),
    );
    add(
        "data/HomeItem.json",
        json!({
            "home_item": {"datas": [{"i_d": 30_001, "new_home_item_type": 1}, {"i_d": 31_000, "new_home_item_type": 1, "home_item_point_num": 1193}]},
            "room_decor": {"datas": [{"i_d": 40_001, "pos_decor_info": [{"pos_i_d": 1}]}]}
        }),
    );
    add(
        "data/ActivitySign.json",
        json!({
            "activity_sign": {"datas": [{"i_d": 101, "activity_sign_item": [{"days": 1, "activity_sign_reward_item": [{"item_i_d": 102, "item_num": 50}]}]}]}
        }),
    );
    add(
        "data/ActivityQuest.json",
        json!({
            "activity_quest": {"datas": [{"i_d": 1001, "activity_quest_reward_i_d": 1001, "activity_quest_achieve_items": [{"achieve_i_d": 1, "activity_quest_item": [{"item_i_d": 101, "item_num": 250}]}]}]},
            "activity_quest_reward": {"datas": [{"i_d": 1001, "activity_quest_reward_item": [{"index": 1, "condition_item_i_d": 0, "condition_item_num": 0, "reward_item_i_d": 102, "reward_item_num": 40}]}]}
        }),
    );
    add(
        "data/ActivityRegular.json",
        json!({
            "activity_regular": {"datas": [{"i_d": 201, "daily_pool_i_d": 201}]},
            "activity_regular_pool": {"datas": [{"i_d": 201, "activity_regular_pool_item": [{"achieve_i_d": 1, "activity_regular_pool_reward_item": [{"item_i_d": 101, "item_num": 150}]}]}]}
        }),
    );
    add(
        "data/ActivityGift.json",
        json!({
            "activity_gift": {"datas": [{"i_d": 301, "activity_gift_item": [{"achieve_i_d": 1, "a_activity_gift_reward_item": [{"item_i_d": 102, "item_num": 25}]}]}]}
        }),
    );
    add(
        "data/BattlePass.json",
        json!({
            "battle_pass": {
                "datas": [{
                    "i_d": 1,
                    "day_quest_i_d": 1,
                    "week_quest_i_d": 2,
                    "season_quest_i_d": 3,
                    "battle_pass_level_ups": [
                        {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 100}]},
                        {"level": 2, "battle_pass_reward": [{"item_i_d": 102, "item_num": 50}]},
                        {"level": 3, "battle_pass_reward": [{"item_i_d": 102, "item_num": 50}]}
                    ]
                }]
            },
            "battle_pass_queset": {
                "datas": [{"i_d": 1, "battle_pass_queset_item": [{"achieve_i_d": 101, "exp": 1000}]},
                          {"i_d": 2, "battle_pass_queset_item": [{"achieve_i_d": 102, "exp": 1000}]},
                          {"i_d": 3, "battle_pass_queset_item": [{"achieve_i_d": 103, "exp": 1000}]}]
            }
        }),
    );
    add(
        "data/ActivityTurntable.json",
        json!({
            "activity_turntable": {"datas": [{"i_d": 501, "turntable_pool_i_d": 501, "cost_item_i_d": 108, "first_one_need_item_num": 6, "one_need_item_num": 4}]},
            "turntable_pool": {"datas": [{"i_d": 501, "turntable_pool_item": [{"index": 1, "item_i_d": 102, "item_num": 20, "weight": 100, "limit_num": 7}]}]}
        }),
    );
    add(
        "data/RestaurantGame.json",
        json!({
            "restaurant_desk_bag": {"datas": [{"i_d": 801, "restaurant_desk_bag_group_info": [{"bag_i_d": 1}, {"bag_i_d": 2}, {"bag_i_d": 3, "unlock_dungon_i_d": 801}]}]},
            "restaurant_random_pool": {"datas": [{"i_d": 101, "activity_i_d": 801, "restaurant_random_pool_group_info": [{"food_id": 1}], "rate_min": 3, "rate_max": 3}]},
            "restaurant_game_food": {"datas": [{"i_d": 801, "restaurant_game_food_group_info": [
                {"food_i_d": 1, "food_level": 1, "food_type": 1, "synthetic_target": 2, "recycling_price_min": 7, "recycling_price_max": 7},
                {"food_i_d": 2, "food_level": 2, "food_type": 1, "synthetic_target": 0, "recycling_price_min": 15, "recycling_price_max": 15}
            ]}]},
            "restaurant_dungeon": {"datas": [{"i_d": 801, "activity_i_d": 801, "restaurant_dungeon_group_info": [{"food_level": 1, "order_quantity": 1, "food_type": 1}]}]},
            "restaurant_game_quest": {"datas": [{"i_d": 801, "restaurant_game_quest_group_info": [{"game_quest_i_d": 1, "game_coin_i_d": 117, "game_coin": 15, "param": 801}]}]}
        }),
    );
    add(
        "data/InteractionActivity.json",
        json!({
            "activity_interaction": {"datas": [{"i_d": 701, "object_i_d": 1, "activity_interaction_item": [{"index": 1, "reward_pool_group_i_d": 201, "output_ceiling": 5, "reset_type": 1}]}]},
            "full_server_activity": {"datas": [{"i_d": 701, "full_server_activity_item": [{"index": 1, "completion_count": 5, "full_server_activity_reward_item": [{"item_i_d": 102, "item_num": 25}]}]}]}
        }),
    );
    add(
        "data/ActivityJinli.json",
        json!({"jinli": {"datas": [{"i_d": 260_326_180, "params2": 6044}]}}),
    );
    add(
        "data/Explore.json",
        json!({
            "explore_area": {"datas": [{"i_d": 10_101, "need_time": 600, "quick_need_item": 102, "quick_need_item_count": 1, "explore_area_item": [{"rewar_item_i_d": 101}]}]},
            "explore_activity": {"datas": [{"i_d": 901, "need_time": 14400, "quick_need_item": 102, "quick_need_item_count": 1, "special_reward_item_i_d": 102, "explore_activity_item": [{"rewar_item_i_d": 101}]}]},
            "explore_interval": {"datas": [{"i_d": 101, "time": 14400, "quick_need_item": 102, "quick_need_item_count": 1}]}
        }),
    );
    add(
        "data/Pet.json",
        json!({
            "pet": {"datas": [{"i_d": 200_001_001, "monster_i_d": 1001, "release_reward": [10_002]}]},
            "release_reward": {"datas": [{"i_d": 10_002, "release_reward_item": [{"release_reward_i_d": 101, "release_reward_count": 200}]}]}
        }),
    );
    add(
        "data/Action.json",
        json!({"action_info": {"datas": [{"i_d": 10_001}]}}),
    );
    add(
        "data/Expression.json",
        json!({
            "expression": {"datas": [{"i_d": 20_001}]},
            "catcher": {"datas": [
                {"i_d": 120_000, "need_item_i_d": 200_100_001, "need_item_count": 1},
                {"i_d": 120_006, "need_item_i_d": 200_100_007, "need_item_count": 1}
            ]}
        }),
    );
    add(
        "data/MusicNote.json",
        json!({"music_note": {"datas": [{"i_d": 30_001}]}}),
    );
    let world_levels: Vec<_> = (1..=6)
        .map(|id| json!({"i_d": id, "level": id - 1, "monster_level": id * 10}))
        .collect();
    add(
        "data/Level.json",
        json!({
            "world_level": {"datas": world_levels},
            "player_level": {"datas": [{"i_d": 1, "need_exp": 100, "reward_i_d": 201}]}
        }),
    );

    add(
        "data/Shop.json",
        json!({
            "info": {"datas": [{"i_d": 900, "grid_i_d": 900}]},
            "grid": {"datas": [{"i_d": 900, "items": [
                {"grid_i_d": 1, "shop_pool_i_d": 9001},
                {"grid_i_d": 2, "shop_pool_i_d": 9002, "first_buy_shop_pool_i_d": 9003},
                {"grid_i_d": 3, "shop_pool_i_d": 9001}
            ]}]},
            "pool": {"datas": [
                {"i_d": 9001, "items": [{"index": 1, "item_i_d": 101, "shop_currency_item": [{"currency_i_d": 102, "price": 1}]}]},
                {"i_d": 9002, "items": [{"index": 1, "item_i_d": 101, "shop_currency_item": [{"currency_i_d": 102, "price": 2}]}]},
                {"i_d": 9003, "items": [{"index": 1, "item_i_d": 101, "shop_currency_item": [{"currency_i_d": 102, "price": 1}]}]}
            ]}
        }),
    );
    add(
        "data/Scene.json",
        json!({"scene": {"datas": [{"i_d": 1, "scene_name": "World"}, {"i_d": 9999, "scene_name": "Garden"}]}}),
    );
    add(
        "data/Ability.json",
        json!({"ability": {"datas": [{"i_d": 1, "level_info": [{"level": 2}]}]}}),
    );
    add(
        "data/Story.json",
        json!({
            "story": {
                "datas": [{
                    "i_d": 1_000_001,
                    "lv_unlock": 1,
                    "quest_i_d": 100_011,
                    "reward": 2_010_101,
                    "review_i_d": 1_000_001
                }]
            }
        }),
    );
    add(
        "data/Quest.json",
        json!({
            "quest": {
                "datas": [
                    {"i_d": 100_011, "reward": 201, "first_reward": 201, "new_type": 1},
                    {"i_d": 200_011, "reward": 201, "first_reward": 201, "new_type": 2},
                    {"i_d": 200_012, "reward": 201, "new_type": 4}
                ]
            }
        }),
    );

    let manifest = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest), "m0_synthetic").unwrap())
}

pub(super) async fn setup_batch6(dir_path: &Path) -> SqliteStore {
    let store = SqliteStore::open(&dir_path.join("batch6.sqlite3"), 4)
        .await
        .unwrap();
    seed_batch6(&store, false).await;
    store
}

async fn seed_batch6(store: &SqliteStore, retained_appearance: bool) {
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save["characters"]["roster"].as_array_mut().unwrap() {
        c["appearance"] = json!({});
    }
    save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save["boot_projections"] = json!({
        "m1_boot_v1_2.ability_nodes": {"state": "known"},
        "m1_boot_v1_2.explore_dispatch": {"state": "known", "explore": [], "activityExplore": []},
        "m1_boot_v1_2.mails": {
            "state": "known",
            "mails": [{
                "mail_id": 9001,
                "model_id": 0,
                "mail_state": 2,
                "sender": "System",
                "send_time": 1_700_000_000,
                "content_type": 1,
                "title": "Welcome",
                "content": "Gift",
                "overdueDay": 30,
                "reward": [],
                "items": [{"itemId": 102, "num": 50}],
                "is_questionnaire": false,
                "collect_status": false,
                "is_gem_duel": false
            }]
        }
    });
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (30_001, 1),
        (11_u32, 100_i64),
        (101, 5_000),
        (102, 1_000),
        (104, 15),
        (108, 30),
        (110, 75),
        (117, 100),
        (601, 20),
        (6044, 5),
        (200_100_001, 60),
        (200_100_007, 3),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    if retained_appearance {
        save["equipment_and_loadouts"]["instanced_gear"][0]["main_stats"]["inscription1"] =
            json!(7002);
        save["appearances_and_outfits"]["character_presets"][0]["clothes"] = json!(8001);
        save["appearances_and_outfits"]["character_presets"][0]["clothes_dye"] = json!(2);
    }
    let mut from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    if retained_appearance {
        from_json.retained.extend([
            (
                "canonical_dmp_v3.fashion_dye_schemes",
                json!([{
                    "outfit_id": 8001, "scheme_index": 2, "is_unlocked": true,
                    "colors_json": "[{\"pos\":1,\"red\":11,\"green\":22,\"blue\":33}]"
                }]),
            ),
            (
                "canonical_dmp_v3.player_model_extras",
                json!({"pendant_id": 9001}),
            ),
            (
                "canonical_dmp_v3.weapon_inscriptions",
                json!([{
                    "inscription_id": 7001, "level": 3
                }]),
            ),
        ]);
    }
    import_canonical(
        store,
        &from_json,
        &"b".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
}

async fn spawn_b6(
    store: &SqliteStore,
    catalog: VerifiedCatalog,
) -> (
    std::net::SocketAddr,
    CancellationToken,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    fishing_delay_override_ms: Some(10),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });
    (address, shutdown, task)
}

async fn spawn_b6_at(
    store: &SqliteStore,
    catalog: VerifiedCatalog,
    cn_datetime: &str,
) -> (
    std::net::SocketAddr,
    CancellationToken,
    tokio::task::JoinHandle<()>,
) {
    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn unix_millis(&self) -> i64 {
            self.0
        }
    }
    let ms = lh_catalog::parse_cn_datetime(cn_datetime).unwrap() * 1_000;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    host_clock: Some(std::sync::Arc::new(FixedClock(ms))),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });
    (address, shutdown, task)
}

#[tokio::test]
async fn cp4c_banner_list_and_draw_share_the_preservation_cutoff() {
    use lh_application::canonical::ImportRepository;
    use lh_application::handlers::gacha::{GachaReader, GachaRepository};
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    tx.insert_retained(
        player,
        &[(
            "m1_boot_v1_1.gacha",
            json!({"state":"known",
        "gachas":[{"gachaId":9901,"gachaTimes":0,"hasFullPick":false,"isFree":false,
                    "optionalUpItem":0,"optionalValue":0,"guarantee":0,"choose_pool_id":0}]}),
        )]
        .into_iter()
        .collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let before = store
        .read_test_stackable_balance(player, 104)
        .await
        .unwrap();
    let (addr, shutdown, task) =
        spawn_b6_at(&store, batch6_catalog(dir.path()), "2026-11-01 00:00:00").await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let list: pb::GachaListRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::GACHA_LIST_REQ,
        cmd::GACHA_LIST_RSP,
        pb::GachaListReq {},
    )
    .await;
    let request = |gacha_id| pb::GachaReq {
        gacha_id,
        is_single: true,
    };
    let denied: pb::GachaRsp = client
        .rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, request(9901))
        .await;
    assert_eq!(
        (
            list.gachas.iter().any(|banner| banner.gacha_id == 9901),
            denied.status,
            store
                .read_test_stackable_balance(player, 104)
                .await
                .unwrap()
        ),
        (false, pb::StatusCode::CfgNotFound as i32, before)
    );
    assert!(denied.items.is_empty());
    assert!(
        store
            .list_gacha_records_page(player, 9901, 0, 10)
            .await
            .unwrap()
            .1
            .is_empty()
    );

    assert!(
        !list.gachas.iter().any(|banner| banner.gacha_id == 990_004),
        "expired >=900k banner 990_004 must be filtered by host clock cutoff"
    );
    let denied_expired_high: pb::GachaRsp = client
        .rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, request(990_004))
        .await;
    assert_eq!(
        denied_expired_high.status,
        pb::StatusCode::CfgNotFound as i32
    );

    // GachaData.CheckState uses end > now. 9902 ends at this exact tick.
    assert!(!list.gachas.iter().any(|g| g.gacha_id == 9902));
    let boundary: pb::GachaRsp = client
        .rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, request(9902))
        .await;
    assert_eq!(boundary.status, pb::StatusCode::CfgNotFound as i32);
    assert!(list.gachas.iter().any(|g| g.gacha_id == 9903));
    let draw: pb::GachaRsp = client
        .rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, request(9903))
        .await;
    assert_eq!(draw.status, OK);
    assert_pack_balance(&client.pack_notice().await, 104, before - 1);

    let mut tx = store.begin().await.unwrap();
    let mut state = tx.load_banner_state(player, 9903).await.unwrap();
    state.choose_pool_id = 9901;
    tx.save_banner_state(player, &state).await.unwrap();
    tx.commit().await.unwrap();
    let closed_choice: pb::GachaRsp = client
        .rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, request(9903))
        .await;
    assert_eq!(closed_choice.status, pb::StatusCode::CfgNotFound as i32);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 104)
            .await
            .unwrap(),
        before - 1
    );
    assert!(
        store
            .list_gacha_records_page(player, 9901, 0, 10)
            .await
            .unwrap()
            .1
            .is_empty()
    );
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn cp4_novice_gacha_closes_after_one_roll() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 104, 1, 25).await.unwrap();
        tx.commit().await.unwrap();
    }
    let (addr, shutdown, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let before: pb::GachaListRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::GACHA_LIST_REQ,
        cmd::GACHA_LIST_RSP,
        pb::GachaListReq {},
    )
    .await;
    assert!(before.gachas.iter().any(|g| g.gacha_id == 1000));
    let req = pb::GachaReq {
        gacha_id: 1000,
        is_single: false,
    };
    let mut closed = None;
    for step in 0..5 {
        let draw: pb::GachaRsp = client.rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, req).await;
        assert_eq!(draw.status, OK, "novice roll {}", step + 1);
        if step == 4 {
            let notice = client.next().await;
            assert_eq!(notice.msg_id(), cmd::MODULE_CLOSE_NOTICE);
            closed = Some(notice.decode_message::<pb::ModuleCloseNotice>().unwrap());
        }
        let _ = client.pack_notice().await;
    }
    let closed = closed.expect("50th pull emits ModuleCloseNotice");
    assert_eq!(
        (closed.data[0].module_id, closed.data[0].event_id.as_slice()),
        (1, [1000].as_slice())
    );
    let second: pb::GachaRsp = client.rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, req).await;
    assert_eq!(second.status, pb::StatusCode::GachaNumMax as i32);
    let after: pb::GachaListRsp = client
        .rpc(
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
    // W3.5: completed novice banner is hidden from 1444 after completion.
    assert!(
        !after.gachas.iter().any(|g| g.gacha_id == 1000),
        "completed novice banner 1000 must be hidden from 1444"
    );
    assert!(after.gachas.iter().any(|g| g.gacha_id == 2000));
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch6_3_gacha_sends_final_ticket_balances() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let catalog = batch6_catalog(dir.path());
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.adjust_stackable(player, 110, 1, -73).await.unwrap(),
        Some(2)
    );
    tx.commit().await.unwrap();
    let (addr, shutdown, task) = spawn_b6(&store, catalog).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let req = pb::GachaReq {
        gacha_id: 905_000,
        is_single: true,
    };
    for balance in [1, 0] {
        let rsp: pb::GachaRsp = if balance == 1 {
            rpc_after_boot_activity_notices(&mut client, cmd::GACHA_REQ, cmd::GACHA_RSP, req).await
        } else {
            client.rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, req).await
        };
        assert_eq!(rsp.status, OK);
        assert_eq!(rsp.items.len(), 1);
        assert!(
            rsp.items
                .iter()
                .all(|detail| detail.main_item.as_ref().unwrap().item_id != 110)
        );
        assert_pack_balance(&client.pack_notice().await, 110, balance);
    }
    let rsp: pb::GachaRsp = client.rpc(cmd::GACHA_REQ, cmd::GACHA_RSP, req).await;
    assert_eq!(rsp.status, pb::StatusCode::ItemNotEnough as i32);
    let list: pb::GachaListRsp = client
        .rpc(
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
    assert_eq!(
        list.gachas
            .iter()
            .find(|g| g.gacha_id == 905_000)
            .unwrap()
            .gacha_times,
        2
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 110)
            .await
            .unwrap(),
        0
    );
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch6_3_retained_appearance_replays_in_boot() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("batch6.sqlite3");
    let catalog = batch6_catalog(dir.path());
    let old = SqliteStore::open_at_schema_max_version(&db, 12)
        .await
        .unwrap();
    seed_batch6(&old, true).await;
    old.close().await;
    let store = SqliteStore::open(&db, 1).await.unwrap();
    let (addr, shutdown, task) = spawn_b6(&store, catalog).await;
    let (client, _, main, packs, scene) = boot_client(addr).await;
    assert_eq!(main.appearance.unwrap().pendant, 9001);
    let scheme = scene.players[0]
        .team
        .as_ref()
        .unwrap()
        .char1
        .as_ref()
        .unwrap()
        .outfit_preset
        .as_ref()
        .unwrap()
        .cloth_dye_scheme
        .as_ref()
        .unwrap();
    assert_eq!((scheme.scheme_index, scheme.colors[0].red), (2, 11));
    let items: Vec<_> = packs
        .into_iter()
        .flat_map(|pack| pack.items)
        .filter_map(|detail| detail.main_item)
        .collect();
    for outfit_id in [12, 8001] {
        let outfit = items
            .iter()
            .find_map(|info| match &info.item {
                Some(pb::item_info::Item::Outfit(outfit)) if outfit.outfit_id == outfit_id => {
                    Some(outfit)
                }
                _ => None,
            })
            .unwrap();
        assert!(
            outfit
                .dye_schemes
                .iter()
                .any(|s| s.scheme_index == 0 && s.is_un_lock)
        );
        if outfit_id == 8001 {
            let scheme = outfit
                .dye_schemes
                .iter()
                .find(|s| s.scheme_index == 2)
                .unwrap();
            assert_eq!(scheme.colors[0].red, 11);
        }
    }
    let inscriptions: Vec<_> = items
        .iter()
        .filter_map(|info| match &info.item {
            Some(pb::item_info::Item::Inscription(row)) => {
                Some((row.inscription_id, row.level, row.weapon_instance_id))
            }
            _ => None,
        })
        .collect();
    assert_eq!(inscriptions, [(7001, 3, 0), (7002, 1, 1001)]);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch6_3_owned_catalog_badges_equip_and_clear() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let catalog = batch6_catalog(dir.path());
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 5030, 1, 1).await.unwrap();
    tx.commit().await.unwrap();
    let (addr, shutdown, task) = spawn_b6(&store, catalog).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    for (badge, expected, echo) in [
        (5030, OK, Some(5030)),
        (5113, pb::StatusCode::BadReq as i32, None),
        (999_999, pb::StatusCode::BadReq as i32, None),
        (u32::MAX, OK, Some(0)),
    ] {
        let rsp: pb::UpdateCharacterAppearanceRsp = if badge == 5030 {
            rpc_after_boot_activity_notices(
                &mut client,
                cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
                cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
                pb::UpdateCharacterAppearanceReq {
                    char_id: 101,
                    appearance: Some(pb::CharacterAppearance {
                        badge,
                        ..Default::default()
                    }),
                },
            )
            .await
        } else {
            client
                .rpc(
                    cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
                    cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
                    pb::UpdateCharacterAppearanceReq {
                        char_id: 101,
                        appearance: Some(pb::CharacterAppearance {
                            badge,
                            ..Default::default()
                        }),
                    },
                )
                .await
        };
        assert_eq!(
            (
                rsp.status,
                rsp.char_id,
                rsp.appearance.map(|delta| delta.badge)
            ),
            (expected, 101, echo)
        );
    }
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch6_gacha_shared_pity_banner_903000_and_life_garden_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("batch6.sqlite3");

    {
        let catalog = batch6_catalog(dir.path());
        let store = setup_batch6(dir.path()).await;
        let (addr, shutdown, task) = spawn_b6(&store, catalog).await;
        let (mut client, _, _, _, _) = boot_client(addr).await;

        // 1. GachaListReq (1443) surfaces Nov25 banner 903000 + Gacha shared pity 3000000 / 4000000
        let list: pb::GachaListRsp = send_expect(
            &mut client,
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
        assert_eq!(list.status, OK);
        assert!(list.gachas.iter().any(|g| g.gacha_id == 903_000));

        let opt: pb::OptionalUpPoolItemRsp = send_expect(
            &mut client,
            cmd::OPTIONAL_UP_POOL_ITEM_REQ,
            cmd::OPTIONAL_UP_POOL_ITEM_RSP,
            pb::OptionalUpPoolItemReq {
                gacha_id: 2000,
                poo_id: 500,
                item_id: 401_004,
            },
        )
        .await;
        assert_eq!(opt.status, OK);
        assert_eq!(opt.info.unwrap().optional_up_item, 401_004);

        let choose: pb::ChooseGachaRsp = send_expect(
            &mut client,
            cmd::CHOOSE_GACHA_REQ,
            cmd::CHOOSE_GACHA_RSP,
            pb::ChooseGachaReq {
                choose_gacha_pool: 903_000,
                gacha_id: 903_000,
            },
        )
        .await;
        assert_eq!(choose.status, OK);

        // Draw 10-pull on standard banner (2000) -> unlocks FullPick (optional_num=10)
        let d_std: pb::GachaRsp = send_expect(
            &mut client,
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 2000,
                is_single: false,
            },
        )
        .await;
        assert_eq!(d_std.status, OK);
        assert_eq!(d_std.items.len(), 10);

        let fp1: pb::GachaFullPickRsp = send_expect(
            &mut client,
            cmd::GACHA_FULL_PICK_REQ,
            cmd::GACHA_FULL_PICK_RSP,
            pb::GachaFullPickReq {
                gacha_id: 2000,
                item_id: 401_004,
            },
        )
        .await;
        assert_eq!(fp1.status, OK);
        let fp2: pb::GachaFullPickRsp = send_expect(
            &mut client,
            cmd::GACHA_FULL_PICK_REQ,
            cmd::GACHA_FULL_PICK_RSP,
            pb::GachaFullPickReq {
                gacha_id: 2000,
                item_id: 401_004,
            },
        )
        .await;
        assert_ne!(fp2.status, OK);

        // Shared pity between 903000 & 903001 (both ui_gacha_type == 3 -> key 3000000)
        // Draw 69 single pulls on 903000 then 1 pull on 903001 and verify continuous shared count & SSR reset
        let mut saw_ssr_reset = false;
        for step in 1..=69_u32 {
            let r: pb::GachaRsp = send_expect(
                &mut client,
                cmd::GACHA_REQ,
                cmd::GACHA_RSP,
                pb::GachaReq {
                    gacha_id: 903_000,
                    is_single: true,
                },
            )
            .await;
            assert_eq!(r.status, OK);
            let info = r.info.unwrap();
            assert_eq!(info.gacha_times, step);
            if info.guarantee == 70 {
                saw_ssr_reset = true;
            }
        }
        let ssr_cross: pb::GachaRsp = send_expect(
            &mut client,
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 903_001,
                is_single: true,
            },
        )
        .await;
        assert_eq!(ssr_cross.status, OK);
        let cross_info = ssr_cross.info.unwrap();
        assert_eq!(cross_info.gacha_times, 1);
        assert!(cross_info.guarantee == 70 || saw_ssr_reset);

        // Insufficient ticket rollback (remaining ticket 110 = 5 < 10)
        let bad_gacha: pb::GachaRsp = send_expect(
            &mut client,
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 905_000,
                is_single: false,
            },
        )
        .await;
        assert_eq!(bad_gacha.status, pb::StatusCode::ItemNotEnough as i32);

        let rec: pb::GachaRecordRsp = send_expect(
            &mut client,
            cmd::GACHA_RECORD_REQ,
            cmd::GACHA_RECORD_RSP,
            pb::GachaRecordReq {
                gacha_id: 903_000,
                page: 1,
            },
        )
        .await;
        assert_eq!(rec.status, OK);
        assert_eq!(rec.records.len(), 5);

        // 2. Life & Crafting (1379, 1381, 1383, 1385, 1389, 1393, 1395, 1365, 1391, 1387, 1397)
        let cook: pb::CookingFoodRsp = send_expect(
            &mut client,
            cmd::COOKING_FOOD_REQ,
            cmd::COOKING_FOOD_RSP,
            pb::CookingFoodReq {
                food_id: 7001,
                has_camp_fire: true,
            },
        )
        .await;
        assert_eq!(cook.status, OK);
        assert_pack_balance(&client.pack_notice().await, 11, 98);
        let before_reward = store
            .read_test_stackable_balance(PlayerId(42), 102)
            .await
            .unwrap();
        let progress: pb::GetLifeAchieveRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_ACHIEVE_REQ,
            cmd::GET_LIFE_ACHIEVE_RSP,
            pb::GetLifeAchieveReq { life_type: 1 },
        )
        .await;
        let early: pb::GetLifeAchievementRewardRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
            pb::GetLifeAchievementRewardReq {
                achieve_id: 91_002,
                life_type: 1,
            },
        )
        .await;
        let counts = progress
            .life_achieve
            .unwrap()
            .life_achieve
            .into_iter()
            .map(|row| (row.achieve_id, row.count))
            .collect::<Vec<_>>();
        assert_eq!(
            (
                counts,
                early.status,
                store
                    .read_test_stackable_balance(PlayerId(42), 102)
                    .await
                    .unwrap()
            ),
            (
                vec![(91_001, 1), (91_002, 1)],
                pb::StatusCode::Fail as i32,
                before_reward
            )
        );
        let mk: pb::MakePropRsp = send_expect(
            &mut client,
            cmd::MAKE_PROP_REQ,
            cmd::MAKE_PROP_RSP,
            pb::MakePropReq { make_id: 7002 },
        )
        .await;
        assert_eq!(mk.status, OK);
        let hc: pb::HandicraftRsp = send_expect(
            &mut client,
            cmd::HANDICRAFT_REQ,
            cmd::HANDICRAFT_RSP,
            pb::HandicraftReq {
                handicraft_id: 7003,
            },
        )
        .await;
        assert_eq!(hc.status, OK);
        let sew: pb::SewingRsp = send_expect(
            &mut client,
            cmd::SEWING_REQ,
            cmd::SEWING_RSP,
            pb::SewingReq { sewing_id: 7004 },
        )
        .await;
        assert_eq!(sew.status, OK);

        let lv_up: pb::LifeLeveUpRsp = send_expect(
            &mut client,
            cmd::LIFE_LEVE_UP_REQ,
            cmd::LIFE_LEVE_UP_RSP,
            pb::LifeLeveUpReq { life_type: 1 },
        )
        .await;
        assert_eq!(lv_up.status, OK);
        let base = lv_up.life_base_info.unwrap();
        assert_eq!(
            (base.life_type, base.level, base.proficiency_value),
            (1, 2, 0)
        );

        let sk_up: pb::LifeSkillLevelUpRsp = send_expect(
            &mut client,
            cmd::LIFE_SKILL_LEVEL_UP_REQ,
            cmd::LIFE_SKILL_LEVEL_UP_RSP,
            pb::LifeSkillLevelUpReq {
                life_type: 1,
                skill_id: 11_001,
                is_force_study: false,
            },
        )
        .await;
        assert_eq!(sk_up.status, OK);

        let fish: pb::FishingRsp = send_expect(
            &mut client,
            cmd::FISHING_REQ,
            cmd::FISHING_RSP,
            pb::FishingReq {
                is_cancel: false,
                fishing_box_id: 0,
                fishing_rod_id: 0,
                fishing_pond_id: 1001,
            },
        )
        .await;
        assert_eq!(fish.status, OK);
        while client.next().await.msg_id() != cmd::FISHING_RESULT_NOTICE {}

        let l_ach_rew: pb::GetLifeAchievementRewardRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
            pb::GetLifeAchievementRewardReq {
                achieve_id: 91_001,
                life_type: 1,
            },
        )
        .await;
        assert_eq!(l_ach_rew.status, OK);

        // 3. Garden & Housing (place -> save scheme -> rename -> remove all -> apply -> handing -> room decor)
        let pf: pb::PlaceFurnitureRsp = send_expect(
            &mut client,
            cmd::PLACE_FURNITURE_REQ,
            cmd::PLACE_FURNITURE_RSP,
            pb::PlaceFurnitureReq {
                furniture_id: 4,
                furniture_item_id: 31_000,
                pos: Some(pb::Vector3 {
                    x: 10,
                    y: 0,
                    z: 20,
                    decimal_places: 2,
                }),
                rot: Some(pb::Vector3::default()),
                layer_num: 1,
            },
        )
        .await;
        assert_eq!(pf.status, OK);

        let gs: pb::GardenFurnitureSaveRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_SAVE_REQ,
            cmd::GARDEN_FURNITURE_SAVE_RSP,
            pb::GardenFurnitureSaveReq { scheme_id: 1 },
        )
        .await;
        assert_eq!(gs.status, OK);

        let grn: pb::GardenFurnitureSchemeSetNameRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_REQ,
            cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_RSP,
            pb::GardenFurnitureSchemeSetNameReq {
                scheme_id: 1,
                name: "Cozy".into(),
            },
        )
        .await;
        assert_eq!((grn.status, grn.name.as_str()), (OK, "Cozy"));

        let grm: pb::GardenFurnitureRemoveAllRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
            pb::GardenFurnitureRemoveAllReq {},
        )
        .await;
        assert_eq!(grm.status, OK);
        let frame = client.next().await;
        assert_eq!(frame.msg_id(), cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE);
        let batch: pb::GardenFurnitureBatchUpdateNotice = frame.decode_message().unwrap();
        assert_eq!(batch.new_furniture_list.len(), 0);

        let gap: pb::GardenFurnitureApplySchemeRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ,
            cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
            pb::GardenFurnitureApplySchemeReq { scheme_id: 1 },
        )
        .await;
        assert_eq!(gap.status, OK);
        let frame = client.next().await;
        assert_eq!(frame.msg_id(), cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE);
        let batch: pb::GardenFurnitureBatchUpdateNotice = frame.decode_message().unwrap();
        assert_eq!(batch.new_furniture_list.len(), 2);

        let hand: pb::HandingFurnitureRsp = send_expect(
            &mut client,
            cmd::HANDING_FURNITURE_REQ,
            cmd::HANDING_FURNITURE_RSP,
            pb::HandingFurnitureReq { item_id: 30_001 },
        )
        .await;
        assert_eq!(hand.status, OK);
        let take: pb::TakeOutHandingFurnitureRsp = send_expect(
            &mut client,
            cmd::TAKE_OUT_HANDING_FURNITURE_REQ,
            cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
            pb::TakeOutHandingFurnitureReq {
                furniture_id: hand.furniture_id,
            },
        )
        .await;
        assert_eq!(take.status, OK);

        let decor: pb::SetRoomDecorRsp = send_expect(
            &mut client,
            cmd::SET_ROOM_DECOR_REQ,
            cmd::SET_ROOM_DECOR_RSP,
            pb::SetRoomDecorReq {
                decor_list: vec![pb::RoomDecorData {
                    decor_id: 40_001,
                    pos_id: 1,
                    item_id: 30_001,
                }],
            },
        )
        .await;
        assert_eq!(decor.status, OK);

        let likes: pb::DoLikesRsp = send_expect(
            &mut client,
            cmd::DO_LIKES_REQ,
            cmd::DO_LIKES_RSP,
            pb::DoLikesReq {},
        )
        .await;
        assert_eq!((likes.status, likes.like_nums), (OK, 4));

        let gsw: pb::SwitchGardenStatusRsp = send_expect(
            &mut client,
            cmd::SWITCH_GARDEN_STATUS_REQ,
            cmd::SWITCH_GARDEN_STATUS_RSP,
            pb::SwitchGardenStatusReq {
                is_open: true,
                password: "1234".into(),
            },
        )
        .await;
        assert_eq!(gsw.status, OK);
        let gsw_bad: pb::SwitchGardenStatusRsp = send_expect(
            &mut client,
            cmd::SWITCH_GARDEN_STATUS_REQ,
            cmd::SWITCH_GARDEN_STATUS_RSP,
            pb::SwitchGardenStatusReq {
                is_open: true,
                password: "abcd".into(),
            },
        )
        .await;
        assert_ne!(gsw_bad.status, OK);

        shutdown.cancel();
        task.await.unwrap();
    }

    // Reopen SQLite and verify persisted Gacha, Life, Garden schemes across restart
    {
        let catalog = batch6_catalog(dir.path());
        let reopened = SqliteStore::open(&db_path, 4).await.unwrap();
        let (addr, shutdown, task) = spawn_b6(&reopened, catalog).await;
        let (mut client, _, _, _, _) = boot_client(addr).await;

        let list: pb::GachaListRsp = send_expect(
            &mut client,
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
        assert_eq!(
            list.gachas
                .iter()
                .find(|g| g.gacha_id == 2000)
                .unwrap()
                .gacha_times,
            10
        );

        let sk: pb::GetLifeSkillRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_SKILL_REQ,
            cmd::GET_LIFE_SKILL_RSP,
            pb::GetLifeSkillReq { life_type: 1 },
        )
        .await;
        assert_eq!((sk.status, sk.skill_info[0].lv), (OK, 1));
        let persisted: pb::GetLifeInfoRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_INFO_REQ,
            cmd::GET_LIFE_INFO_RSP,
            pb::GetLifeInfoReq { life_type: 1 },
        )
        .await;
        let achieve = persisted.life_achieve.unwrap();
        assert_eq!(
            achieve
                .life_achieve
                .iter()
                .map(|a| (a.achieve_id, a.count))
                .collect::<Vec<_>>(),
            [(91_001, 1), (91_002, 1)]
        );
        assert_eq!(achieve.rewarded_life_achieve_id_lst, [91_001]);

        let gs_list: pb::GardenFurnitureSchemeRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_SCHEME_REQ,
            cmd::GARDEN_FURNITURE_SCHEME_RSP,
            pb::GardenFurnitureSchemeReq {},
        )
        .await;
        assert_eq!(gs_list.schemes.get(&1).map(String::as_str), Some("Cozy"));

        let sf: pb::GardenSchemeFurnitureListRsp = send_expect(
            &mut client,
            cmd::GARDEN_SCHEME_FURNITURE_LIST_REQ,
            cmd::GARDEN_SCHEME_FURNITURE_LIST_RSP,
            pb::GardenSchemeFurnitureListReq { scheme_id: 1 },
        )
        .await;
        assert_eq!(sf.furniture_item_id, vec![31_000, 31_000]);

        let like_rec: pb::GardenLikeRecordRsp = send_expect(
            &mut client,
            cmd::GARDEN_LIKE_RECORD_REQ,
            cmd::GARDEN_LIKE_RECORD_RSP,
            pb::GardenLikeRecordReq {},
        )
        .await;
        assert_eq!((like_rec.status, like_rec.record.len()), (OK, 1));

        let books: pb::GetOneTypeLifePictorialBookCountRsp = send_expect(
            &mut client,
            cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_REQ,
            cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_RSP,
            pb::GetOneTypeLifePictorialBookCountReq { life_type: 1 },
        )
        .await;
        assert_eq!(books.status, OK);
        assert_eq!(
            books.life_achieve_count_lst,
            [pb::LifeAchieveCount { id: 602, count: 1 }]
        );

        let l_ach: pb::GetLifeAchieveRsp = send_expect(
            &mut client,
            cmd::GET_LIFE_ACHIEVE_REQ,
            cmd::GET_LIFE_ACHIEVE_RSP,
            pb::GetLifeAchieveReq { life_type: 1 },
        )
        .await;
        assert_eq!(l_ach.status, OK);

        shutdown.cancel();
        task.await.unwrap();
    }
}

#[tokio::test]
async fn batch6_events_companions_mail_world_extras_and_28_online_rejections() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = batch6_catalog(dir.path());
    let store = setup_batch6(dir.path()).await;
    let (addr, shutdown, task) = spawn_b6(&store, catalog).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // 1. Events & Activities (strict isolation: ActivityQuest1001 != Explore)
    {
        use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
        use lh_application::ports::{Repository, UnitOfWork};
        use lh_application::progress_engine::daily_regular_scope;
        use lh_domain::economy::cn_day_number;
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let today = cn_day_number(now_secs);
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 1,
                count: 1,
                finished: true,
                finish_time: 1_700_000_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.add_bp_progress(PlayerId(42), daily_regular_scope(today), 1, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let sign: pb::ActivitySignInRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SIGN_IN_REQ,
        cmd::ACTIVITY_SIGN_IN_RSP,
        pb::ActivitySignInReq {
            activity_id: 101,
            day: 1,
        },
    )
    .await;
    assert_eq!(sign.status, OK);

    let aq1001: pb::ActivityQuestRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 1,
            is_progress: false,
        },
    )
    .await;
    assert_eq!(aq1001.status, OK);

    let aq_prog: pb::ActivityQuestRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 1,
            is_progress: true,
        },
    )
    .await;
    assert_eq!(aq_prog.status, OK);

    let reg: pb::ActivityRegularRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_REGULAR_REWARD_REQ,
        cmd::ACTIVITY_REGULAR_REWARD_RSP,
        pb::ActivityRegularRewardReq {
            activity_id: 201,
            param: 1,
            pool_type: 1,
        },
    )
    .await;
    assert_eq!(reg.status, OK);

    let gift: pb::ActivityGiftRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_GIFT_REWARD_REQ,
        cmd::ACTIVITY_GIFT_REWARD_RSP,
        pb::ActivityGiftRewardReq {
            activity_id: 301,
            achieve_id: 1,
        },
    )
    .await;
    assert_eq!(gift.status, OK);

    let bp_q: pb::GetActivityBattlePassQuestRewardRsp = send_expect(
        &mut client,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
        pb::GetActivityBattlePassQuestRewardReq {
            activity_battle_pass_id: 1,
            achieve_id: 101,
        },
    )
    .await;
    assert_eq!((bp_q.status, bp_q.current_lv), (OK, 2));

    let bp_lv: pb::GetActivityBattlePassLevelRewardRsp = send_expect(
        &mut client,
        cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
        pb::GetActivityBattlePassLevelRewardReq {
            activity_battle_pass_id: 1,
            level: 2,
            is_get_free_reward: true,
        },
    )
    .await;
    assert_eq!(bp_lv.status, OK);

    let bp_buy: pb::ActivityBattlePassBuyExpRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_REQ,
        cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_RSP,
        pb::ActivityBattlePassBuyExpReq {
            activity_battle_pass_id: 1,
        },
    )
    .await;
    assert_eq!(bp_buy.status, OK);

    let tt: pb::ActivityTurntableDrawRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_TURNTABLE_DRAW_REQ,
        cmd::ACTIVITY_TURNTABLE_DRAW_RSP,
        pb::ActivityTurntableDrawReq {
            activity_id: 501,
            draw_times: 7,
        },
    )
    .await;
    assert_eq!((tt.status, tt.reward_indexes.len()), (OK, 7));

    // The panel has room for five rows a page.
    for (page, rows) in [(1, 5), (2, 2)] {
        let tt_rec: pb::ActivityTurntableRecordRsp = send_expect(
            &mut client,
            cmd::ACTIVITY_TURNTABLE_RECORD_REQ,
            cmd::ACTIVITY_TURNTABLE_RECORD_RSP,
            pb::ActivityTurntableRecordReq {
                activity_id: 501,
                page,
            },
        )
        .await;
        assert_eq!(
            (tt_rec.status, tt_rec.total_page, tt_rec.records.len()),
            (OK, 2, rows)
        );
    }

    let r_info: pb::RestaurantGameInfoRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_INFO_REQ,
        cmd::RESTAURANT_GAME_INFO_RSP,
        pb::RestaurantGameInfoReq { activity_id: 801 },
    )
    .await;
    assert_eq!(r_info.status, OK);

    let r_op: pb::RestaurantGameOperateRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_OPERATE_RSP,
        pb::RestaurantGameOperateReq {
            activity_id: 801,
            r#type: 1,
            buy_pool_id: 101,
            grid: vec![],
        },
    )
    .await;
    assert_eq!(r_op.status, OK);

    let r_eat: pb::RestaurantGameEatRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_EAT_REQ,
        cmd::RESTAURANT_GAME_EAT_RSP,
        pb::RestaurantGameEatReq {
            customer_index: 0,
            grid: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_eq!(r_eat.status, OK);

    let r_q: pb::RestaurantGameQuestRewardRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_QUEST_REWARD_REQ,
        cmd::RESTAURANT_GAME_QUEST_REWARD_RSP,
        pb::RestaurantGameQuestRewardReq {
            quest_id: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_eq!(r_q.status, OK);

    let sb_hit: pb::ActivitySandbagHitRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_HIT_REQ,
        cmd::ACTIVITY_SANDBAG_HIT_RSP,
        pb::ActivitySandbagHitReq {
            activity_id: 701,
            npc_id: 1,
            hit_count: 5,
        },
    )
    .await;
    assert_eq!((sb_hit.status, sb_hit.hit_count), (OK, 5));

    let sb_rew: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 0,
            seq_list: vec![1],
        },
    )
    .await;
    assert_eq!(sb_rew.status, OK);

    // Invalid F30 operations must be rejected rather than returning fake OK
    let sb_bad: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 0,
            seq_list: vec![99],
        },
    )
    .await;
    assert_ne!(sb_bad.status, OK);

    let koi: pb::ActivityKoiUseItemRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_KOI_USE_ITEM_REQ,
        cmd::ACTIVITY_KOI_USE_ITEM_RSP,
        pb::ActivityKoiUseItemReq {
            num: 2,
            activity_id: 260_326_180,
        },
    )
    .await;
    assert_eq!((koi.status, koi.codes.len()), (OK, 2));

    // Verify ExploreInitRsp stays completely untouched by ActivityQuest1001
    let exp_init: pb::ExploreInitRsp = send_expect(
        &mut client,
        cmd::EXPLORE_INIT_REQ,
        cmd::EXPLORE_INIT_RSP,
        pb::ExploreInitReq {},
    )
    .await;
    assert_eq!(exp_init.status, OK);
    assert!(exp_init.explore.is_empty());
    assert!(exp_init.activity_explore.is_empty());

    // 2. Companions & Dispatch (1821..1829, 1833..1839, Pets)
    let exp_start: pb::ExploreRsp = send_expect(
        &mut client,
        cmd::EXPLORE_REQ,
        cmd::EXPLORE_RSP,
        pb::ExploreReq {
            explore_id: 10_101,
            is_activity: false,
        },
    )
    .await;
    assert_eq!(exp_start.status, OK);
    let exp_qf: pb::ExploreQuickFinishRsp = send_expect(
        &mut client,
        cmd::EXPLORE_QUICK_FINISH_REQ,
        cmd::EXPLORE_QUICK_FINISH_RSP,
        pb::ExploreQuickFinishReq {
            explore_id: 10_101,
            is_activity: false,
        },
    )
    .await;
    assert_eq!(exp_qf.status, OK);
    let exp_rew: pb::ExploreRewardRsp = send_expect(
        &mut client,
        cmd::EXPLORE_REWARD_REQ,
        cmd::EXPLORE_REWARD_RSP,
        pb::ExploreRewardReq {
            explore_id: 10_101,
            is_activity: false,
        },
    )
    .await;
    assert_eq!((exp_rew.status, exp_rew.explore.unwrap().times), (OK, 1));

    let exp_act: pb::ExploreRsp = send_expect(
        &mut client,
        cmd::EXPLORE_REQ,
        cmd::EXPLORE_RSP,
        pb::ExploreReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_act.status, OK);
    let exp_cancel: pb::ExploreCancelRsp = send_expect(
        &mut client,
        cmd::EXPLORE_CANCEL_REQ,
        cmd::EXPLORE_CANCEL_RSP,
        pb::ExploreCancelReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_cancel.status, OK);
    // Incomplete collection cannot claim perfect collection reward
    let exp_col_early: pb::ExploreCollectRewardRsp = send_expect(
        &mut client,
        cmd::EXPLORE_COLLECT_REWARD_REQ,
        cmd::EXPLORE_COLLECT_REWARD_RSP,
        pb::ExploreCollectRewardReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_ne!(exp_col_early.status, OK);
    let exp_act2: pb::ExploreRsp = send_expect(
        &mut client,
        cmd::EXPLORE_REQ,
        cmd::EXPLORE_RSP,
        pb::ExploreReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_act2.status, OK);
    let exp_act_qf: pb::ExploreQuickFinishRsp = send_expect(
        &mut client,
        cmd::EXPLORE_QUICK_FINISH_REQ,
        cmd::EXPLORE_QUICK_FINISH_RSP,
        pb::ExploreQuickFinishReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_act_qf.status, OK);
    let exp_act_rew: pb::ExploreRewardRsp = send_expect(
        &mut client,
        cmd::EXPLORE_REWARD_REQ,
        cmd::EXPLORE_REWARD_RSP,
        pb::ExploreRewardReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_act_rew.status, OK);
    let exp_col: pb::ExploreCollectRewardRsp = send_expect(
        &mut client,
        cmd::EXPLORE_COLLECT_REWARD_REQ,
        cmd::EXPLORE_COLLECT_REWARD_RSP,
        pb::ExploreCollectRewardReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_eq!(exp_col.status, OK);
    let exp_col_dup: pb::ExploreCollectRewardRsp = send_expect(
        &mut client,
        cmd::EXPLORE_COLLECT_REWARD_REQ,
        cmd::EXPLORE_COLLECT_REWARD_RSP,
        pb::ExploreCollectRewardReq {
            explore_id: 901,
            is_activity: true,
        },
    )
    .await;
    assert_ne!(exp_col_dup.status, OK);

    // 1835 IntervalJoinReq must explicitly return Fail (zero fake stub)
    let int_join: pb::IntervalJoinRsp = send_expect(
        &mut client,
        cmd::INTERVAL_JOIN_REQ,
        cmd::INTERVAL_JOIN_RSP,
        pb::IntervalJoinReq {
            friend_id: 99,
            interval_param: String::new(),
        },
    )
    .await;
    assert_eq!(int_join.status, FAIL);

    let now_ms = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    save_found_rift(&store, PlayerId(42), now_ms).await;
    let int_start: pb::IntervalStartRsp = send_expect(
        &mut client,
        cmd::INTERVAL_START_REQ,
        cmd::INTERVAL_START_RSP,
        pb::IntervalStartReq {},
    )
    .await;
    assert_eq!(int_start.status, OK);
    let int_quick: pb::IntervalQuickRsp = send_expect(
        &mut client,
        cmd::INTERVAL_QUICK_REQ,
        cmd::INTERVAL_QUICK_RSP,
        pb::IntervalQuickReq {},
    )
    .await;
    assert_eq!(int_quick.status, OK);
    let int_rew: pb::IntervalRewardRsp = send_expect(
        &mut client,
        cmd::INTERVAL_REWARD_REQ,
        cmd::INTERVAL_REWARD_RSP,
        pb::IntervalRewardReq {
            friend_id: 0,
            interval_param: String::new(),
        },
    )
    .await;
    assert_eq!(int_rew.status, OK);

    let pet_cap: pb::PetCaptureRsp = send_expect(
        &mut client,
        cmd::PET_CAPTURE_REQ,
        cmd::PET_CAPTURE_RSP,
        pb::PetCaptureReq {
            monster_id: 1001,
            hp: 10,
            max_hp: 50,
            catcher_id: 200_100_007,
            catch_area_id: 1,
        },
    )
    .await;
    assert_eq!((pet_cap.status, pet_cap.success), (OK, true));
    // The notice also carries the catcher that was used.
    let notice = client.pack_notice().await.items;
    assert_eq!((notice.len(), &notice[1..]), (2, &pet_cap.items[..]));
    assert!(matches!(pet_cap.items[0].main_item.as_ref().unwrap().item,
        Some(pb::item_info::Item::Pet(ref pet)) if pet.instance_id > 0));
    let pet_list: pb::GetPetRsp = send_expect(
        &mut client,
        cmd::GET_PET_REQ,
        cmd::GET_PET_RSP,
        pb::GetPetReq {
            start_index: 0,
            end_index: 10,
        },
    )
    .await;
    assert_eq!((pet_list.status, pet_list.total_num), (OK, 1));
    let pid = pet_list.pets[0].instance_id;
    let pet_ren: pb::PetRenameRsp = send_expect(
        &mut client,
        cmd::PET_RENAME_REQ,
        cmd::PET_RENAME_RSP,
        pb::PetRenameReq {
            pet_instance_id: pid,
            name: "Pochi".into(),
        },
    )
    .await;
    assert_eq!((pet_ren.status, pet_ren.name.as_str()), (OK, "Pochi"));
    let pet_sw: pb::ChangePetRsp = send_expect(
        &mut client,
        cmd::CHANGE_PET_REQ,
        cmd::CHANGE_PET_RSP,
        pb::ChangePetReq {
            pet_instance_id: pid,
        },
    )
    .await;
    assert_eq!(pet_sw.status, OK);
    let pet_dec: pb::PetDecomposeRsp = send_expect(
        &mut client,
        cmd::PET_DECOMPOSE_REQ,
        cmd::PET_DECOMPOSE_RSP,
        pb::PetDecomposeReq {
            pet_instance_ids: vec![pid],
        },
    )
    .await;
    assert_eq!(pet_dec.status, OK);

    // 3. Account & Social (1125, 2151)
    let mail_claim: pb::OperateMailsRsp = send_expect(
        &mut client,
        cmd::OPERATE_MAILS_REQ,
        cmd::OPERATE_MAILS_RSP,
        pb::OperateMailsReq {
            operate_type: 5,
            mail_id: 9001,
        },
    )
    .await;
    assert_eq!((mail_claim.status, mail_claim.mails[0].mail_state), (OK, 3));

    // Real codes are only in the owner's private list, see `gift_bags_and_codes.rs`.
    let code_unknown: pb::UseRedemptionCodeRsp = send_expect(
        &mut client,
        cmd::USE_REDEMPTION_CODE_REQ,
        cmd::USE_REDEMPTION_CODE_RSP,
        pb::UseRedemptionCodeReq {
            code: "NOTACODE".into(),
        },
    )
    .await;
    assert_eq!(
        code_unknown.status,
        pb::StatusCode::RedemptionCodeNotExist as i32
    );

    // 4. World & Scene 15 extras
    let npc: pb::NpcTalkRsp = send_expect(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(npc.status, OK);
    let cf: pb::PlaceCampFireRsp = send_expect(
        &mut client,
        cmd::PLACE_CAMP_FIRE_REQ,
        cmd::PLACE_CAMP_FIRE_RSP,
        pb::PlaceCampFireReq {
            pos: Some(pb::Vector3::default()),
            rot: Some(pb::Vector3::default()),
            action_id: 10_001,
        },
    )
    .await;
    assert_eq!(cf.status, OK);
    let cf_rm: pb::RemoveCampFireRsp = send_expect(
        &mut client,
        cmd::REMOVE_CAMP_FIRE_REQ,
        cmd::REMOVE_CAMP_FIRE_RSP,
        pb::RemoveCampFireReq {
            camp_fire_id: cf.camp_fire.unwrap().id,
        },
    )
    .await;
    assert_eq!(cf_rm.status, OK);

    for (req_id, rsp_id, bytes) in [
        (
            cmd::POP_EMOJI_REQ,
            cmd::POP_EMOJI_RSP,
            pb::PopEmojiReq { emoji_id: 20_001 }.encode_to_vec(),
        ),
        (
            cmd::SCENE_INTER_ACTION_PLAY_STATUS_REQ,
            cmd::SCENE_INTER_ACTION_PLAY_STATUS_RSP,
            pb::SceneInterActionPlayStatusReq::default().encode_to_vec(),
        ),
        (
            cmd::SEND_ACTION_REQ,
            cmd::SEND_ACTION_RSP,
            pb::SendActionReq { action_id: 10_001 }.encode_to_vec(),
        ),
        (
            cmd::CLAP_REQ,
            cmd::CLAP_RSP,
            pb::ClapReq::default().encode_to_vec(),
        ),
        (
            cmd::THROW_DICE_REQ,
            cmd::THROW_DICE_RSP,
            pb::ThrowDiceReq {
                dice_id: 1,
                position: None,
                pips: 6,
            }
            .encode_to_vec(),
        ),
        (
            cmd::ACTION_STUDY_REQ,
            cmd::ACTION_STUDY_RSP,
            pb::ActionStudyReq {
                player_id: 42,
                action_id: 10_001,
            }
            .encode_to_vec(),
        ),
        (
            cmd::GENERIC_GAME_A_REQ,
            cmd::GENERIC_GAME_A_RSP,
            pb::GenericGameAReq {
                generic_msg_id: pb::GenericMsgId::SetPlayerPreferChannelType as u32,
                params: vec![pb::CommonParam::default()],
                ..Default::default()
            }
            .encode_to_vec(),
        ),
        (
            cmd::GENERIC_SCENE_A_REQ,
            cmd::GENERIC_SCENE_A_RSP,
            pb::GenericSceneAReq::default().encode_to_vec(),
        ),
        (
            cmd::GENERIC_SCENE_B_REQ,
            cmd::GENERIC_SCENE_B_RSP,
            pb::GenericSceneBReq::default().encode_to_vec(),
        ),
        (
            cmd::UNFREEZE_PLAYER_ACTION_REQ,
            cmd::UNFREEZE_PLAYER_ACTION_RSP,
            pb::UnfreezePlayerActionReq::default().encode_to_vec(),
        ),
        (
            cmd::CHANGE_MUSICAL_ITEM_REQ,
            cmd::CHANGE_MUSICAL_ITEM_RSP,
            pb::ChangeMusicalItemReq::default().encode_to_vec(),
        ),
        (
            cmd::PLAY_MUSIC_NOTE_REQ,
            cmd::PLAY_MUSIC_NOTE_RSP,
            pb::PlayMusicNoteReq {
                music_note_id: 30_001,
                join_player_id: 0,
            }
            .encode_to_vec(),
        ),
    ] {
        let status = send_bytes_status(&mut client, req_id, rsp_id, &bytes).await;
        assert_eq!(
            lh_proto::classify_outcome(rsp_id, status),
            lh_proto::RpcOutcomeClass::Success
        );
    }

    // 5. All 28 Batch 6 online-only requests explicitly reject with Fail (2)
    for (req_id, rsp_id) in [
        (
            cmd::ACTIVITY_INVITE_REWARD_CLAIM_REQ,
            cmd::ACTIVITY_INVITE_REWARD_CLAIM_RSP,
        ),
        (cmd::INVITE_CODE_USE_REQ, cmd::INVITE_CODE_USE_RSP),
        (
            cmd::ACTIVITY_RECALL_REWARD_CLAIM_REQ,
            cmd::ACTIVITY_RECALL_REWARD_CLAIM_RSP,
        ),
        (cmd::RECALL_CODE_USE_REQ, cmd::RECALL_CODE_USE_RSP),
        (
            cmd::ACTIVITY_UPLOAD_WISH_TXT_REQ,
            cmd::ACTIVITY_UPLOAD_WISH_TXT_RSP,
        ),
        (cmd::FRIEND_SEARCH_REQ, cmd::FRIEND_SEARCH_RSP),
        (cmd::FRIEND_ADD_REQ, cmd::FRIEND_ADD_RSP),
        (cmd::FRIEND_DEL_REQ, cmd::FRIEND_DEL_RSP),
        (cmd::FRIEND_BLACK_REQ, cmd::FRIEND_BLACK_RSP),
        (cmd::FRIEND_HANDLE_REQ, cmd::FRIEND_HANDLE_RSP),
        (cmd::SET_FRIEND_EXT_INFO_REQ, cmd::SET_FRIEND_EXT_INFO_RSP),
        (cmd::CHANGE_CHAT_CHANNEL_REQ, cmd::CHANGE_CHAT_CHANNEL_RSP),
        (cmd::SEND_CHAT_MSG_REQ, cmd::SEND_CHAT_MSG_RSP),
        (cmd::OTHER_PLAYER_INFO_REQ, cmd::OTHER_PLAYER_INFO_RSP),
        (
            cmd::PRIVATE_CHAT_MSG_RECORD_REQ,
            cmd::PRIVATE_CHAT_MSG_RECORD_RSP,
        ),
        (cmd::REPORT_REQ, cmd::REPORT_RSP),
        (
            cmd::ACCOUNT_NAME_BINDING_CANCEL_REQ,
            cmd::ACCOUNT_NAME_BINDING_CANCEL_RSP,
        ),
        (cmd::UPLOAD_PHOTO_SHARE_REQ, cmd::UPLOAD_PHOTO_SHARE_RSP),
        (
            cmd::CHANGE_PHOTO_SHARE_TITLE_REQ,
            cmd::CHANGE_PHOTO_SHARE_TITLE_RSP,
        ),
        (cmd::PHOTO_SHARE_DETAIL_REQ, cmd::PHOTO_SHARE_DETAIL_RSP),
        (cmd::OPERATE_PHOTO_SHARE_REQ, cmd::OPERATE_PHOTO_SHARE_RSP),
        (
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
        ),
        (
            cmd::PHOTO_SHARE_PAYMENT_ADD_UPLOAD_GRID_REQ,
            cmd::PHOTO_SHARE_PAYMENT_ADD_UPLOAD_GRID_RSP,
        ),
        (cmd::GET_EXPRESS_ADDRESS_REQ, cmd::GET_EXPRESS_ADDRESS_RSP),
        (
            cmd::UPLOAD_EXPRESS_ADDRESS_REQ,
            cmd::UPLOAD_EXPRESS_ADDRESS_RSP,
        ),
        (
            cmd::USE_ITEM_FRIEND_INTIMACY_REQ,
            cmd::USE_ITEM_FRIEND_INTIMACY_RSP,
        ),
        (cmd::INHERIT_CODE_USE_REQ, cmd::INHERIT_CODE_USE_RSP),
    ] {
        let status = send_bytes_status(&mut client, req_id, rsp_id, &[]).await;
        assert_eq!(status, FAIL, "expected Fail for online-only {req_id:?}");
    }

    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch6_1_mail_attachments_boot_claim_rollback_and_reopen() {
    use lh_application::handlers::account_and_social::AccountSocialRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let scratch_dir = dir.path().join("preflight-scratch");
    fs::create_dir_all(&scratch_dir).unwrap();
    let catalog = batch6_catalog(dir.path());
    let db_path = dir.path().join("mails_b6_1.sqlite3");

    let item_detail_json = json!([{
        "mainItem": {
            "itemId": 102,
            "itemTag": 9,
            "isNew": false,
            "tempPackIndex": 0,
            "baseItem": {"itemId": 102, "num": 75}
        },
        "transformedItem": [],
        "extras": [],
        "packType": 0,
        "extraQuality": 0
    }]);

    let player_id = PlayerId(42);
    {
        let store = SqliteStore::open(&db_path, 4).await.unwrap();
        let mut save: Value = serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
        save["profile"]["world_level"] = json!({"value": 1});
        save["profile"]["level"] = json!({"value": 1});
        save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
        for c in save["characters"]["roster"].as_array_mut().unwrap() {
            c["appearance"] = json!({});
        }
        save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
        save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
        let mut boot_proj = super::boot::projections(false);
        boot_proj.insert(
            "m1_boot_v1_2.supply_box".into(),
            json!({"state": "known", "box_state": "scheduled", "nextRewardTime": 1_900_000_000_i64}),
        );
        boot_proj.insert(
            "m1_boot_v1_2.mails".into(),
            json!({
                "state": "known",
                "mails": [
                    {
                        "mail_id": 9101,
                        "model_id": 0,
                        "mail_state": 0,
                        "sender": "System",
                        "send_time": 1_700_000_001,
                        "content_type": 1,
                        "title": "Notice Only",
                        "content": "Empty attachments",
                        "overdueDay": 30,
                        "reward": [],
                        "items": [],
                        "is_questionnaire": false,
                        "collect_status": false,
                        "is_gem_duel": false
                    },
                    {
                        "mail_id": 9102,
                        "model_id": 0,
                        "mail_state": 2,
                        "sender": "System",
                        "send_time": 1_700_000_002,
                        "content_type": 1,
                        "title": "Single Attachment",
                        "content": "One stack",
                        "overdueDay": 30,
                        "reward": [],
                        "items": [{"itemId": 102, "num": 50}],
                        "is_questionnaire": false,
                        "collect_status": false,
                        "is_gem_duel": false
                    },
                    {
                        "mail_id": 9103,
                        "model_id": 0,
                        "mail_state": 2,
                        "sender": "System",
                        "send_time": 1_700_000_003,
                        "content_type": 1,
                        "title": "Multi Attachment",
                        "content": "Gold + Starstone + Reward",
                        "overdueDay": 30,
                        "reward": item_detail_json,
                        "items": [{"itemId": 101, "num": 500}, {"itemId": 102, "num": 75}],
                        "is_questionnaire": false,
                        "collect_status": false,
                        "is_gem_duel": false
                    },
                    {
                        "mail_id": 9104,
                        "model_id": 0,
                        "mail_state": 3,
                        "sender": "System",
                        "send_time": 1_700_000_004,
                        "content_type": 1,
                        "title": "Already Claimed",
                        "content": "Claimed earlier",
                        "overdueDay": 30,
                        "reward": [],
                        "items": [{"itemId": 102, "num": 25}],
                        "is_questionnaire": false,
                        "collect_status": false,
                        "is_gem_duel": false
                    }
                ]
            }),
        );
        let retained_mails = boot_proj.get_mut("m1_boot_v1_2.mails").unwrap()["mails"]
            .as_array_mut()
            .unwrap();
        let mut deleted_mail = retained_mails[0].clone();
        deleted_mail["mail_id"] = json!(9106);
        retained_mails.push(deleted_mail);
        save["boot_projections"] = Value::Object(boot_proj);
        let stackables = save["inventory_and_currencies"]["stackable_items"]
            .as_array_mut()
            .unwrap();
        stackables.push(json!({"item_id": 101, "bag_tab": 1, "count": 1000}));
        stackables.push(json!({"item_id": 102, "bag_tab": 1, "count": 200}));
        let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
        import_canonical(
            &store,
            &from_json,
            catalog.0.manifest_sha256(),
            "synthetic",
            "2026-12-09T00:00:00Z",
        )
        .await
        .unwrap();

        // Leave 9102 and 9103 retained-only beside existing persisted rows.
        store
            .upsert_test_mail(player_id, 9101, 0, "Notice Only", "[]", "[]")
            .await
            .unwrap();
        store
            .upsert_test_mail(
                player_id,
                9104,
                3,
                "Already Claimed",
                r#"[{"itemId":102,"num":25}]"#,
                "[]",
            )
            .await
            .unwrap();
        store
            .upsert_test_mail(player_id, 9106, 1, "Deleted", "[]", "[]")
            .await
            .unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.update_mail_state_tx(player_id, 9106, 1, false, true)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        store.checkpoint_for_publication().await.unwrap();
        store.close().await;
    }

    // 1. Preflight check-boot passes on normalized mail rows with empty/single/multi/reward attachments.
    crate::runtime::check_boot_with_catalog(
        &db_path,
        &catalog.0,
        lh_types::OWNER_LABEL,
        &scratch_dir,
    )
    .await
    .unwrap();
    assert_eq!(fs::read_dir(&scratch_dir).unwrap().count(), 0);

    // 2. Live TCP boot GetMailsReq -> Claim single & multi -> Duplicate rejection -> Rollback failure.
    {
        let store = SqliteStore::open(&db_path, 4).await.unwrap();
        let (addr, shutdown, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
        let (mut client, _, _, _, _) = boot_client(addr).await;

        let mails_rsp: pb::GetMailsRsp = send_expect(
            &mut client,
            cmd::GET_MAILS_REQ,
            cmd::GET_MAILS_RSP,
            pb::GetMailsReq {},
        )
        .await;
        assert_eq!(mails_rsp.status, OK);
        assert_eq!(mails_rsp.mails.len(), 4);
        assert!(!mails_rsp.mails.iter().any(|m| m.mail_id == 9106));
        assert!(mails_rsp.mails[0].items.is_empty());
        assert_eq!(
            (
                mails_rsp.mails[1].mail_id,
                mails_rsp.mails[1].mail_state,
                mails_rsp.mails[1].items[0].item_id,
                mails_rsp.mails[1].items[0].num
            ),
            (9102, 2, 102, 50)
        );
        assert_eq!(
            (
                mails_rsp.mails[2].mail_id,
                mails_rsp.mails[2].mail_state,
                mails_rsp.mails[2].items.len(),
                mails_rsp.mails[2].reward.len()
            ),
            (9103, 2, 2, 1)
        );
        assert_eq!(
            (mails_rsp.mails[3].mail_id, mails_rsp.mails[3].mail_state),
            (9104, 3)
        );

        // Claim 9102 (single attachment: +50 item 102)
        let claim_single: pb::OperateMailsRsp = send_expect(
            &mut client,
            cmd::OPERATE_MAILS_REQ,
            cmd::OPERATE_MAILS_RSP,
            pb::OperateMailsReq {
                operate_type: 5,
                mail_id: 9102,
            },
        )
        .await;
        assert_eq!(claim_single.status, OK);
        assert_eq!(claim_single.claim_result.len(), 1);
        assert_eq!(
            store
                .read_test_stackable_balance(player_id, 102)
                .await
                .unwrap(),
            250
        );

        // Claim 9103 (multi attachment: +500 item 101, +75 item 102)
        let claim_multi: pb::OperateMailsRsp = send_expect(
            &mut client,
            cmd::OPERATE_MAILS_REQ,
            cmd::OPERATE_MAILS_RSP,
            pb::OperateMailsReq {
                operate_type: 5,
                mail_id: 9103,
            },
        )
        .await;
        assert_eq!(claim_multi.status, OK);
        assert_eq!(claim_multi.claim_result.len(), 2);
        let claimed_m3 = claim_multi
            .mails
            .iter()
            .find(|m| m.mail_id == 9103)
            .unwrap();
        assert_eq!(claimed_m3.mail_state, 3);
        assert_eq!(claimed_m3.reward.len(), 1);
        assert_eq!(
            (
                store
                    .read_test_stackable_balance(player_id, 101)
                    .await
                    .unwrap(),
                store
                    .read_test_stackable_balance(player_id, 102)
                    .await
                    .unwrap(),
            ),
            (1500, 325)
        );

        // Duplicate claims on 9102 & 9104 must reject without duplicate grants
        for dup_id in [9102, 9104] {
            let dup: pb::OperateMailsRsp = send_expect(
                &mut client,
                cmd::OPERATE_MAILS_REQ,
                cmd::OPERATE_MAILS_RSP,
                pb::OperateMailsReq {
                    operate_type: 5,
                    mail_id: dup_id,
                },
            )
            .await;
            assert_eq!(dup.status, pb::StatusCode::AlreadyGotReward as i32);
        }
        assert_eq!(
            (
                store
                    .read_test_stackable_balance(player_id, 101)
                    .await
                    .unwrap(),
                store
                    .read_test_stackable_balance(player_id, 102)
                    .await
                    .unwrap(),
            ),
            (1500, 325)
        );

        // Atomic rollback test: mail 9105 contains valid 101 (+100) + unconfigured 999_999 (+1).
        store
            .upsert_test_mail(
                player_id,
                9105,
                2,
                "Failing Claim",
                r#"[{"itemId":101,"num":100},{"itemId":999999,"num":1}]"#,
                "[]",
            )
            .await
            .unwrap();
        let failed_claim: pb::OperateMailsRsp = send_expect(
            &mut client,
            cmd::OPERATE_MAILS_REQ,
            cmd::OPERATE_MAILS_RSP,
            pb::OperateMailsReq {
                operate_type: 5,
                mail_id: 9105,
            },
        )
        .await;
        assert_eq!(failed_claim.status, pb::StatusCode::CfgNotFound as i32);
        assert_eq!(
            store
                .read_test_stackable_balance(player_id, 101)
                .await
                .unwrap(),
            1500,
            "partial reward must roll back atomically"
        );
        assert_eq!(
            store.read_test_mail_state(player_id, 9105).await.unwrap(),
            Some((2, false, false)),
            "mail_state must remain unclaimed (2) after rollback"
        );

        shutdown.cancel();
        task.await.unwrap();
        store.close().await;
    }

    // 3. Reopen persistence check: balances, claimed/unclaimed states, and check-boot after restart.
    {
        let store = SqliteStore::open(&db_path, 4).await.unwrap();
        assert_eq!(
            (
                store
                    .read_test_stackable_balance(player_id, 101)
                    .await
                    .unwrap(),
                store
                    .read_test_stackable_balance(player_id, 102)
                    .await
                    .unwrap(),
            ),
            (1500, 325)
        );
        assert_eq!(
            store.read_test_mail_state(player_id, 9103).await.unwrap(),
            Some((3, false, false))
        );
        assert_eq!(
            store.read_test_mail_state(player_id, 9105).await.unwrap(),
            Some((2, false, false))
        );
        // Verify claimed/unclaimed persistence on valid mails via fresh reopened TCP server, then test 9105 rollback + reopen check.
        store.delete_test_mail(player_id, 9105).await.unwrap();
        let (addr, shutdown, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
        let (mut client, _, _, _, _) = boot_client(addr).await;
        let mails_after: pb::GetMailsRsp = send_expect(
            &mut client,
            cmd::GET_MAILS_REQ,
            cmd::GET_MAILS_RSP,
            pb::GetMailsReq {},
        )
        .await;
        assert_eq!(mails_after.status, OK);
        assert!(!mails_after.mails.iter().any(|m| m.mail_id == 9106));
        assert_eq!(
            mails_after
                .mails
                .iter()
                .find(|m| m.mail_id == 9103)
                .unwrap()
                .mail_state,
            3
        );
        assert_eq!(
            mails_after
                .mails
                .iter()
                .find(|m| m.mail_id == 9101)
                .unwrap()
                .mail_state,
            0
        );
        let duplicate: pb::OperateMailsRsp = send_expect(
            &mut client,
            cmd::OPERATE_MAILS_REQ,
            cmd::OPERATE_MAILS_RSP,
            pb::OperateMailsReq {
                operate_type: 5,
                mail_id: 9103,
            },
        )
        .await;
        assert_eq!(duplicate.status, pb::StatusCode::AlreadyGotReward as i32);
        assert_eq!(
            store
                .read_test_stackable_balance(player_id, 102)
                .await
                .unwrap(),
            325
        );
        shutdown.cancel();
        task.await.unwrap();
        store.checkpoint_for_publication().await.unwrap();
        store.close().await;
    }
    crate::runtime::check_boot_with_catalog(
        &db_path,
        &catalog.0,
        lh_types::OWNER_LABEL,
        &scratch_dir,
    )
    .await
    .unwrap();
    assert_eq!(fs::read_dir(&scratch_dir).unwrap().count(), 0);
}

#[tokio::test]
async fn batch6_1_migration_aware_check_boot_pre_migration_and_fail_closed() {
    use std::collections::BTreeSet;
    let dir = tempfile::tempdir().unwrap();
    let scratch_dir = dir.path().join("preflight-scratch");
    fs::create_dir_all(&scratch_dir).unwrap();
    let catalog = batch6_catalog(dir.path());

    let make_save = |missing_mails: bool| -> Value {
        let mut save: Value = serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
        save["profile"]["world_level"] = json!({"value": 1});
        save["profile"]["level"] = json!({"value": 1});
        save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
        for c in save["characters"]["roster"].as_array_mut().unwrap() {
            c["appearance"] = json!({});
        }
        save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
        save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
        let mut boot_proj = super::boot::projections(false);
        boot_proj.insert(
            "m1_boot_v1_2.supply_box".into(),
            json!({"state": "known", "box_state": "scheduled", "nextRewardTime": 1_900_000_000_i64}),
        );
        boot_proj.insert(
            "m1_boot_v1_2.mails".into(),
            if missing_mails {
                json!({"state": "missing"})
            } else {
                json!({
                    "state": "known",
                    "mails": [{
                        "mail_id": 9201,
                        "model_id": 0,
                        "mail_state": 2,
                        "sender": "System",
                        "send_time": 1_700_000_000,
                        "content_type": 1,
                        "title": "PreMigration",
                        "content": "Gift",
                        "overdueDay": 30,
                        "reward": [],
                        "items": [{"itemId": 102, "num": 50}],
                        "is_questionnaire": false,
                        "collect_status": false,
                        "is_gem_duel": false
                    }]
                })
            },
        );
        save["boot_projections"] = Value::Object(boot_proj);
        save
    };

    // Pre-0013 synthetic DBs must pass disposable check-boot with their source bytes intact.
    for max_ver in [5_i64, 6, 12] {
        let case_dir = dir.path().join(format!("schema-max-{max_ver}"));
        fs::create_dir_all(&case_dir).unwrap();
        let db_path = case_dir.join("save.sqlite3");
        {
            let store = SqliteStore::open_at_schema_max_version(&db_path, max_ver)
                .await
                .unwrap();
            let import =
                CanonicalImport::parse(&serde_json::to_vec(&make_save(false)).unwrap()).unwrap();
            import_canonical(
                &store,
                &import,
                catalog.0.manifest_sha256(),
                "synthetic",
                "2026-12-09T00:00:00Z",
            )
            .await
            .unwrap();
            store.checkpoint_for_publication().await.unwrap();
            store.close().await;
        }
        let before_hash = sha256(&fs::read(&db_path).unwrap());
        let before_files: BTreeSet<_> = fs::read_dir(&case_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();

        crate::runtime::check_boot_with_catalog(
            &db_path,
            &catalog.0,
            lh_types::OWNER_LABEL,
            &scratch_dir,
        )
        .await
        .unwrap();

        let after_hash = sha256(&fs::read(&db_path).unwrap());
        let after_files: BTreeSet<_> = fs::read_dir(&case_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            before_hash, after_hash,
            "source DB mutated at schema {max_ver}"
        );
        assert_eq!(
            before_files, after_files,
            "sidefiles created at schema {max_ver}"
        );
        assert_eq!(fs::read_dir(&scratch_dir).unwrap().count(), 0);
    }

    // 2. Active uncheckpointed WAL on pre-migration [3..=6] passes check-boot without modifying source dir.
    {
        let wal_dir = dir.path().join("schema-6-active-wal");
        fs::create_dir_all(&wal_dir).unwrap();
        let db_path = wal_dir.join("save.sqlite3");
        let store = SqliteStore::open_at_schema_max_version(&db_path, 6)
            .await
            .unwrap();
        let import =
            CanonicalImport::parse(&serde_json::to_vec(&make_save(false)).unwrap()).unwrap();
        import_canonical(
            &store,
            &import,
            catalog.0.manifest_sha256(),
            "synthetic",
            "2026-12-09T00:00:00Z",
        )
        .await
        .unwrap();
        assert!(wal_dir.join("save.sqlite3-wal").exists());
        assert!(wal_dir.join("save.sqlite3-shm").exists());
        let before_files: BTreeSet<_> = fs::read_dir(&wal_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();

        crate::runtime::check_boot_with_catalog(
            &db_path,
            &catalog.0,
            lh_types::OWNER_LABEL,
            &scratch_dir,
        )
        .await
        .unwrap();

        let after_files: BTreeSet<_> = fs::read_dir(&wal_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(before_files, after_files);
        assert_eq!(fs::read_dir(&scratch_dir).unwrap().count(), 0);
        store.close().await;
    }

    // 3. Failing check-boot cases: unsupported newer schema (99), failed migration, and missing mandatory boot state.
    let fail_cases = [
        "unsupported-migration-99",
        "failed-migration-12",
        "mandatory-boot-gap",
    ];
    for case in fail_cases {
        let case_dir = dir.path().join(case);
        fs::create_dir_all(&case_dir).unwrap();
        let db_path = case_dir.join("save.sqlite3");
        {
            let store = SqliteStore::open(&db_path, 4).await.unwrap();
            let missing_mails = case == "mandatory-boot-gap";
            let import =
                CanonicalImport::parse(&serde_json::to_vec(&make_save(missing_mails)).unwrap())
                    .unwrap();
            import_canonical(
                &store,
                &import,
                catalog.0.manifest_sha256(),
                "synthetic",
                "2026-12-09T00:00:00Z",
            )
            .await
            .unwrap();
            if case == "unsupported-migration-99" {
                store
                    .record_test_migration_row(99, "future_schema_99", true)
                    .await
                    .unwrap();
            } else if case == "failed-migration-12" {
                store.set_test_migration_failed(12).await.unwrap();
            }
            store.checkpoint_for_publication().await.unwrap();
            store.close().await;
        }
        let before_hash = sha256(&fs::read(&db_path).unwrap());
        let before_files: BTreeSet<_> = fs::read_dir(&case_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();

        let err = crate::runtime::check_boot_with_catalog(
            &db_path,
            &catalog.0,
            lh_types::OWNER_LABEL,
            &scratch_dir,
        )
        .await
        .unwrap_err();
        assert!(!err.to_string().is_empty());

        let after_hash = sha256(&fs::read(&db_path).unwrap());
        let after_files: BTreeSet<_> = fs::read_dir(&case_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            before_hash, after_hash,
            "source DB mutated on failing {case}"
        );
        assert_eq!(
            before_files, after_files,
            "sidefiles created on failing {case}"
        );
        assert_eq!(
            fs::read_dir(&scratch_dir).unwrap().count(),
            0,
            "disposable scratch leaked on failing {case}"
        );
    }
}

#[tokio::test]
async fn batch6_2_native_compatibility_regressions() {
    use lh_application::{
        boot::{self, Query, ReadError, Reason, Reply},
        handlers::progression::ProgressionRepository,
        ports::{Repository, UnitOfWork},
    };
    let dir = tempfile::tempdir().unwrap();
    let catalog = batch6_catalog(dir.path());
    let db_path = dir.path().join("batch6_2.sqlite3");
    let player_id = PlayerId(42);

    {
        let store = SqliteStore::open(&db_path, 4).await.unwrap();
        let mut save: Value = serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
        save["profile"]["world_level"] = json!({"value": 1});
        save["profile"]["level"] = json!({"value": 1});
        save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
        for c in save["characters"]["roster"].as_array_mut().unwrap() {
            c["appearance"] = json!({});
        }
        save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
        save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
        let mut boot_proj = super::boot::projections(false);
        // Simulate an M1 v1.1 friends projection containing only buckets "1" and "2" (missing "3").
        boot_proj.insert(
            "m1_boot_v1_1.friends".into(),
            json!({
                "state": "known",
                "lists": {
                    "1": {"info": []},
                    "2": {"info": []}
                }
            }),
        );
        save["boot_projections"] = Value::Object(boot_proj);
        let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
        import_canonical(
            &store,
            &from_json,
            catalog.0.manifest_sha256(),
            "synthetic",
            "2026-12-09T00:00:00Z",
        )
        .await
        .unwrap();

        // Direct m1::main_data check: appearance must be Some even when avatar_frame=0 & pendant=0.
        let snapshot = store.snapshot(player_id).await.unwrap();
        let inventory = store.inventory(player_id).await.unwrap();
        let extras = store.main_data_extras(player_id).await.unwrap();
        assert_eq!((extras.avatar_frame, extras.pendant), (0, 0));
        let main = crate::m1::main_data(snapshot, &catalog.0, &inventory, &extras).unwrap();
        assert_eq!(
            main.appearance,
            Some(pb::PlayerAppearance {
                avatar_frame: 0,
                pendant: 0,
            })
        );

        // Invalid FriendReq selectors fail closed while 1..=3 succeed even when bucket "3" is absent.
        for bad in [0, 4] {
            assert!(matches!(
                boot::read(&store, &catalog.0, player_id, Query::Friends(bad)).await,
                Err(ReadError::Gap(g)) if matches!(g.reason, Reason::UnsupportedSelector)
            ));
        }
        for good in [1, 2, 3] {
            match boot::read(&store, &catalog.0, player_id, Query::Friends(good))
                .await
                .unwrap()
            {
                Reply::FriendRsp(r) => assert_eq!((r.status, r.info.len()), (OK, 0)),
                _ => panic!("unexpected reply"),
            }
        }

        let (addr, shutdown, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
        let (mut client, _, tcp_main, _, _) = boot_client(addr).await;

        // 1. Over TCP, PlayerMainDataRsp.appearance is always present when avatar_frame=0 & pendant=0.
        assert_eq!(
            tcp_main.appearance,
            Some(pb::PlayerAppearance {
                avatar_frame: 0,
                pendant: 0,
            })
        );

        // 2. Over TCP, FriendReq selectors 1, 2, 3 all succeed (status == 1).
        for kind in [1, 2, 3] {
            let f: pb::FriendRsp = send_expect(
                &mut client,
                cmd::FRIEND_REQ,
                cmd::FRIEND_RSP,
                pb::FriendReq { r#type: kind },
            )
            .await;
            assert_eq!((f.status, f.info.len()), (OK, 0));
        }

        // 3. Type-aware Story/Quest resolution (1723/1724):
        // (a) MainQuest(1) with Story ID 1_000_001 resolves to quest_id == 100_011.
        let main_accept: pb::AcceptQuestRsp = send_expect(
            &mut client,
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 1_000_001,
                quest_type: pb::EQuestType::MainQuest as i32,
            },
        )
        .await;
        let accepted = main_accept.quest.expect("resolved main quest");
        assert_eq!(
            (main_accept.status, accepted.quest_id, accepted.status),
            (OK, 100_011, 1)
        );

        // (b) Story ID under non-story quest_type MUST fail closed with CFG_NOT_FOUND (12).
        for bad_type in [
            pb::EQuestType::SideQuest as i32,
            pb::EQuestType::DailyQuest as i32,
            pb::EQuestType::None as i32,
        ] {
            let wrong_type: pb::AcceptQuestRsp = send_expect(
                &mut client,
                cmd::ACCEPT_QUEST_REQ,
                cmd::ACCEPT_QUEST_RSP,
                pb::AcceptQuestReq {
                    quest_id: 1_000_001,
                    quest_type: bad_type,
                },
            )
            .await;
            assert_eq!(
                (wrong_type.status, wrong_type.quest.is_none()),
                (pb::StatusCode::CfgNotFound as i32, true)
            );
        }

        // (c) Direct non-story quest_id works; mismatched type on quest 100_011 fails closed (12).
        let side_accept: pb::AcceptQuestRsp = send_expect(
            &mut client,
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 200_011,
                quest_type: pb::EQuestType::SideQuest as i32,
            },
        )
        .await;
        assert_eq!(
            (
                side_accept.status,
                side_accept.quest.as_ref().map(|q| q.quest_id)
            ),
            (OK, Some(200_011))
        );
        let mismatched: pb::AcceptQuestRsp = send_expect(
            &mut client,
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 100_011,
                quest_type: pb::EQuestType::SideQuest as i32,
            },
        )
        .await;
        assert_eq!(mismatched.status, pb::StatusCode::CfgNotFound as i32);

        // (d) Unknown ID returns CFG_NOT_FOUND (12) for both MainQuest and SideQuest.
        for qt in [
            pb::EQuestType::MainQuest as i32,
            pb::EQuestType::SideQuest as i32,
        ] {
            let unknown: pb::AcceptQuestRsp = send_expect(
                &mut client,
                cmd::ACCEPT_QUEST_REQ,
                cmd::ACCEPT_QUEST_RSP,
                pb::AcceptQuestReq {
                    quest_id: 9_999_999,
                    quest_type: qt,
                },
            )
            .await;
            assert_eq!(unknown.status, pb::StatusCode::CfgNotFound as i32);
        }

        shutdown.cancel();
        task.await.unwrap();
        store.checkpoint_for_publication().await.unwrap();
        store.close().await;
    }

    // Reopen persistence check for resolved MainQuest (100_011) and SideQuest (200_011).
    {
        let reopened = SqliteStore::open(&db_path, 2).await.unwrap();
        let mut tx = reopened.begin().await.unwrap();
        let q100011 = tx.get_quest(player_id, 100_011).await.unwrap().unwrap();
        let q200011 = tx.get_quest(player_id, 200_011).await.unwrap().unwrap();
        assert_eq!((q100011.quest_type, q100011.status), (1, 1));
        assert_eq!((q200011.quest_type, q200011.status), (2, 1));
        assert!(tx.get_quest(player_id, 1_000_001).await.unwrap().is_none());
        tx.rollback().await.unwrap();
        reopened.close().await;
    }
}

fn build_verified_catalog(dir: &Path, name: &str, entries: Vec<(&str, Value)>) -> VerifiedCatalog {
    let base_dir = dir.join("batch6_catalog");
    if !base_dir.exists() {
        let _ = batch6_catalog(dir);
    }
    let cat_dir = dir.join(name);
    let _ = fs::remove_dir_all(&cat_dir);
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(base_dir.join(MANIFEST)).unwrap()).unwrap();
    let files = manifest["files"].as_object_mut().unwrap();
    for key in files.keys() {
        let src = base_dir.join(key);
        let dst = cat_dir.join(key);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::copy(src, dst).unwrap();
    }
    for (rel, value) in entries {
        let bytes = serde_json::to_vec(&value).unwrap();
        let target = cat_dir.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&target, &bytes).unwrap();
        files.insert(
            rel.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    manifest["file_count"] = json!(files.len());
    let mbytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(cat_dir.join(MANIFEST), &mbytes).unwrap();
    let expected = sha256(&mbytes);
    VerifiedCatalog(lh_catalog::Catalog::load(&cat_dir, &expected, "m0_synthetic").unwrap())
}

#[tokio::test]
async fn gacha_root_contract_sorts_cards_sets_extra_quality_and_grants_dupe_rewards() {
    use lh_application::ports::{Repository, UnitOfWork};
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player_id = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    tx.adjust_stackable(player_id, 101, 1, 200_000)
        .await
        .unwrap();
    tx.adjust_stackable(player_id, 110, 1, 200).await.unwrap();
    tx.adjust_stackable(player_id, 31_101, 1, 10).await.unwrap();
    tx.adjust_stackable(player_id, 31_404, 1, 10).await.unwrap();
    tx.commit().await.unwrap();

    let catalog = build_verified_catalog(
        dir.path(),
        "gacha_root_contract",
        vec![
            (
                "data/GlobalConfig.json",
                json!({
                    "config": {
                        "datas": [
                            {"key": "Init_Character_IDs", "values": ["101001"]},
                            {"key": "Player_Energy_Max_Count", "values": ["600"]},
                            {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                            {"key": "Player_Level_Max", "values": ["50"]},
                            {"key": "Gacha_Record_Page_Count", "values": ["5"]},
                            {"key": "Gacha_Character_Quality4_Reward", "values": ["111:16"]},
                            {"key": "Gacha_Character_Quality3_Reward", "values": ["111:3"]},
                            {"key": "Gacha_Character_FullStarQuality4_Reward", "values": ["111:40"]},
                            {"key": "Gacha_Character_FullStarQuality3_Reward", "values": ["111:12"]},
                            {"key": "Gacha_Poster_Quality4_Reward", "values": ["111:20"]},
                            {"key": "Gacha_Poster_Quality3_Reward", "values": ["112:15"]}
                        ]
                    }
                }),
            ),
            (
                "data/Item.json",
                json!({
                    "item": {
                        "datas": [
                            {"i_d": 107, "quality": 3, "new_bag_item_tag": 9},
                            {"i_d": 110, "quality": 4, "new_bag_item_tag": 9},
                            {"i_d": 111, "quality": 4, "new_bag_item_tag": 9},
                            {"i_d": 112, "quality": 3, "new_bag_item_tag": 9},
                            {"i_d": 31_101, "quality": 3, "new_bag_item_tag": 9},
                            {"i_d": 31_404, "quality": 4, "new_bag_item_tag": 9},
                            {"i_d": 10_030, "quality": 3, "new_bag_item_tag": 5},
                            {"i_d": 10_040, "quality": 4, "new_bag_item_tag": 5},
                            {"i_d": 101_001, "quality": 3, "new_bag_item_tag": 7},
                            {"i_d": 202_002, "quality": 4, "new_bag_item_tag": 7},
                            {"i_d": 100_000_022, "new_bag_item_tag": 22}
                        ]
                    }
                }),
            ),
            (
                "data/Character.json",
                json!({
                    "character": {
                        "datas": [
                            {"i_d": 101, "new_weapon_system_type": 7},
                            {"i_d": 102, "new_weapon_system_type": 7},
                            {
                                "i_d": 101_001,
                                "star_effect_i_d": 1,
                                "repeat_item_i_d": 31_101,
                                "hair_i_d": 4011012,
                                "cloth_i_d": 4011013,
                                "spell_i_ds": [1010700],
                                "ex_spell_i_ds": [1010725]
                            },
                            {
                                "i_d": 202_002,
                                "star_effect_i_d": 1,
                                "repeat_item_i_d": 31_404,
                                "hair_i_d": 4020022,
                                "cloth_i_d": 4020023,
                                "spell_i_ds": [2020700, 2020715],
                                "ex_spell_i_ds": [2020725]
                            }
                        ]
                    },
                    "character_star": {
                        "datas": [{"i_d": 1, "star_info": [
                            {"star": 1, "item_num": 1},
                            {"star": 2, "item_num": 1},
                            {"star": 3, "item_num": 1},
                            {"star": 4, "item_num": 1},
                            {"star": 5, "item_num": 1}
                        ]}]
                    }
                }),
            ),
            (
                "data/Poster.json",
                json!({
                    "poster": {
                        "datas": [
                            {"i_d": 10_030, "item_i_d": 10_030, "illustration_i_d": 10_030},
                            {"i_d": 10_040, "item_i_d": 10_040, "illustration_i_d": 10_040}
                        ]
                    },
                    "poster_illustration": {"datas": []},
                    "poster_property": {"datas": []}
                }),
            ),
            (
                "data/Gacha.json",
                json!({
                    "info": {
                        "datas": [
                            {
                                "i_d": 903_101,
                                "opening_time": "2026-11-05 00:00:00",
                                "closing_time": "2026-12-03 23:59:59",
                                "method1_i_d": 903_101,
                                "consume_item1_i_d": 110, "method1_count": 1, "consume_item1_num": 1,
                                "consume_item2_i_d": 110, "method2_count": 10, "consume_item2_num": 10,
                                "character_i_d1": 202_002,
                                "big_guarantee_pool_i_d": 3023,
                                "new_u_i_gacha_type": 3,
                                "new_show_type": 1
                            },
                            {
                                "i_d": 903_102,
                                "opening_time": "2026-11-05 00:00:00",
                                "closing_time": "2026-12-03 23:59:59",
                                "method1_i_d": 903_102,
                                "consume_item1_i_d": 110, "method1_count": 1, "consume_item1_num": 1,
                                "consume_item2_i_d": 110, "method2_count": 10, "consume_item2_num": 10,
                                "new_u_i_gacha_type": 3,
                                "new_show_type": 1
                            },
                            {
                                "i_d": 904_001,
                                "opening_time": "2026-11-05 00:00:00",
                                "closing_time": "2026-12-03 23:59:59",
                                "method1_i_d": 904_001,
                                "consume_item1_i_d": 110, "method1_count": 1, "consume_item1_num": 1,
                                "consume_item2_i_d": 110, "method2_count": 10, "consume_item2_num": 10,
                                "poster_i_d1": 10_040,
                                "big_guarantee_pool_i_d": 5001,
                                "new_u_i_gacha_type": 4,
                                "new_show_type": 3
                            },
                            {
                                "i_d": 904_002,
                                "opening_time": "2026-11-05 00:00:00",
                                "closing_time": "2026-12-03 23:59:59",
                                "method1_i_d": 904_002,
                                "consume_item1_i_d": 110, "method1_count": 1, "consume_item1_num": 1,
                                "consume_item2_i_d": 110, "method2_count": 10, "consume_item2_num": 10,
                                "new_u_i_gacha_type": 4,
                                "new_show_type": 3
                            },
                            {
                                "i_d": 3023,
                                "opening_time": "2026-11-05 00:00:00",
                                "closing_time": "2026-12-03 23:59:59",
                                "method1_i_d": 3023,
                                "consume_item1_i_d": 110, "method1_count": 1, "consume_item1_num": 1,
                                "consume_item2_i_d": 110, "method2_count": 10, "consume_item2_num": 10,
                                "character_i_d1": 202_002,
                                "big_guarantee_pool_i_d": 3023,
                                "new_u_i_gacha_type": 3,
                                "new_show_type": 1
                            }
                        ]
                    },
                    "pool": {
                        "datas": [
                            {"i_d": 903_101, "items": [{"free_gacha_pool_i_d": 3023}]},
                            {"i_d": 903_102, "items": [{"free_gacha_pool_i_d": 300}]},
                            {"i_d": 904_001, "items": [{"free_gacha_pool_i_d": 5001}]},
                            {"i_d": 904_002, "items": [{"free_gacha_pool_i_d": 100}]},
                            {"i_d": 3023, "items": [{"free_gacha_pool_i_d": 100}, {"free_gacha_pool_i_d": 200}, {"free_gacha_pool_i_d": 300}, {"free_gacha_pool_i_d": 3023}]}
                        ]
                    },
                    "reward_pool": {
                        "datas": [
                            {"i_d": 100, "items": [{"item_i_d": 10_030}]},
                            {"i_d": 200, "items": [{"item_i_d": 10_040}]},
                            {"i_d": 300, "items": [{"item_i_d": 101_001}]},
                            {"i_d": 3023, "items": [{"item_i_d": 202_002}]},
                            {"i_d": 5001, "items": [{"item_i_d": 10_040}]}
                        ]
                    }
                }),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_b6_at(&store, catalog, "2026-11-15 12:00:00").await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    let extra_count = |extras: &[pb::ItemInfo], id: u32| -> Option<i64> {
        extras
            .iter()
            .find(|e| e.item_id == id)
            .and_then(|e| match &e.item {
                Some(pb::item_info::Item::BaseItem(b)) => Some(b.num),
                _ => None,
            })
    };

    // 1. New SSR character (202002): Item::Character + real Character.json defaults + voucher 107 x1500
    let first_ssr: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_101,
            is_single: true,
        },
    )
    .await;
    assert_eq!(first_ssr.status, OK);
    let d1 = &first_ssr.items[0];
    assert_eq!(d1.extra_quality, 4);
    let m1 = d1.main_item.as_ref().unwrap();
    assert!(m1.is_new);
    match &m1.item {
        Some(pb::item_info::Item::Character(ch)) => {
            assert_eq!(ch.character_id, 202_002);
            assert_eq!(ch.outfit_presets[0].hair, 4020022);
            assert_eq!(ch.outfit_presets[0].clothes, 4020023);
            let sids: Vec<u32> = ch.character_skill_list.iter().map(|s| s.skill_id).collect();
            assert_eq!(sids, vec![2020700, 2020715, 2020725]);
        }
        other => panic!("expected Item::Character, got {other:?}"),
    }
    assert_eq!(extra_count(&d1.extras, 107), Some(1500));

    // 2. Non-full-star dupe SSR character: transformed_item = repeat_item 31404 x3, extras = 107 x1500 + 111 x16
    let dupe_ssr: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_101,
            is_single: true,
        },
    )
    .await;
    let d2 = &dupe_ssr.items[0];
    assert_eq!(d2.extra_quality, 4);
    assert!(!d2.main_item.as_ref().unwrap().is_new);
    assert_eq!(extra_count(&d2.transformed_item, 31_404), Some(3));
    assert_eq!(extra_count(&d2.extras, 107), Some(1500));
    assert_eq!(extra_count(&d2.extras, 111), Some(16));

    // 3. Promote 202002 & 101001 to star 5 via CHARACTER_STAR_UP_REQ and verify FullStar dupe rewards (111 x40 & 111 x12)
    let sr_new: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_102,
            is_single: true,
        },
    )
    .await;
    assert_eq!(sr_new.status, OK);
    for char_id in [202_002, 101_001] {
        for _ in 0..5 {
            let up: pb::CharacterStarUpRsp = send_expect(
                &mut client,
                cmd::CHARACTER_STAR_UP_REQ,
                cmd::CHARACTER_STAR_UP_RSP,
                pb::CharacterStarUpReq { char_id },
            )
            .await;
            assert_eq!(up.status, OK);
        }
    }
    let full_ssr: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_101,
            is_single: true,
        },
    )
    .await;
    assert_eq!(
        extra_count(&full_ssr.items[0].transformed_item, 111),
        Some(40)
    );
    assert_eq!(extra_count(&full_ssr.items[0].extras, 107), Some(1500));

    let full_sr: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_102,
            is_single: true,
        },
    )
    .await;
    assert_eq!(full_sr.items[0].extra_quality, 3);
    assert_eq!(
        extra_count(&full_sr.items[0].transformed_item, 111),
        Some(12)
    );
    assert_eq!(extra_count(&full_sr.items[0].extras, 107), Some(500));

    // 4. Poster new -> dupe conversion (SSR 10040 -> 111 x20 + 107 x500; SR 10030 -> 112 x15 + 107 x50)
    let p_ssr_new: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 904_001,
            is_single: true,
        },
    )
    .await;
    assert!(p_ssr_new.items[0].main_item.as_ref().unwrap().is_new);
    assert_eq!(extra_count(&p_ssr_new.items[0].extras, 107), Some(500));
    assert_eq!(extra_count(&p_ssr_new.items[0].extras, 111), None);

    let p_ssr_dupe: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 904_001,
            is_single: true,
        },
    )
    .await;
    assert!(!p_ssr_dupe.items[0].main_item.as_ref().unwrap().is_new);
    assert_eq!(extra_count(&p_ssr_dupe.items[0].extras, 107), Some(500));
    assert_eq!(extra_count(&p_ssr_dupe.items[0].extras, 111), Some(20));

    let _p_sr_new: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 904_002,
            is_single: true,
        },
    )
    .await;
    let p_sr_dupe: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 904_002,
            is_single: true,
        },
    )
    .await;
    assert!(!p_sr_dupe.items[0].main_item.as_ref().unwrap().is_new);
    assert_eq!(extra_count(&p_sr_dupe.items[0].extras, 107), Some(50));
    assert_eq!(extra_count(&p_sr_dupe.items[0].extras, 112), Some(15));

    // 5. 10-pull sorting: non-empty extra_quality on every card, descending (is_char, extra_quality)
    let ten: pb::GachaRsp = send_expect(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 3023,
            is_single: false,
        },
    )
    .await;
    assert_eq!(ten.status, OK);
    assert_eq!(ten.items.len(), 10);
    assert!(ten.items.iter().all(|d| d.extra_quality >= 3));
    let keys: Vec<(bool, u32)> = ten
        .items
        .iter()
        .map(|d| {
            let is_primary = d
                .main_item
                .as_ref()
                .is_some_and(|m| matches!(m.item_tag, 7 | 21));
            (is_primary, d.extra_quality)
        })
        .collect();
    assert!(
        keys.windows(2).all(|w| w[0] >= w[1]),
        "unsorted cards: {keys:?}"
    );

    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w2a_f06_history_survives_first_draw() {
    use lh_application::canonical::ImportRepository;
    use lh_application::handlers::gacha::GachaReader;
    use lh_application::ports::{Repository, UnitOfWork};
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    tx.insert_retained(
        player,
        &[(
            "m1_boot_v1_1.gacha",
            json!({"state":"known","gachas":[{
                "gachaId":905000,"gachaTimes":372,"guarantee":48,"hasFullPick":true,
                "optionalValue":0,"optionalUpItem":0,"choose_pool_id":0,"isFree":false
            }]}),
        )]
        .into_iter()
        .collect(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let before = store
        .read_test_stackable_balance(player, 110)
        .await
        .unwrap();
    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, ..) = boot_client(addr).await;
    let list: pb::GachaListRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::GACHA_LIST_REQ,
        cmd::GACHA_LIST_RSP,
        pb::GachaListReq {},
    )
    .await;
    let state = list.gachas.iter().find(|r| r.gacha_id == 905000).unwrap();
    assert_eq!(
        (state.gacha_times, state.guarantee, state.has_full_pick),
        (372, 48, true)
    );
    let r: pb::GachaRsp = client
        .rpc(
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 905000,
                is_single: true,
            },
        )
        .await;
    assert_eq!(r.status, OK);
    assert_pack_balance(&client.pack_notice().await, 110, before - 1);
    let drawn = r.info.unwrap();
    assert_eq!(drawn.gacha_times, 373);
    assert!(drawn.has_full_pick);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 110)
            .await
            .unwrap(),
        before - 1
    );
    assert_eq!(
        store
            .list_gacha_records_page(player, 905000, 0, 10)
            .await
            .unwrap()
            .0,
        1
    );
    let list: pb::GachaListRsp = client
        .rpc(
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
    assert_eq!(
        list.gachas.iter().find(|r| r.gacha_id == 905000),
        Some(&drawn)
    );
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w1_f05_public_home_denies_legacy_and_module_writes() {
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, ..) = boot_client(addr).await;
    for channel_label in [64, 65] {
        let jump: pb::ChangeSceneChannelRsp = send_expect(
            &mut client,
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                channel_label,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(jump.status, OK);
        let take: pb::TakeOutFurnitureRsp = send_expect(
            &mut client,
            cmd::TAKE_OUT_FURNITURE_REQ,
            cmd::TAKE_OUT_FURNITURE_RSP,
            pb::TakeOutFurnitureReq {
                furniture_id: 1,
                is_put_in_package: true,
            },
        )
        .await;
        assert_ne!(take.status, OK);
        let place: pb::PlaceFurnitureRsp = send_expect(
            &mut client,
            cmd::PLACE_FURNITURE_REQ,
            cmd::PLACE_FURNITURE_RSP,
            pb::PlaceFurnitureReq {
                furniture_id: 42,
                furniture_item_id: 31000,
                ..Default::default()
            },
        )
        .await;
        assert_ne!(place.status, OK);
        let clear: pb::GardenFurnitureRemoveAllRsp = send_expect(
            &mut client,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
            pb::GardenFurnitureRemoveAllReq {},
        )
        .await;
        assert_ne!(clear.status, OK);
        let info: pb::GetGardenInfoRsp = send_expect(
            &mut client,
            cmd::GET_GARDEN_INFO_REQ,
            cmd::GET_GARDEN_INFO_RSP,
            pb::GetGardenInfoReq {},
        )
        .await;
        assert!(info.garden_info.is_none());
    }
    assert_eq!(
        store
            .garden(PlayerId(42))
            .await
            .unwrap()
            .unwrap()
            .furniture
            .len(),
        1
    );
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w1_f04_scheme_stock_points_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let stock = store
        .read_test_stackable_balance(player, 31000)
        .await
        .unwrap();
    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, ..) = boot_client(addr).await;
    let save: pb::GardenFurnitureSaveRsp = send_expect(
        &mut client,
        cmd::GARDEN_FURNITURE_SAVE_REQ,
        cmd::GARDEN_FURNITURE_SAVE_RSP,
        pb::GardenFurnitureSaveReq { scheme_id: 1 },
    )
    .await;
    assert_eq!(save.status, OK);
    let clear: pb::GardenFurnitureRemoveAllRsp = send_expect(
        &mut client,
        cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
        cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
        pb::GardenFurnitureRemoveAllReq {},
    )
    .await;
    assert_eq!(clear.status, OK);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 31000)
            .await
            .unwrap(),
        stock + 1
    );
    let apply: pb::GardenFurnitureApplySchemeRsp = send_expect(
        &mut client,
        cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ,
        cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
        pb::GardenFurnitureApplySchemeReq { scheme_id: 1 },
    )
    .await;
    assert_eq!(apply.status, OK);
    let batch: pb::GardenFurnitureBatchUpdateNotice = client.next().await.decode_message().unwrap();
    assert_eq!(batch.furniture_point_num, 1193);
    drop(client);
    stop.cancel();
    task.await.unwrap();
    store.close().await;
    let db = SqliteStore::open(&dir.path().join("batch6.sqlite3"), 2)
        .await
        .unwrap();
    assert_eq!(
        db.read_test_stackable_balance(player, 31000).await.unwrap(),
        stock
    );
    assert_eq!(
        db.garden(player).await.unwrap().unwrap().furniture_num,
        1193
    );
    db.close().await;
}

// Follows the client's own furniture arithmetic: it adds one when a piece is picked from the bag,
// subtracts the number in each change notice, and may place more while owned > used.
/// Points in use and limit of the garden info sent after a piece is taken from or returned to
/// the bag.
async fn pushed_points(client: &mut Client) -> (u32, u32) {
    let frame = client.next().await;
    assert_eq!(frame.msg_id(), cmd::GET_GARDEN_INFO_RSP);
    let info: pb::GetGardenInfoRsp = frame.decode_message().unwrap();
    let info = info.garden_info.unwrap();
    (info.furniture_num, info.furniture_limit_num)
}

#[tokio::test]
async fn garden_furniture_counts_match_the_client_after_a_refused_placement() {
    use lh_application::{
        layout::{LayoutEdit, edit_layout},
        ports::{Repository, UnitOfWork},
    };

    const ITEM: u32 = 31_000; // 1,193 points: 41 pieces fit in 50,000
    let player = PlayerId(42);
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let catalog = batch6_catalog(dir.path());
    for id in 1_000..1_040 {
        let piece = lh_domain::Placement::new(
            lh_types::FurnitureInstanceId(id),
            lh_types::ItemTemplateId(ITEM),
            [id as f64, 0.0, 0.0],
            [0.0; 3],
            0,
        )
        .unwrap();
        edit_layout(
            &store,
            player,
            &format!("fill-{id}"),
            LayoutEdit::Place(piece),
            &catalog.0,
        )
        .await
        .unwrap();
    }
    let counts = |data: &pb::PlayerMainDataRsp, packs: &[pb::PackNotice]| {
        let used = data
            .furniture_item_info
            .iter()
            .find(|item| item.item_id == ITEM)
            .map_or(0, |item| item.num);
        let owned = packs
            .iter()
            .flat_map(|pack| &pack.items)
            .filter_map(|detail| detail.main_item.as_ref()?.item.as_ref())
            .find_map(|item| match item {
                pb::item_info::Item::BaseItem(base) if base.item_id == ITEM => Some(base.num),
                _ => None,
            })
            .unwrap();
        (used, owned)
    };
    let stock = async || {
        store
            .read_test_stackable_balance(player, ITEM)
            .await
            .unwrap()
    };
    let free = stock().await;

    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, _, data, packs, _) = boot_client(addr).await;
    let (mut used, owned) = counts(&data, &packs);
    assert_eq!((used, owned - used), (41, free));

    for _ in 0..3 {
        let hold: pb::HandingFurnitureRsp = rpc_after_boot_activity_notices(
            &mut client,
            cmd::HANDING_FURNITURE_REQ,
            cmd::HANDING_FURNITURE_RSP,
            pb::HandingFurnitureReq { item_id: ITEM },
        )
        .await;
        assert_eq!(hold.status, OK);
        // The next piece does not fit, so the client is told the garden is full and keeps it in
        // hand. Placing it anyway is refused and returns it to the bag.
        assert_eq!(pushed_points(&mut client).await, (50_000, 50_000));
        used += 1;
        let place: pb::PlaceFurnitureRsp = rpc_after_boot_activity_notices(
            &mut client,
            cmd::PLACE_FURNITURE_REQ,
            cmd::PLACE_FURNITURE_RSP,
            pb::PlaceFurnitureReq {
                furniture_id: hold.furniture_id,
                furniture_item_id: ITEM,
                pos: Some(pb::Vector3::default()),
                rot: Some(pb::Vector3::default()),
                layer_num: 0,
            },
        )
        .await;
        assert_eq!(place.status, pb::StatusCode::FurnitureNumLimit as i32);
        let removed = client.next().await;
        assert_eq!(removed.msg_id(), cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE);
        let removed: pb::SceneGardenFurnitureRemoveNotice = removed.decode_message().unwrap();
        assert_eq!(removed.furniture_id, hold.furniture_id);
        let change = client.next().await;
        assert_eq!(change.msg_id(), cmd::FURNITURE_ITEM_CHANGE_NOTICE);
        let change: pb::FurnitureItemChangeNotice = change.decode_message().unwrap();
        used -= change.furniture_item_info.unwrap().num;
        assert_eq!((used, owned - used), (41, stock().await));
    }

    // Returning a piece that does not fit gives the client the real points back.
    let hold: pb::HandingFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::HANDING_FURNITURE_REQ,
        cmd::HANDING_FURNITURE_RSP,
        pb::HandingFurnitureReq { item_id: ITEM },
    )
    .await;
    assert_eq!(pushed_points(&mut client).await, (50_000, 50_000));
    let returned: pb::TakeOutHandingFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::TAKE_OUT_HANDING_FURNITURE_REQ,
        cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
        pb::TakeOutHandingFurnitureReq {
            furniture_id: hold.furniture_id,
        },
    )
    .await;
    assert_eq!(returned.status, OK);
    assert_eq!(pushed_points(&mut client).await, (41 * 1_193, 50_000));

    // Lifting a placed piece keeps it in use; only storing it reports a returned piece. The
    // remove notice would destroy the piece in hand, so the player lifting it does not get one.
    let lifted: pb::TakeOutFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::TAKE_OUT_FURNITURE_REQ,
        cmd::TAKE_OUT_FURNITURE_RSP,
        pb::TakeOutFurnitureReq {
            furniture_id: 1_000,
            is_put_in_package: false,
        },
    )
    .await;
    assert_eq!(lifted.status, OK);
    let info: pb::GetGardenInfoRsp = client
        .rpc(
            cmd::GET_GARDEN_INFO_REQ,
            cmd::GET_GARDEN_INFO_RSP,
            pb::GetGardenInfoReq {},
        )
        .await;
    // It fits where it was, so it can be put down again.
    assert_eq!(info.garden_info.unwrap().furniture_num, 40 * 1_193);
    let stored: pb::TakeOutFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::TAKE_OUT_FURNITURE_REQ,
        cmd::TAKE_OUT_FURNITURE_RSP,
        pb::TakeOutFurnitureReq {
            furniture_id: 1_001,
            is_put_in_package: true,
        },
    )
    .await;
    assert_eq!(stored.status, OK);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE
    );
    let change: pb::FurnitureItemChangeNotice = client.next().await.decode_message().unwrap();
    used -= change.furniture_item_info.unwrap().num;
    assert_eq!((used, owned - used), (40, stock().await));

    // The piece in hand still counts as in use after logging in again.
    drop(client);
    let (client, _, data, packs, _) = boot_client(addr).await;
    assert_eq!(counts(&data, &packs), (used, owned));
    drop(client);

    let mut tx = store.begin().await.unwrap();
    let grant =
        lh_application::handlers::item_ops::grant_items(&mut tx, &catalog.0, player, &[(ITEM, 2)])
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    let Some(pb::item_info::Item::BaseItem(base)) =
        &grant.pack_items[0].main_item.as_ref().unwrap().item
    else {
        panic!("furniture must stay a stack");
    };
    assert_eq!(base.num, owned + 2);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w1_held_item_is_recoverable_after_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut client, ..) = boot_client(addr).await;
    let hold: pb::HandingFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::HANDING_FURNITURE_REQ,
        cmd::HANDING_FURNITURE_RSP,
        pb::HandingFurnitureReq { item_id: 30001 },
    )
    .await;
    assert_eq!(hold.status, OK);
    // Discard the pending stock notice and the session before relog.
    drop(client);
    let (mut client, _, _, _, scene) = boot_client(addr).await;
    let data = scene.scene_garden_data.unwrap();
    let entry = &data.player_handing_furniture_info_map[&hold.furniture_id];
    assert_eq!(entry.furniture_info.unwrap().furniture_item_id, 30001);
    let cancel: pb::TakeOutHandingFurnitureRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::TAKE_OUT_HANDING_FURNITURE_REQ,
        cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
        pb::TakeOutHandingFurnitureReq {
            furniture_id: hold.furniture_id,
        },
    )
    .await;
    assert_eq!(cancel.status, OK);
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 30001)
            .await
            .unwrap(),
        1
    );
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w1_f04_tcp_two_sessions_one_item_and_retry_after_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let (addr, stop, task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    // Race two independent writers against the same fixture. A second login on
    // the first listener would evict the first writer before it could reserve.
    let (other, stop_other, other_task) = spawn_b6(&store, batch6_catalog(dir.path())).await;
    let (mut first, ..) = boot_client(addr).await;
    let (mut second, ..) = boot_client(other).await;
    async fn reserve(client: &mut Client) -> pb::HandingFurnitureRsp {
        send_expect(
            client,
            cmd::HANDING_FURNITURE_REQ,
            cmd::HANDING_FURNITURE_RSP,
            pb::HandingFurnitureReq { item_id: 30001 },
        )
        .await
    }
    let (a, b) = tokio::join!(reserve(&mut first), reserve(&mut second));
    assert_ne!(a.status == OK, b.status == OK);
    let (held, rejected) = if a.status == OK { (a, b) } else { (b, a) };
    assert_eq!(rejected.status, pb::StatusCode::ItemNotEnough as i32);
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 30001)
            .await
            .unwrap(),
        0
    );
    drop(first);
    drop(second);
    stop_other.cancel();
    other_task.await.unwrap();
    let (mut client, _, _, _, scene) = boot_client(addr).await;
    let map = scene
        .scene_garden_data
        .unwrap()
        .player_handing_furniture_info_map;
    assert_eq!(map.len(), 1);
    assert!(map.contains_key(&held.furniture_id));
    for success in [true, false] {
        let cancel: pb::TakeOutHandingFurnitureRsp = send_expect(
            &mut client,
            cmd::TAKE_OUT_HANDING_FURNITURE_REQ,
            cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
            pb::TakeOutHandingFurnitureReq {
                furniture_id: held.furniture_id,
            },
        )
        .await;
        assert_eq!(cancel.status == OK, success);
    }
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 30001)
            .await
            .unwrap(),
        1
    );
    stop.cancel();
    task.await.unwrap();
}

fn w3a_catalog(root: &Path) -> VerifiedCatalog {
    let _ = batch6_catalog(root);
    let src_dir = root.join("batch6_catalog");
    let cat_dir = root.join("w3a_catalog");
    if cat_dir.exists() {
        fs::remove_dir_all(&cat_dir).unwrap();
    }
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    for entry in fs::read_dir(src_dir.join("data")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), cat_dir.join("data").join(entry.file_name())).unwrap();
    }
    let write_json = |name: &str, val: Value| {
        fs::write(cat_dir.join(name), serde_json::to_vec(&val).unwrap()).unwrap();
    };

    let mut items: Vec<Value> = {
        let cur: Value =
            serde_json::from_slice(&fs::read(cat_dir.join("data/Item.json")).unwrap()).unwrap();
        cur["item"]["datas"].as_array().unwrap().clone()
    };
    for extra in [
        json!({"i_d": 3702, "new_bag_item_tag": 6}),
        json!({"i_d": 3704, "new_bag_item_tag": 6}),
        json!({"i_d": 604, "new_bag_item_tag": 9}),
        json!({"i_d": 4_022_034, "new_bag_item_tag": 9}),
        json!({"i_d": 4_042_014, "new_bag_item_tag": 9}),
        json!({"i_d": 20_600_001, "new_bag_item_tag": 9}),
    ] {
        items.push(extra);
    }
    write_json("data/Item.json", json!({"item": {"datas": items}}));

    write_json(
        "data/Cooking.json",
        json!({
            "cook_food": {
                "datas": [{
                    "i_d": 7001,
                    "cook_level": 1,
                    "need_item_i_d": 11,
                    "need_item_count": 2,
                    "cook_food_items": [{"food_item_i_d": 601, "food_item_count": 3}],
                    "get_item_i_d": 602,
                    "successful_probability": 1.0,
                    "cook_food_quest_rewards": [
                        {"achieve_condition_i_d": 91_001, "reward_i_d": 201},
                        {"achieve_condition_i_d": 91_002, "reward_i_d": 201}
                    ]
                }]
            },
            "cook_level": {
                "datas": [{"i_d": 1, "upgrade_level_by_proficiency": 10, "need_item_i_d": 101, "need_item_count": 20}, {"i_d": 2}]
            },
            "cook_spell": {
                "datas": [{
                    "i_d": 11_001,
                    "cook_spell_items": [
                        {"level": 1, "need_cook_level": 1, "need_time": 3600, "need_currency_i_d": 101, "need_currency_count": 15},
                        {"level": 2, "need_cook_level": 1, "need_time": 3600, "need_currency_i_d": 101, "need_currency_count": 25}
                    ]
                }]
            }
        }),
    );

    write_json(
        "data/Make.json",
        json!({
            "make_item": {
                "datas": [
                    {"i_d": 7002, "make_level": 1, "need_item_i_d": 0, "need_item_count": 0, "make_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 603, "successful_probability": 1.0},
                    {"i_d": 7005, "make_level": 1, "need_item_i_d": 11, "need_item_count": 5, "make_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 604, "successful_probability": 0.0}
                ]
            }
        }),
    );

    write_json(
        "data/Spin.json",
        json!({
            "spin_item": {
                "datas": [
                    {"i_d": 7004, "spin_level": 1, "need_item_i_d": 0, "need_item_count": 0, "spin_items": [{"item_i_d": 601, "item_count": 1}], "get_item_i_d": 603, "successful_probability": 1.0},
                    {"i_d": 4_022_034, "spin_level": 1, "need_formula_item_i_d": 4_022_034, "need_item_i_d": 11, "need_item_count": 30, "get_item_i_d": 4_042_014, "successful_probability": 1.0}
                ]
            }
        }),
    );

    write_json(
        "data/Fishing.json",
        json!({
            "fishing_info": {
                "datas": [{
                    "i_d": 5_023_046,
                    "item_i_d": 5_023_046,
                    "new_day_type": 2,
                    "fish_achieve_rewards": [{"achieve_condition_i_d": 92_001, "reward_i_d": 201}]
                }]
            },
            "fishing_spell": {
                "datas": [{
                    "i_d": 21_001,
                    "fishing_spell_items": [
                        {"level": 1, "need_fish_level": 2, "need_time": 0, "need_currency_i_d": 101, "need_currency_count": 10}
                    ]
                }]
            }
        }),
    );

    write_json(
        "data/LifeGather.json",
        json!({
            "life_gather_item": {
                "datas": [{
                    "i_d": 20_600_001,
                    "life_gather_achieve_rewards": [{"achieve_condition_i_d": 96_001, "reward_i_d": 201}]
                }]
            }
        }),
    );

    write_json(
        "data/Scene.json",
        json!({
            "scene": {
                "datas": [
                    {"i_d": 1, "scene_name": "World", "new_scene_type": 1, "gather_rule_i_d": 1},
                    {"i_d": 9999, "scene_name": "Garden"}
                ]
            }
        }),
    );
    write_json(
        "data/ScenesConfigAsset.json",
        json!({
            "Scenes": [
                {"ID": 9999},
                {
                    "ID": 1,
                    "Born": [{"Position": {"x": 12, "y": 34, "z": 56}}],
                    "GatherPointSetInfo": [{"GatherPointSets": [{"LifeGatherPointers": [{"Index": 1, "GatherID": 1}]}]}]
                }
            ]
        }),
    );
    write_json(
        "data/Gather.json",
        json!({
            "gather": {
                "datas": [{
                    "i_d": 1,
                    "gather_group_info": [{"reward": 600_001, "new_weapon_type": 5}]
                }]
            },
            "gather_reward": {
                "datas": [{
                    "i_d": 600_001,
                    "gather_reward_group_info": [{"item_i_d": 20_600_001, "count": 1}]
                }]
            },
            "gather_rule": {
                "datas": [{"i_d": 1, "wood_num": 10, "flower_num": 10}]
            }
        }),
    );

    write_json(
        "data/Achieve.json",
        json!({
            "achieve": {
                "datas": [
                    {"i_d": 91_001, "count_param": 1},
                    {"i_d": 91_002, "count_param": 5},
                    {"i_d": 92_001, "count_param": 1},
                    {"i_d": 96_001, "count_param": 1},
                    {"i_d": 101, "new_achieve_condition": 82, "count_param": 1},
                    {"i_d": 102, "count_param": 1},
                    {"i_d": 103, "count_param": 1}
                ]
            }
        }),
    );

    write_json(
        "data/Shovel.json",
        json!({"shovel": {"datas": [{"i_d": 3704, "item_i_d": 3704, "excavate_time": 600, "success_rate": 1000, "collection_i_d": 201}]}}),
    );
    write_json(
        "data/Treasure.json",
        json!({"treasure": {"datas": [{"i_d": 3702, "collection_i_d": 201}]}}),
    );
    write_json(
        "data/ArchaeologyAchieve.json",
        json!({"archaeology_achieve": {"datas": [{"i_d": 1, "new_archaeology_type": 1, "items": [{"achieve_i_d": 3801, "reward_i_d": 201}]}]}}),
    );

    write_json(
        "data/Activity.json",
        json!({
            "activity": {
                "datas": [
                    {"i_d": 201, "new_activity_type": 1, "activity_i_d": 201, "opening_time": "2020-01-01 00:00:00", "closing_time": "2099-01-01 00:00:00"},
                    {"i_d": 1001, "new_activity_type": 2, "activity_i_d": 1001, "opening_time": "2020-01-01 00:00:00", "closing_time": "2099-01-01 00:00:00"},
                    {"i_d": 1, "new_activity_type": 3, "activity_i_d": 1, "opening_time": "2020-01-01 00:00:00", "closing_time": "2099-01-01 00:00:00"}
                ]
            }
        }),
    );

    write_json(
        "data/BattlePass.json",
        json!({
            "battle_pass": {
                "datas": [{
                    "i_d": 1,
                    "day_quest_i_d": 1,
                    "week_quest_i_d": 2,
                    "season_quest_i_d": 3,
                    "max_exp": 1500,
                    "battle_pass_level_ups": [
                        {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 100}]},
                        {"level": 2, "battle_pass_reward": [{"item_i_d": 102, "item_num": 50}]},
                        {"level": 3, "battle_pass_reward": [{"item_i_d": 102, "item_num": 50}]}
                    ]
                }]
            },
            "battle_pass_queset": {
                "datas": [
                    {"i_d": 1, "battle_pass_queset_item": [{"achieve_i_d": 101, "exp": 1000}]},
                    {"i_d": 2, "battle_pass_queset_item": [{"achieve_i_d": 102, "exp": 1000}]},
                    {"i_d": 3, "battle_pass_queset_item": [{"achieve_i_d": 103, "exp": 1000}]}
                ]
            }
        }),
    );

    let mut files = BTreeMap::new();
    for entry in fs::read_dir(cat_dir.join("data")).unwrap() {
        let entry = entry.unwrap();
        let bytes = fs::read(entry.path()).unwrap();
        let rel = format!("data/{}", entry.file_name().to_string_lossy());
        files.insert(
            rel,
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    let manifest = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest), "m0_synthetic").unwrap())
}

#[tokio::test]
async fn w3a_f38_f22_life_skill_study_timer_relog_force_study_and_craft_outcome() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    let base_secs = 1_760_000_000_i64;
    let clock = Arc::new(TestClock(AtomicI64::new(base_secs * 1_000)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    let cur_102 = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    if cur_102 > 0 {
        tx.adjust_stackable(player, 102, 1, -cur_102).await.unwrap();
    }
    tx.adjust_stackable(player, 601, 2, 10).await.unwrap();
    tx.commit().await.unwrap();
    let starstone_0 = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    assert_eq!(starstone_0, 0);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(w3a_catalog(dir.path())),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            fishing_delay_override_ms: Some(10),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    let (mut client, ..) = boot_client(addr).await;

    // 1. Fishing need_fish_level=2 must block lv=1 even with is_force_study=true
    let blocked_fish: pb::LifeSkillLevelUpRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::LIFE_SKILL_LEVEL_UP_REQ,
        cmd::LIFE_SKILL_LEVEL_UP_RSP,
        pb::LifeSkillLevelUpReq {
            life_type: 2,
            skill_id: 21_001,
            is_force_study: true,
        },
    )
    .await;
    assert_ne!(blocked_fish.status, OK);

    // 2. Timed study (need_time = 3600): level remains 0 before deadline across relog
    let gold_before_study = store
        .read_test_stackable_balance(player, 101)
        .await
        .unwrap();
    let timed: pb::LifeSkillLevelUpRsp = client
        .rpc(
            cmd::LIFE_SKILL_LEVEL_UP_REQ,
            cmd::LIFE_SKILL_LEVEL_UP_RSP,
            pb::LifeSkillLevelUpReq {
                life_type: 1,
                skill_id: 11_001,
                is_force_study: false,
            },
        )
        .await;
    assert_eq!(timed.status, OK);
    let timed_sk = &timed.life_skills.as_ref().unwrap().life_skill_info[0];
    assert_eq!(timed_sk.lv, 0);
    assert!(timed_sk.start_study_time > 0);
    let _ = client.pack_notice().await;
    assert_eq!(
        store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap(),
        gold_before_study - 15
    );

    // Relog before 3600s elapsed: still lv=0
    drop(client);
    clock.0.store((base_secs + 100) * 1_000, Ordering::SeqCst);
    let (mut client, ..) = boot_client(addr).await;
    let skills_mid: pb::GetLifeSkillRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::GET_LIFE_SKILL_REQ,
        cmd::GET_LIFE_SKILL_RSP,
        pb::GetLifeSkillReq { life_type: 1 },
    )
    .await;
    assert_eq!(skills_mid.skill_info[0].lv, 0);

    // Advance past 3600s + ping => emits 1376 LifeSkillLevelUpNotice & updates lv=1
    clock.0.store((base_secs + 3601) * 1_000, Ordering::SeqCst);
    let (ping_pkt, ping_seq) = client.counters.next(cmd::PLAYER_PING_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::PLAYER_PING_REQ,
            ping_pkt,
            ping_seq,
            &pb::PlayerPingReq::default(),
        ))
        .await
        .unwrap();
    let mut saw_lv_up = false;
    loop {
        let f = client.next().await;
        if f.msg_id() == cmd::PLAYER_PING_RSP {
            break;
        }
        if f.msg_id() == cmd::LIFE_SKILL_LEVEL_UP_NOTICE {
            let notice: pb::LifeSkillLevelUpNotice = f.decode_message().unwrap();
            assert_eq!(notice.life_skills[0].life_skill_info[0].lv, 1);
            saw_lv_up = true;
        }
    }
    assert!(saw_lv_up);

    // 3. Force study with insufficient Starstone => fails & G4 rollback (Gold unchanged, still lv=1)
    let gold_before_force = store
        .read_test_stackable_balance(player, 101)
        .await
        .unwrap();
    let fail_force: pb::LifeSkillLevelUpRsp = client
        .rpc(
            cmd::LIFE_SKILL_LEVEL_UP_REQ,
            cmd::LIFE_SKILL_LEVEL_UP_RSP,
            pb::LifeSkillLevelUpReq {
                life_type: 1,
                skill_id: 11_001,
                is_force_study: true,
            },
        )
        .await;
    assert_eq!(fail_force.status, pb::StatusCode::ItemNotEnough as i32);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap(),
        gold_before_force
    );

    // Grant Starstone (102): force_study succeeds, emits 1376, same-packet retry replays cleanly
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 102, 1, 100).await.unwrap();
    tx.commit().await.unwrap();
    let force_req = pb::LifeSkillLevelUpReq {
        life_type: 1,
        skill_id: 11_001,
        is_force_study: true,
    };
    let (fpkt, fseq) = client.counters.next(cmd::LIFE_SKILL_LEVEL_UP_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::LIFE_SKILL_LEVEL_UP_REQ,
            fpkt,
            fseq,
            &force_req,
        ))
        .await
        .unwrap();
    // The server may tell the weather or the star tree at any moment.
    let f_rsp: pb::LifeSkillLevelUpRsp = loop {
        let frame = client.next().await;
        if frame.msg_id() == cmd::LIFE_SKILL_LEVEL_UP_RSP {
            break frame.decode_message().unwrap();
        }
        assert_eq!(frame.head.packet_id, 0, "{:?}", frame.msg_id());
    };
    assert_eq!(
        (
            f_rsp.status,
            f_rsp.life_skills.as_ref().unwrap().life_skill_info[0].lv
        ),
        (OK, 2)
    );
    let _ = client.pack_notice().await;
    assert_eq!(
        client.next().await.msg_id(),
        cmd::LIFE_SKILL_LEVEL_UP_NOTICE
    );
    let bal_after_force = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    assert_eq!(bal_after_force, 80); // force_study_cost_v1(3600) == 20

    // Exact same packet replay must not charge again
    client
        .socket
        .send(Frame::message(
            cmd::LIFE_SKILL_LEVEL_UP_REQ,
            fpkt,
            fseq,
            &force_req,
        ))
        .await
        .unwrap();
    let f_replay: pb::LifeSkillLevelUpRsp = client.next().await.decode_message().unwrap();
    assert_eq!(
        (
            f_replay.status,
            f_replay.life_skills.as_ref().unwrap().life_skill_info[0].lv
        ),
        (OK, 2)
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 102)
            .await
            .unwrap(),
        80
    );

    // 4. F22: Zero-prob craft fails cleanly (OK, is_success=false, no 604 item) + replay idempotent
    let fail_req = pb::MakePropReq { make_id: 7005 };
    let (mpkt, mseq) = client.counters.next(cmd::MAKE_PROP_REQ);
    client
        .socket
        .send(Frame::message(cmd::MAKE_PROP_REQ, mpkt, mseq, &fail_req))
        .await
        .unwrap();
    let m_rsp: pb::MakePropRsp = client.next().await.decode_message().unwrap();
    assert_eq!(
        (
            m_rsp.status,
            m_rsp.life_common_result.as_ref().unwrap().is_success
        ),
        (OK, false)
    );
    let _ = client.pack_notice().await;
    assert_eq!(client.next().await.msg_id(), cmd::LIFE_PROFICIENCY_NOTICE);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 604)
            .await
            .unwrap(),
        0
    );
    client
        .socket
        .send(Frame::message(cmd::MAKE_PROP_REQ, mpkt, mseq, &fail_req))
        .await
        .unwrap();
    let m_replay: pb::MakePropRsp = client.next().await.decode_message().unwrap();
    assert_eq!(
        (
            m_replay.status,
            m_replay.life_common_result.as_ref().unwrap().is_success
        ),
        (OK, false)
    );

    // 5. F22: FormulaStaminaOnly Spin recipe 4_022_034 requires formula ownership
    let no_formula: pb::SewingRsp = send_expect(
        &mut client,
        cmd::SEWING_REQ,
        cmd::SEWING_RSP,
        pb::SewingReq {
            sewing_id: 4_022_034,
        },
    )
    .await;
    assert_eq!(no_formula.status, pb::StatusCode::Fail as i32);

    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 4_022_034, 1, 1).await.unwrap();
    tx.commit().await.unwrap();
    let ok_formula: pb::SewingRsp = send_expect(
        &mut client,
        cmd::SEWING_REQ,
        cmd::SEWING_RSP,
        pb::SewingReq {
            sewing_id: 4_022_034,
        },
    )
    .await;
    assert_eq!(
        (
            ok_formula.status,
            ok_formula.life_common_result.as_ref().unwrap().is_success
        ),
        (OK, true)
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 4_042_014)
            .await
            .unwrap(),
        1
    );

    // 6. F22: Fishing (2) & LifeGather (6) achieve projection (1370/1392/1366) & claim
    let fish: pb::FishingRsp = send_expect(
        &mut client,
        cmd::FISHING_REQ,
        cmd::FISHING_RSP,
        pb::FishingReq {
            is_cancel: false,
            fishing_box_id: 0,
            fishing_rod_id: 0,
            fishing_pond_id: 1001,
        },
    )
    .await;
    assert_eq!(fish.status, OK);
    while client.next().await.msg_id() != cmd::FISHING_RESULT_NOTICE {}
    let fish_ach: pb::GetLifeAchieveRsp = send_expect(
        &mut client,
        cmd::GET_LIFE_ACHIEVE_REQ,
        cmd::GET_LIFE_ACHIEVE_RSP,
        pb::GetLifeAchieveReq { life_type: 2 },
    )
    .await;
    assert!(
        fish_ach
            .life_achieve
            .as_ref()
            .unwrap()
            .life_achieve
            .iter()
            .any(|a| a.achieve_id == 92_001 && a.count >= 1)
    );
    let fish_claim: pb::GetLifeAchievementRewardRsp = send_expect(
        &mut client,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
        pb::GetLifeAchievementRewardReq {
            life_type: 2,
            achieve_id: 92_001,
        },
    )
    .await;
    assert_eq!(fish_claim.status, OK);

    // LifeGather (6): transfer to scene 1, gather 20_600_001, verify 1370 & claim
    let _: pb::ChangeSceneChannelRsp = send_expect(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    let gathered: pb::GatherRsp = send_expect(
        &mut client,
        cmd::GATHER_REQ,
        cmd::GATHER_RSP,
        pb::GatherReq {
            gather_item: Some(pb::GatherItem {
                index: 1,
                reward: 600_001,
                is_lucky: false,
            }),
        },
    )
    .await;
    assert_eq!(gathered.status, OK);
    let gather_info: pb::GetLifeInfoRsp = send_expect(
        &mut client,
        cmd::GET_LIFE_INFO_REQ,
        cmd::GET_LIFE_INFO_RSP,
        pb::GetLifeInfoReq { life_type: 6 },
    )
    .await;
    assert!(
        gather_info
            .life_achieve
            .unwrap()
            .life_achieve
            .iter()
            .any(|a| a.achieve_id == 96_001 && a.count >= 1)
    );
    let gather_claim: pb::GetLifeAchievementRewardRsp = send_expect(
        &mut client,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
        pb::GetLifeAchievementRewardReq {
            life_type: 6,
            achieve_id: 96_001,
        },
    )
    .await;
    assert_eq!(gather_claim.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w3a_f23_treasure_dig_domain_shovel_cooldown_and_illustration_split() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }
    let clock = Arc::new(TestClock(AtomicI64::new(1_760_000_000_000)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let catalog = w3a_catalog(dir.path());
    let player = PlayerId(42);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    let (mut client, ..) = boot_client(addr).await;

    // 1. Passing Shovel ID 3704 as treasure_id is strictly rejected (CfgNotFound)
    let bad_domain: pb::TreasureDigRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::TREASURE_DIG_REQ,
        cmd::TREASURE_DIG_RSP,
        pb::TreasureDigReq { treasure_id: 3704 },
    )
    .await;
    assert_eq!(bad_domain.status, pb::StatusCode::CfgNotFound as i32);

    // 2. Digging Treasure 3702 without owned Shovel is rejected (NotEligible)
    let no_shovel: pb::TreasureDigRsp = client
        .rpc(
            cmd::TREASURE_DIG_REQ,
            cmd::TREASURE_DIG_RSP,
            pb::TreasureDigReq { treasure_id: 3702 },
        )
        .await;
    assert_eq!(no_shovel.status, pb::StatusCode::Fail as i32);

    // 3. Grant Shovel 3704 -> dig succeeds, same-packet replay idempotent, immediate new packet blocked by cooldown
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 3704, 1, 1).await.unwrap();
    tx.commit().await.unwrap();
    let req = pb::TreasureDigReq { treasure_id: 3702 };
    let (pkt, seq) = client.counters.next(cmd::TREASURE_DIG_REQ);
    client
        .socket
        .send(Frame::message(cmd::TREASURE_DIG_REQ, pkt, seq, &req))
        .await
        .unwrap();
    let ok_dig: pb::TreasureDigRsp = client.next().await.decode_message().unwrap();
    assert_eq!((ok_dig.status, ok_dig.success), (OK, true));
    let _ = client.pack_notice().await;
    assert_eq!(
        store
            .read_test_stackable_balance(player, 3702)
            .await
            .unwrap(),
        1
    );

    client
        .socket
        .send(Frame::message(cmd::TREASURE_DIG_REQ, pkt, seq, &req))
        .await
        .unwrap();
    let replay_dig: pb::TreasureDigRsp = client.next().await.decode_message().unwrap();
    assert_eq!((replay_dig.status, replay_dig.success), (OK, true));
    assert_eq!(
        store
            .read_test_stackable_balance(player, 3702)
            .await
            .unwrap(),
        1
    );

    let cooldown_err: pb::TreasureDigRsp = client
        .rpc(cmd::TREASURE_DIG_REQ, cmd::TREASURE_DIG_RSP, req)
        .await;
    assert_ne!(cooldown_err.status, OK);

    // 4. Advance past 600s cooldown -> second dig succeeds, and 4525 Illustration claim remains isolated
    clock.0.store(1_760_000_601_000, Ordering::SeqCst);
    let ok_dig2: pb::TreasureDigRsp = send_expect(
        &mut client,
        cmd::TREASURE_DIG_REQ,
        cmd::TREASURE_DIG_RSP,
        req,
    )
    .await;
    assert_eq!((ok_dig2.status, ok_dig2.success), (OK, true));
    assert_eq!(
        store
            .read_test_stackable_balance(player, 3702)
            .await
            .unwrap(),
        2
    );

    let ill: pb::TreasureIllustrationRewardRsp = send_expect(
        &mut client,
        cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
        cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
        pb::TreasureIllustrationRewardReq {
            archaeology_type: 1,
            id: 3702,
        },
    )
    .await;
    assert_eq!(ill.status, OK);
    let ill_dup: pb::TreasureIllustrationRewardRsp = send_expect(
        &mut client,
        cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
        cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
        pb::TreasureIllustrationRewardReq {
            archaeology_type: 1,
            id: 3702,
        },
    )
    .await;
    assert_ne!(ill_dup.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w3a_f30_restaurant_and_sandbag_state_machines() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let catalog = w3a_catalog(dir.path());
    let player = PlayerId(42);
    // Zero coin item 117 first so G4 insufficient-funds rollback can be verified
    let mut tx = store.begin().await.unwrap();
    let cur117 = store
        .read_test_stackable_balance(player, 117)
        .await
        .unwrap();
    if cur117 > 0 {
        tx.adjust_stackable(player, 117, 1, -cur117).await.unwrap();
    }
    tx.commit().await.unwrap();

    let (addr, stop, task) = spawn_b6(&store, catalog).await;
    let (mut client, ..) = boot_client(addr).await;

    // 1. Restaurant: insufficient coin rejects Buy (type=1) cleanly without mutating state
    let r_info: pb::RestaurantGameInfoRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::RESTAURANT_GAME_INFO_REQ,
        cmd::RESTAURANT_GAME_INFO_RSP,
        pb::RestaurantGameInfoReq { activity_id: 801 },
    )
    .await;
    assert_eq!(r_info.status, OK);

    let poor_buy: pb::RestaurantGameOperateRsp = client
        .rpc(
            cmd::RESTAURANT_GAME_OPERATE_REQ,
            cmd::RESTAURANT_GAME_OPERATE_RSP,
            pb::RestaurantGameOperateReq {
                activity_id: 801,
                r#type: 1,
                buy_pool_id: 101,
                grid: vec![],
            },
        )
        .await;
    assert_eq!(poor_buy.status, pb::StatusCode::ItemNotEnough as i32);

    // Grant 117 coin, Buy twice (slots 1 & 2 get food 1), Mix [1, 2] -> food 2, Recycle [1] -> refund
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 117, 1, 20).await.unwrap();
    tx.commit().await.unwrap();
    for _ in 0..2 {
        let buy: pb::RestaurantGameOperateRsp = send_expect(
            &mut client,
            cmd::RESTAURANT_GAME_OPERATE_REQ,
            cmd::RESTAURANT_GAME_OPERATE_RSP,
            pb::RestaurantGameOperateReq {
                activity_id: 801,
                r#type: 1,
                buy_pool_id: 101,
                grid: vec![],
            },
        )
        .await;
        assert_eq!(buy.status, OK);
    }
    let mix: pb::RestaurantGameOperateRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_OPERATE_RSP,
        pb::RestaurantGameOperateReq {
            activity_id: 801,
            r#type: 2,
            buy_pool_id: 0,
            grid: vec![1, 2],
        },
    )
    .await;
    assert_eq!(mix.status, OK);
    assert_eq!(mix.grid.iter().find(|g| g.index == 1).unwrap().food, 2);

    let recycle: pb::RestaurantGameOperateRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_OPERATE_RSP,
        pb::RestaurantGameOperateReq {
            activity_id: 801,
            r#type: 3,
            buy_pool_id: 0,
            grid: vec![1],
        },
    )
    .await;
    assert_eq!(recycle.status, OK);

    // Reject invalid operate type=99 and eating from empty slot
    let bad_op: pb::RestaurantGameOperateRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_OPERATE_RSP,
        pb::RestaurantGameOperateReq {
            activity_id: 801,
            r#type: 99,
            buy_pool_id: 0,
            grid: vec![],
        },
    )
    .await;
    assert_ne!(bad_op.status, OK);
    let bad_eat: pb::RestaurantGameEatRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_EAT_REQ,
        cmd::RESTAURANT_GAME_EAT_RSP,
        pb::RestaurantGameEatReq {
            customer_index: 0,
            grid: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_ne!(bad_eat.status, OK);

    // Buy into slot 1, Eat succeeds, Quest claim succeeds once & rejects double claim
    let buy3: pb::RestaurantGameOperateRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_OPERATE_RSP,
        pb::RestaurantGameOperateReq {
            activity_id: 801,
            r#type: 1,
            buy_pool_id: 101,
            grid: vec![],
        },
    )
    .await;
    assert_eq!(buy3.status, OK);
    let eat: pb::RestaurantGameEatRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_EAT_REQ,
        cmd::RESTAURANT_GAME_EAT_RSP,
        pb::RestaurantGameEatReq {
            customer_index: 0,
            grid: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_eq!(eat.status, OK);
    let rq1: pb::RestaurantGameQuestRewardRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_QUEST_REWARD_REQ,
        cmd::RESTAURANT_GAME_QUEST_REWARD_RSP,
        pb::RestaurantGameQuestRewardReq {
            quest_id: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_eq!(rq1.status, OK);
    let rq_dup: pb::RestaurantGameQuestRewardRsp = send_expect(
        &mut client,
        cmd::RESTAURANT_GAME_QUEST_REWARD_REQ,
        cmd::RESTAURANT_GAME_QUEST_REWARD_RSP,
        pb::RestaurantGameQuestRewardReq {
            quest_id: 1,
            activity_id: 801,
        },
    )
    .await;
    assert_ne!(rq_dup.status, OK);

    // 2. Sandbag (701): reject unowned/invalid ops, Hit -> DropNotice, Box & Server milestone single claim
    let bad_hit: pb::ActivitySandbagHitRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_HIT_REQ,
        cmd::ACTIVITY_SANDBAG_HIT_RSP,
        pb::ActivitySandbagHitReq {
            activity_id: 99_999,
            npc_id: 1,
            hit_count: 1,
        },
    )
    .await;
    assert_ne!(bad_hit.status, OK);

    let hit: pb::ActivitySandbagHitRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_HIT_REQ,
        cmd::ACTIVITY_SANDBAG_HIT_RSP,
        pb::ActivitySandbagHitReq {
            activity_id: 701,
            npc_id: 1,
            hit_count: 5,
        },
    )
    .await;
    assert_eq!((hit.status, hit.hit_count), (OK, 5));

    let bad_seq: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 0,
            seq_list: vec![99],
        },
    )
    .await;
    assert_ne!(bad_seq.status, OK);

    let box_claim: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 0,
            seq_list: vec![1],
        },
    )
    .await;
    assert_eq!(box_claim.status, OK);
    let box_dup: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 0,
            seq_list: vec![1],
        },
    )
    .await;
    assert_ne!(box_dup.status, OK);

    let milestone: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 1,
            seq_list: vec![1],
        },
    )
    .await;
    assert_eq!(milestone.status, OK);
    let milestone_dup: pb::ActivitySandbagRewardRsp = send_expect(
        &mut client,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_RSP,
        pb::ActivitySandbagRewardReq {
            activity_id: 701,
            reward_type: 1,
            seq_list: vec![1],
        },
    )
    .await;
    assert_ne!(milestone_dup.status, OK);

    drop(client);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w3a_f42_activity_and_battle_pass_notices_rollover_and_reconnect() {
    use lh_application::handlers::events_and_activities::ActivitiesRepository;
    use lh_application::handlers::progression::ProgressionRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use lh_application::progress_engine::PassScope;
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }
    // Just before Monday CN 05:00 boundary
    let boundary = ((4 + 52 * 61 * 7) * 86_400 - 10_800) * 1_000;
    let clock = Arc::new(TestClock(AtomicI64::new(boundary - 10_000)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let mut tx = store.begin().await.unwrap();
    tx.add_bp_progress(
        PlayerId(42),
        PassScope {
            pass: 1,
            activity: 1,
            key: lh_domain::economy::cn_week_number(boundary / 1_000 - 10),
            period: 2,
        },
        102,
        1,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let catalog = w3a_catalog(dir.path());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    // 1. Fresh boot collects 1982, 1990, 1994, 2138 notices
    let (mut client, ..) = boot_client(addr).await;
    let (ping_pkt, ping_seq) = client.counters.next(cmd::PLAYER_PING_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::PLAYER_PING_REQ,
            ping_pkt,
            ping_seq,
            &pb::PlayerPingReq::default(),
        ))
        .await
        .unwrap();
    let mut boot_mids = Vec::new();
    loop {
        let f = client.next().await;
        if f.msg_id() == cmd::PLAYER_PING_RSP {
            break;
        }
        if f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE {
            let bp: pb::ActivityBattlePassInfoNotice = f.decode_message().unwrap();
            assert!(!bp.info.is_empty());
            assert!(!bp.quest_info_lst.is_empty());
        }
        boot_mids.push(f.msg_id());
    }
    for expected in [
        cmd::ACTIVITY_CHANGE_NOTICE,
        cmd::ACTIVITY_QUEST_DATA_NOTICE,
        cmd::ACTIVITY_REGULAR_DATA_NOTICE,
        cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE,
    ] {
        assert!(
            boot_mids.contains(&expected),
            "missing boot notice {expected:?}"
        );
    }

    // 2. 1991 -> 1990, 1995 -> 1994, 2135 -> 2138; whereas 2131 & 2133 update via Rsp only (no 2138 spam)
    {
        use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
        use lh_application::ports::{Repository, UnitOfWork};
        use lh_application::progress_engine::daily_regular_scope;
        let today = lh_domain::economy::cn_day_number(boundary / 1_000 - 10);
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 1,
                count: 1,
                finished: true,
                finish_time: 1_700_000_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.add_bp_progress(PlayerId(42), daily_regular_scope(today), 1, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (p1, s1) = client.counters.next(cmd::ACTIVITY_QUEST_REWARD_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            p1,
            s1,
            &pb::ActivityQuestRewardReq {
                activity_id: 1001,
                param: 1,
                is_progress: false,
            },
        ))
        .await
        .unwrap();
    assert_eq!(client.next().await.msg_id(), cmd::ACTIVITY_QUEST_REWARD_RSP);
    let _ = client.pack_notice().await;
    assert_eq!(
        client.next().await.msg_id(),
        cmd::ACTIVITY_QUEST_DATA_NOTICE
    );

    let (p2, s2) = client.counters.next(cmd::ACTIVITY_REGULAR_REWARD_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            p2,
            s2,
            &pb::ActivityRegularRewardReq {
                activity_id: 201,
                param: 1,
                pool_type: 1,
            },
        ))
        .await
        .unwrap();
    assert_eq!(
        client.next().await.msg_id(),
        cmd::ACTIVITY_REGULAR_REWARD_RSP
    );
    let _ = client.pack_notice().await;
    assert_eq!(
        client.next().await.msg_id(),
        cmd::ACTIVITY_REGULAR_DATA_NOTICE
    );

    // 2135 claim caps week_exp at max_week_exp=1500 & emits 2138
    let bp_q: pb::GetActivityBattlePassQuestRewardRsp = send_expect(
        &mut client,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
        pb::GetActivityBattlePassQuestRewardReq {
            activity_battle_pass_id: 1,
            achieve_id: 101,
        },
    )
    .await;
    assert_eq!((bp_q.status, bp_q.current_week_exp), (OK, 1000));
    assert_eq!(
        client.next().await.msg_id(),
        cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
    );

    let bp_q2: pb::GetActivityBattlePassQuestRewardRsp = send_expect(
        &mut client,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
        pb::GetActivityBattlePassQuestRewardReq {
            activity_battle_pass_id: 1,
            achieve_id: 102,
        },
    )
    .await;
    assert_eq!((bp_q2.status, bp_q2.current_week_exp), (OK, 1500));
    assert_eq!(
        client.next().await.msg_id(),
        cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
    );

    // 2133 & 2131 update directly via Rsp (immediate Ping confirms NO 2138 notice emitted)
    let lv1: pb::GetActivityBattlePassLevelRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
            pb::GetActivityBattlePassLevelRewardReq {
                activity_battle_pass_id: 1,
                level: 1,
                is_get_free_reward: true,
            },
        )
        .await;
    assert_eq!(lv1.status, OK);
    let _ = client.pack_notice().await;
    let buy: pb::ActivityBattlePassBuyExpRsp = client
        .rpc(
            cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_REQ,
            cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_RSP,
            pb::ActivityBattlePassBuyExpReq {
                activity_battle_pass_id: 1,
            },
        )
        .await;
    assert_eq!(buy.status, OK);
    let _ = client.pack_notice().await;
    let ping_after_bp: pb::PlayerPingRsp = client
        .rpc(
            cmd::PLAYER_PING_REQ,
            cmd::PLAYER_PING_RSP,
            pb::PlayerPingReq::default(),
        )
        .await;
    assert_eq!(ping_after_bp.status, OK);

    // 3. Cross Monday CN 05:00 boundary => rollover emits 2138, resets week_exp & daily/weekly quests, preserves level 1 claim
    clock.0.store(boundary + 5_000, Ordering::SeqCst);
    let (pp, ps) = client.counters.next(cmd::PLAYER_PING_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::PLAYER_PING_REQ,
            pp,
            ps,
            &pb::PlayerPingReq::default(),
        ))
        .await
        .unwrap();
    let mut saw_bp_reset = false;
    loop {
        let f = client.next().await;
        if f.msg_id() == cmd::PLAYER_PING_RSP {
            break;
        }
        if f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE {
            let n: pb::ActivityBattlePassInfoNotice = f.decode_message().unwrap();
            assert_eq!(n.info[0].week_exp, 0);
            assert!(n.info[0].free_lv_reward_lst.contains(&1));
            saw_bp_reset = true;
        }
    }
    assert!(saw_bp_reset);

    // Level 1 cannot be re-claimed after rollover
    let dup_lv1: pb::GetActivityBattlePassLevelRewardRsp = send_expect(
        &mut client,
        cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
        pb::GetActivityBattlePassLevelRewardReq {
            activity_battle_pass_id: 1,
            level: 1,
            is_get_free_reward: true,
        },
    )
    .await;
    assert_ne!(dup_lv1.status, OK);

    // 4. Reconnect with is_reconnect=true re-emits 1982/1990/1994/2138 matching persisted state
    let mut tx = store.begin().await.unwrap();
    let persisted_bp = tx.load_battle_pass_tx(PlayerId(42), 1).await.unwrap();
    tx.rollback().await.unwrap();
    let (resume_pkt, _) = client.counters.next(cmd::GACHA_LIST_REQ);
    tokio::io::AsyncWriteExt::shutdown(client.socket.get_mut())
        .await
        .unwrap();
    drop(client);
    tokio::time::sleep(Duration::from_millis(25)).await;

    let mut reconn = Client {
        socket: tokio_util::codec::Framed::new(
            TcpStream::connect(addr).await.unwrap(),
            lh_net::FrameCodec::default(),
        ),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
    };
    let _: pb::VerifyLoginTokenRsp = reconn
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                account_type: 0,
                sdk_uid: "canonical-42".into(),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        )
        .await;
    reconn
        .socket
        .send(Frame::message(
            cmd::PLAYER_LOGIN_REQ,
            resume_pkt,
            0,
            &pb::PlayerLoginReq {
                is_reconnect: true,
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    let login_frame = timeout(Duration::from_secs(5), reconn.socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(login_frame.msg_id(), cmd::PLAYER_LOGIN_RSP);
    reconn.response_sequence = login_frame.head.seq_id;
    let reconn_rsp: pb::PlayerLoginRsp = login_frame.decode_message().unwrap();
    assert_eq!(
        (reconn_rsp.status, reconn_rsp.reconnect_success),
        (OK, true)
    );
    reconn
        .socket
        .send(Frame::message(
            cmd::PLAYER_PING_REQ,
            resume_pkt,
            0,
            &pb::PlayerPingReq::default(),
        ))
        .await
        .unwrap();
    let mut reconn_mids = Vec::new();
    loop {
        let f = reconn.next().await;
        if f.msg_id() == cmd::PLAYER_PING_RSP {
            break;
        }
        if f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE {
            let n: pb::ActivityBattlePassInfoNotice = f.decode_message().unwrap();
            assert_eq!(n.info[0].total_exp, persisted_bp.total_exp);
            assert_eq!(n.info[0].free_lv_reward_lst, persisted_bp.claimed_free);
        }
        reconn_mids.push(f.msg_id());
    }
    for expected in [
        cmd::ACTIVITY_CHANGE_NOTICE,
        cmd::ACTIVITY_QUEST_DATA_NOTICE,
        cmd::ACTIVITY_REGULAR_DATA_NOTICE,
        cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE,
    ] {
        assert!(
            reconn_mids.contains(&expected),
            "missing reconnect notice {expected:?}"
        );
    }

    drop(reconn);
    shutdown.cancel();
    task.await.unwrap();
}

pub(super) fn w3b_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("w3b_catalog");
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let base = batch6_catalog(root);
    drop(base);
    let src_dir = root.join("batch6_catalog").join("data");
    for entry in fs::read_dir(&src_dir).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), cat_dir.join("data").join(entry.file_name())).unwrap();
    }
    let write_json = |rel: &str, value: Value| {
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(cat_dir.join(rel), bytes).unwrap();
    };
    write_json(
        "data/BlessingTree.json",
        json!({
            "blessing_tree": {
                "datas": [
                    {
                        "i_d": 10_012,
                        "blessing_tree_info_i_d": 10_012,
                        "opening_time": "2026-11-01 00:00:00",
                        "closing_time": "2026-11-30 23:59:59"
                    }
                ]
            },
            "blessing_tree_info": {
                "datas": [{
                    "i_d": 10_012,
                    "blessing_tree_info_group_info": [
                        {"box_i_d": 11, "relate_box_i_d": 0, "item_i_d": 101, "item_count": 50, "reward_item_i_d": 102, "reward_item_count": 10},
                        {"box_i_d": 21, "relate_box_i_d": 11, "item_i_d": 101, "item_count": 100, "reward_item_i_d": 102, "reward_item_count": 25},
                        {"box_i_d": 31, "relate_box_i_d": 21, "item_i_d": 101, "item_count": 200, "reward_item_i_d": 102, "reward_item_count": 40}
                    ]
                }]
            }
        }),
    );
    write_json(
        "data/Explore.json",
        json!({
            "explore_area": {
                "datas": [
                    {
                        "i_d": 10_101,
                        "need_time": 600,
                        "need_player_level": 1,
                        "need_item": 104,
                        "need_item_count": 1,
                        "quick_need_item": 102,
                        "quick_need_item_count": 1,
                        "special_reward_item_i_d": 102,
                        "explore_area_item": [{"rewar_item_i_d": 101}]
                    },
                    {
                        "i_d": 10_102,
                        "need_time": 600,
                        "need_player_level": 1,
                        "quick_need_item": 102,
                        "quick_need_item_count": 1,
                        "special_reward_item_i_d": 102,
                        "explore_area_item": [{"rewar_item_i_d": 101}]
                    },
                    {
                        "i_d": 10_201,
                        "need_time": 600,
                        "need_player_level": 999,
                        "quick_need_item": 102,
                        "quick_need_item_count": 1,
                        "special_reward_item_i_d": 102,
                        "explore_area_item": [{"rewar_item_i_d": 101}]
                    }
                ]
            },
            "explore_activity": {
                "datas": [{
                    "i_d": 901,
                    "need_time": 14400,
                    "max_times": 2,
                    "quick_need_item": 102,
                    "quick_need_item_count": 1,
                    "special_reward_item_i_d": 102,
                    "explore_activity_item": [{"rewar_item_i_d": 101}]
                }]
            },
            "explore_interval": {
                "datas": [{
                    "i_d": 101,
                    "time": 14400,
                    "retention_time": 172800,
                    "need_item_i_d": 0,
                    "captain_count": 0,
                    "quick_need_item": 102,
                    "quick_need_item_count": 1
                }]
            }
        }),
    );
    write_json(
        "data/Pet.json",
        json!({
            "pet": {
                "datas": [{
                    "i_d": 200_001_001,
                    "monster_i_d": 1001,
                    "hp": 61,
                    "pow": 62,
                    "str": 63,
                    "int": 64,
                    "dex": 65,
                    "luc": 66,
                    "release_reward": [10_002]
                }]
            },
            "nature": {"datas": [{"i_d": 115}, {"i_d": 120}]},
            "completeness": {"datas": [{"i_d": 100_010}, {"i_d": 100_020}]},
            "release_reward": {
                "datas": [{
                    "i_d": 10_002,
                    "release_reward_item": [{"release_reward_i_d": 101, "release_reward_count": 200}]
                }]
            }
        }),
    );
    write_json(
        "data/GlobalConfig.json",
        json!({
            "config": {
                "datas": [
                    {"key": "MaxPublicChannelId", "values": ["10000"]},
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "BattleBagMaxCapacity", "values": ["100"]},
                    {"key": "Explore_ProcessIng_MaxCount", "values": ["1"]},
                    {"key": "PetBagOriginal", "values": ["100"]},
                    {"key": "BonfireTime", "values": ["10001:300"]},
                    {"key": "CampsiteDetectionRadius", "values": ["6"]}
                ]
            }
        }),
    );
    write_json(
        "data/Scene.json",
        json!({
            "scene": {
                "datas": [
                    {"i_d": 1, "scene_name": "World", "new_scene_type": 1},
                    {"i_d": 9999, "scene_name": "Garden"}
                ]
            }
        }),
    );
    write_json(
        "data/ScenesConfigAsset.json",
        json!({
            "Scenes": [
                {"ID": 1, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]},
                {"ID": 9999, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]}
            ]
        }),
    );
    write_json(
        "data/MoonSpot.json",
        json!({
            "moon_spot": {
                "datas": [{"i_d": 3501, "recycle_seconds": 1_209_600, "range_radius": 10.0}]
            }
        }),
    );
    write_json(
        "data/Character.json",
        json!({
            "character": {
                "datas": [
                    {"i_d": 101, "new_weapon_system_type": 7, "char_break_level": 20},
                    {"i_d": 102, "new_weapon_system_type": 7, "char_break_level": 20},
                    {
                        "i_d": 101_001,
                        "hair_i_d": 4_011_012,
                        "cloth_i_d": 4_011_013,
                        "hat_i_d": 0,
                        "orn_i_d": 0,
                        "char_break_level": 20,
                        "asset_full_name": "Hero/101001",
                        "spell_i_ds": [1_010_700],
                        "ex_spell_i_ds": [1_010_725]
                    },
                    {
                        "i_d": 301_004,
                        "hair_i_d": 4_301_004,
                        "cloth_i_d": 4_301_005,
                        "hat_i_d": 0,
                        "orn_i_d": 0,
                        "char_break_level": 20,
                        "asset_full_name": "Hero/301004",
                        "spell_i_ds": [3_010_400],
                        "ex_spell_i_ds": [3_010_425]
                    },
                    {
                        "i_d": 301_999,
                        "asset_full_name": "",
                        "spell_i_ds": []
                    }
                ]
            }
        }),
    );
    write_json(
        "data/Item.json",
        json!({
            "item": {
                "datas": [
                    {"i_d": 10, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 11, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 101, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 102, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 103, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 104, "new_item_tag": 1, "new_tab_type": 1, "max_num": 999_999},
                    {"i_d": 107, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 111, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 112, "new_item_tag": 0, "new_tab_type": 0, "max_num": 999_999},
                    {"i_d": 601, "new_item_tag": 2, "new_tab_type": 2},
                    {"i_d": 678, "new_item_tag": 2, "new_tab_type": 2},
                    {"i_d": 679, "new_item_tag": 3, "new_tab_type": 3},
                    {"i_d": 10_040, "new_item_tag": 5, "new_tab_type": 4, "quality": 3},
                    {"i_d": 54_000_001, "new_item_tag": 5, "new_tab_type": 4, "quality": 4},
                    {"i_d": 30_001, "new_item_tag": 9, "new_tab_type": 5},
                    {"i_d": 31_000, "new_item_tag": 9, "new_tab_type": 5},
                    {"i_d": 301_004, "new_item_tag": 7, "new_tab_type": 0, "quality": 4},
                    {"i_d": 301_999, "new_item_tag": 7, "new_tab_type": 0, "quality": 4},
                    {"i_d": 4_301_004, "new_item_tag": 21, "new_tab_type": 0, "quality": 3},
                    {"i_d": 4_301_005, "new_item_tag": 21, "new_tab_type": 0, "quality": 3}
                ]
            }
        }),
    );
    write_json(
        "data/Gacha.json",
        json!({
            "info": {
                "datas": [{
                    "i_d": 903_201,
                    "new_u_i_gacha_type": 3,
                    "new_show_type": 1,
                    "method1_i_d": 9200,
                    "consume_item1_i_d": 104,
                    "method1_count": 1,
                    "consume_item1_num": 1,
                    "max_times": 999,
                    "big_guarantee_pool_i_d": 9400
                }]
            },
            "pool": {
                "datas": [{"i_d": 9200, "items": [{"free_gacha_pool_i_d": 9400}]}]
            },
            "reward_pool": {
                "datas": [{
                    "i_d": 9400,
                    "items": [{"item_i_d": 301_999}, {"item_i_d": 301_004}]
                }]
            }
        }),
    );

    let mut files = BTreeMap::new();
    for entry in fs::read_dir(cat_dir.join("data")).unwrap() {
        let entry = entry.unwrap();
        let bytes = fs::read(entry.path()).unwrap();
        let rel = format!("data/{}", entry.file_name().to_string_lossy());
        files.insert(
            rel,
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    let manifest = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest), "m0_synthetic").unwrap())
}

#[tokio::test]
async fn w3b_f24_bless_tree_cutover_window_settlement_g4_and_reopen() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    // Nov 18, 2026 CN (inside [2026-11-01, 2026-11-30] window for 10012).
    let in_window_ms = 1_795_000_000_000_i64;
    let clock = Arc::new(TestClock(AtomicI64::new(in_window_ms)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    store
        .seed_test_bless_node(player, 10_012, 1, true)
        .await
        .unwrap();

    let catalog_path = dir.path().join("w3b_cat1");
    fs::create_dir_all(&catalog_path).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let catalog = w3b_catalog(&catalog_path);
        let clock = clock.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    host_clock: Some(clock),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap()
        }
    });

    let (mut client, ..) = boot_client(addr).await;

    // 1. Cutover: reading 10012 maps level=1 to root box_i_d=11 & records bless_tree receipt.
    let read_rsp: pb::BlessTreeRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::BLESS_TREE_REQ,
        cmd::BLESS_TREE_RSP,
        pb::BlessTreeReq { def_id: 10_012 },
    )
    .await;
    assert_eq!(read_rsp.status, OK);
    assert_eq!(read_rsp.tress.unwrap().tree_ids, vec![11]);
    assert_eq!(
        store
            .count_test_import_receipts(player, "bless_tree", 1)
            .await
            .unwrap(),
        1
    );

    // 2. G4 Rollback: drain Gold (101) to 0 -> unlocking box 21 (cost 100) fails cleanly & rolls back.
    {
        let cur_gold = store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap();
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(player, 101, 0, -cur_gold)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let fail_unlock: pb::BlessTreeUnlockRsp = client
        .rpc(
            cmd::BLESS_TREE_UNLOCK_REQ,
            cmd::BLESS_TREE_UNLOCK_RSP,
            pb::BlessTreeUnlockReq {
                def_id: 10_012,
                tree_id: 21,
            },
        )
        .await;
    assert_ne!(fail_unlock.status, OK);
    let read_after_fail: pb::BlessTreeRsp = client
        .rpc(
            cmd::BLESS_TREE_REQ,
            cmd::BLESS_TREE_RSP,
            pb::BlessTreeReq { def_id: 10_012 },
        )
        .await;
    assert_eq!(read_after_fail.tress.unwrap().tree_ids, vec![11]);

    // 3. Inside window unlock box 21 -> 2588 -> 2584 -> 1400; duplicate unlock rejected.
    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(player, 101, 0, 500).await.unwrap();
        tx.commit().await.unwrap();
    }
    clock.0.store(in_window_ms, Ordering::SeqCst);
    let s102_before = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    let ok_unlock: pb::BlessTreeUnlockRsp = send_expect(
        &mut client,
        cmd::BLESS_TREE_UNLOCK_REQ,
        cmd::BLESS_TREE_UNLOCK_RSP,
        pb::BlessTreeUnlockReq {
            def_id: 10_012,
            tree_id: 21,
        },
    )
    .await;
    assert_eq!(ok_unlock.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::BLESS_TREE_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap(),
        400
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 102)
            .await
            .unwrap(),
        s102_before + 25
    );

    let dup_unlock: pb::BlessTreeUnlockRsp = client
        .rpc(
            cmd::BLESS_TREE_UNLOCK_REQ,
            cmd::BLESS_TREE_UNLOCK_RSP,
            pb::BlessTreeUnlockReq {
                def_id: 10_012,
                tree_id: 21,
            },
        )
        .await;
    assert_ne!(dup_unlock.status, OK);

    // 4. Advance forward past closing_time -> unlocking box 31 fails cleanly without debiting Gold (G3 monotonic timeline).
    clock.0.store(1_800_000_000_000, Ordering::SeqCst);
    let expired_unlock: pb::BlessTreeUnlockRsp = send_expect(
        &mut client,
        cmd::BLESS_TREE_UNLOCK_REQ,
        cmd::BLESS_TREE_UNLOCK_RSP,
        pb::BlessTreeUnlockReq {
            def_id: 10_012,
            tree_id: 31,
        },
    )
    .await;
    assert_ne!(expired_unlock.status, OK);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap(),
        400
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();

    let db_path = dir.path().join("batch6.sqlite3");
    store.close().await;
    let reopened = SqliteStore::open(&db_path, 4).await.unwrap();
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let shutdown2 = CancellationToken::new();
    let task2 = tokio::spawn({
        let store = reopened.shared();
        let shutdown = shutdown2.clone();
        let mode = Mode {
            catalog: Some(w3b_catalog(&catalog_path)),
            credential: Some(credential()),
            host_clock: Some(clock),
            ..Default::default()
        };
        async move { run(listener2, &store, mode, shutdown).await.unwrap() }
    });
    let (mut client2, ..) = boot_client(addr2).await;
    let read_reopen: pb::BlessTreeRsp = rpc_after_boot_activity_notices(
        &mut client2,
        cmd::BLESS_TREE_REQ,
        cmd::BLESS_TREE_RSP,
        pb::BlessTreeReq { def_id: 10_012 },
    )
    .await;
    assert_eq!(read_reopen.tress.unwrap().tree_ids, vec![11, 21]);
    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
}

#[tokio::test]
async fn w3b_f25_f26_explore_ms_interval_and_pet_active_projection_g4() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use std::sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    };
    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn unix_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    let clock = Arc::new(TestClock(AtomicI64::new(1_764_115_200_000)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(player, 102, 0, 50).await.unwrap();
        tx.adjust_stackable(player, 104, 1, 1).await.unwrap();
        let now = 1_764_115_200;
        let effects =
            [(5_013_001, 2, now), (5_013_002, 3, now + 600)].map(|(buff_id, group, ends_at)| {
                lh_domain::food::FoodEffect {
                    buff_id,
                    group,
                    ends_at,
                }
            });
        lh_application::handlers::life_and_crafting::LifeRepository::save_food_effects(
            &mut tx, player, &effects, now,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let cat1 = dir.path().join("w3b_f25_cat1");
    fs::create_dir_all(&cat1).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let catalog = w3b_catalog(&cat1);
        let clock = clock.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    host_clock: Some(clock),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap()
        }
    });

    let (mut client, _, data, ..) = boot_client(addr).await;
    let running: Vec<_> = data
        .player_buffs
        .iter()
        .flat_map(|buffs| &buffs.buff_lst)
        .map(|buff| (buff.buff_id, buff.end_time))
        .collect();
    assert_eq!(
        running,
        [(5_013_002, 1_764_115_800)],
        "ended effects stay out"
    );

    // F25: need_player_level (10201 requires lv 999) rejected; 10101 uses need_item 104 non-consumingly + ms timestamps.
    let bad_lv: pb::ExploreRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::EXPLORE_REQ,
        cmd::EXPLORE_RSP,
        pb::ExploreReq {
            explore_id: 10_201,
            is_activity: false,
        },
    )
    .await;
    assert_ne!(bad_lv.status, OK);

    let ticket_before = store
        .read_test_stackable_balance(player, 104)
        .await
        .unwrap();
    let start_101: pb::ExploreRsp = client
        .rpc(
            cmd::EXPLORE_REQ,
            cmd::EXPLORE_RSP,
            pb::ExploreReq {
                explore_id: 10_101,
                is_activity: false,
            },
        )
        .await;
    assert_eq!(start_101.status, OK);
    assert_eq!(start_101.explore.unwrap().start_time, 1_764_115_200_000);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 104)
            .await
            .unwrap(),
        ticket_before
    );

    // Concurrent cap Explore_ProcessIng_MaxCount = 1 blocks 10102 while 10101 is running.
    let cap_blk: pb::ExploreRsp = client
        .rpc(
            cmd::EXPLORE_REQ,
            cmd::EXPLORE_RSP,
            pb::ExploreReq {
                explore_id: 10_102,
                is_activity: false,
            },
        )
        .await;
    assert_ne!(cap_blk.status, OK);

    // An open rift keeps the expedition below from finding another one by chance.
    save_found_rift(&store, player, 1_764_115_200_000).await;
    // QuickFinish -> Reward -> CollectReward -> duplicate CollectReward rejected.
    let qf: pb::ExploreQuickFinishRsp = client
        .rpc(
            cmd::EXPLORE_QUICK_FINISH_REQ,
            cmd::EXPLORE_QUICK_FINISH_RSP,
            pb::ExploreQuickFinishReq {
                explore_id: 10_101,
                is_activity: false,
            },
        )
        .await;
    assert_eq!(qf.status, OK);
    client.pack_notice().await;

    let rew: pb::ExploreRewardRsp = client
        .rpc(
            cmd::EXPLORE_REWARD_REQ,
            cmd::EXPLORE_REWARD_RSP,
            pb::ExploreRewardReq {
                explore_id: 10_101,
                is_activity: false,
            },
        )
        .await;
    assert_eq!((rew.status, rew.explore.unwrap().times), (OK, 1));
    client.pack_notice().await;

    let col: pb::ExploreCollectRewardRsp = client
        .rpc(
            cmd::EXPLORE_COLLECT_REWARD_REQ,
            cmd::EXPLORE_COLLECT_REWARD_RSP,
            pb::ExploreCollectRewardReq {
                explore_id: 10_101,
                is_activity: false,
            },
        )
        .await;
    assert_eq!(col.status, OK);
    client.pack_notice().await;

    // The page shows a found rift for 48 hours, then a rift can neither be seen nor opened.
    let now_ms = 1_764_115_200_000;
    let rift_page = async |client: &mut Client| -> pb::SelfIntervalInitRsp {
        client
            .rpc(
                cmd::SELF_INTERVAL_INIT_REQ,
                cmd::SELF_INTERVAL_INIT_RSP,
                pb::SelfIntervalInitReq {},
            )
            .await
    };
    save_found_rift(&store, player, now_ms - 172_800_000).await;
    let closed = rift_page(&mut client).await;
    assert_eq!((closed.interval_id, closed.end_time), (0, 0));
    let refused: pb::IntervalStartRsp = client
        .rpc(
            cmd::INTERVAL_START_REQ,
            cmd::INTERVAL_START_RSP,
            pb::IntervalStartReq {},
        )
        .await;
    assert_ne!(refused.status, OK);
    save_found_rift(&store, player, now_ms - 1_000).await;
    let found = rift_page(&mut client).await;
    assert_eq!(
        (found.is_start, found.interval_id, found.end_time),
        (false, 101, now_ms - 1_000),
        "the client adds the 48 hours itself"
    );

    // Interval uses ms finish_time and completes cleanly.
    let iv_start: pb::IntervalStartRsp = client
        .rpc(
            cmd::INTERVAL_START_REQ,
            cmd::INTERVAL_START_RSP,
            pb::IntervalStartReq {},
        )
        .await;
    assert_eq!(iv_start.status, OK);
    assert_eq!(iv_start.finish_time, 1_764_115_200_000 + 14_400_000);
    let opened = rift_page(&mut client).await;
    let info = opened.interval.unwrap();
    assert!(opened.is_start);
    assert_eq!(
        (info.interval_id, info.finish_time),
        (101, iv_start.finish_time)
    );
    assert_eq!(info.member.len(), 1);
    assert_eq!(
        (info.member[0].player_id, info.member[0].is_reward),
        (42, false)
    );
    let iv_quick: pb::IntervalQuickRsp = client
        .rpc(
            cmd::INTERVAL_QUICK_REQ,
            cmd::INTERVAL_QUICK_RSP,
            pb::IntervalQuickReq {},
        )
        .await;
    assert_eq!(iv_quick.status, OK);
    client.pack_notice().await;
    let iv_rew: pb::IntervalRewardRsp = client
        .rpc(
            cmd::INTERVAL_REWARD_REQ,
            cmd::INTERVAL_REWARD_RSP,
            pb::IntervalRewardReq {
                friend_id: 0,
                interval_param: String::new(),
            },
        )
        .await;
    assert_eq!(iv_rew.status, OK);
    client.pack_notice().await;
    let done = rift_page(&mut client).await;
    assert_eq!(
        (done.is_start, done.interval_id, done.interval),
        (false, 0, None)
    );

    // F26: Capture pet -> catalog nature/completeness/6-stat integrity -> activate -> boot 1006/1016/1400 -> clear -> decompose.
    let cap: pb::PetCaptureRsp = client
        .rpc(
            cmd::PET_CAPTURE_REQ,
            cmd::PET_CAPTURE_RSP,
            pb::PetCaptureReq {
                monster_id: 1001,
                hp: 10,
                max_hp: 50,
                catcher_id: 200_100_007,
                catch_area_id: 1,
            },
        )
        .await;
    assert_eq!((cap.status, cap.success), (OK, true));
    client.pack_notice().await;
    let pet_wire = match cap.items[0]
        .main_item
        .as_ref()
        .unwrap()
        .item
        .as_ref()
        .unwrap()
    {
        pb::item_info::Item::Pet(p) => p.clone(),
        other => panic!("expected Pet, got {other:?}"),
    };
    assert!([115, 120].contains(&pet_wire.nature_id));
    assert!([100_010, 100_020].contains(&pet_wire.integrity_id));
    assert_eq!(pet_wire.integrity.len(), 6);
    assert_eq!(pet_wire.integrity[0].value, 61);

    let act: pb::ChangePetRsp = client
        .rpc(
            cmd::CHANGE_PET_REQ,
            cmd::CHANGE_PET_RSP,
            pb::ChangePetReq {
                pet_instance_id: pet_wire.instance_id,
            },
        )
        .await;
    assert_eq!(
        (act.status, act.pet_instance_id),
        (OK, pet_wire.instance_id)
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();

    // Relog verifies 1006.pet_instance_id (#44), 1016.players[0].pet_item_id, and 1400 Item::Pet.
    let db_path = dir.path().join("batch6.sqlite3");
    store.close().await;
    let reopened = SqliteStore::open(&db_path, 4).await.unwrap();
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let shutdown2 = CancellationToken::new();
    let task2 = tokio::spawn({
        let store = reopened.shared();
        let shutdown = shutdown2.clone();
        let mode = Mode {
            catalog: Some(w3b_catalog(&cat1)),
            credential: Some(credential()),
            host_clock: Some(clock),
            ..Default::default()
        };
        async move { run(listener2, &store, mode, shutdown).await.unwrap() }
    });
    let (mut c2, _login, main_data, packs, scene) = boot_client(addr2).await;
    assert_eq!(main_data.pet_instance_id, pet_wire.instance_id);
    assert_eq!(scene.players[0].pet_item_id, 200_001_001);
    assert!(packs.iter().flat_map(|p| &p.items).any(|d| matches!(
        d.main_item.as_ref().and_then(|m| m.item.as_ref()),
        Some(pb::item_info::Item::Pet(p)) if p.instance_id == pet_wire.instance_id
    )));

    // Clear active pet with 0 -> decompose returns release_reward (101 x 200).
    let clr: pb::ChangePetRsp = rpc_after_boot_activity_notices(
        &mut c2,
        cmd::CHANGE_PET_REQ,
        cmd::CHANGE_PET_RSP,
        pb::ChangePetReq { pet_instance_id: 0 },
    )
    .await;
    assert_eq!((clr.status, clr.pet_instance_id), (OK, 0));
    let dec: pb::PetDecomposeRsp = c2
        .rpc(
            cmd::PET_DECOMPOSE_REQ,
            cmd::PET_DECOMPOSE_RSP,
            pb::PetDecomposeReq {
                pet_instance_ids: vec![pet_wire.instance_id],
            },
        )
        .await;
    assert_eq!(dec.status, OK);
    client_drain_pack(&mut c2).await;
    drop(c2);
    shutdown2.cancel();
    task2.await.unwrap();
}

async fn client_drain_pack(client: &mut Client) {
    let f = client.next().await;
    assert_eq!(f.msg_id(), cmd::PACK_NOTICE);
}

#[tokio::test]
async fn w3b_f27_gacha_new_character_presets_fashions_and_1418_projection() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(player, 104, 1, 10).await.unwrap();
        tx.commit().await.unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let catalog = w3b_catalog(dir.path());
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap()
        }
    });
    let (mut client, ..) = boot_client(addr).await;

    // 1. Gacha draw grants 301004 (skipping stub 301999) with 3 outfit presets, 3 equipment presets,
    // max_level == 20, appearance, skills, and PackNotice emits Item::Outfit BEFORE Item::Character.
    let gacha: pb::GachaRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 903_201,
            is_single: true,
        },
    )
    .await;
    assert_eq!(gacha.status, OK);
    let ch = match gacha.items[0]
        .main_item
        .as_ref()
        .unwrap()
        .item
        .as_ref()
        .unwrap()
    {
        pb::item_info::Item::Character(c) => c,
        other => panic!("expected Character, got {other:?}"),
    };
    assert_eq!(ch.character_id, 301_004);
    assert_eq!(ch.max_level, 20);
    assert_eq!(ch.outfit_presets.len(), 3);
    assert_eq!(ch.equipment_presets.len(), 3);
    assert!(ch.character_appearance.is_some());
    assert_eq!(
        ch.character_skill_list
            .iter()
            .map(|s| s.skill_id)
            .collect::<Vec<_>>(),
        vec![3_010_400, 3_010_425]
    );

    let pack = client.pack_notice().await;
    let outfit_pos = pack
        .items
        .iter()
        .position(|d| {
            matches!(
                d.main_item.as_ref().and_then(|m| m.item.as_ref()),
                Some(pb::item_info::Item::Outfit(_))
            )
        })
        .expect("missing Item::Outfit in PackNotice");
    let char_pos = pack
        .items
        .iter()
        .position(|d| {
            matches!(
                d.main_item.as_ref().and_then(|m| m.item.as_ref()),
                Some(pb::item_info::Item::Character(_))
            )
        })
        .expect("missing Item::Character in PackNotice");
    assert!(
        outfit_pos < char_pos,
        "default fashions must precede Character"
    );

    // 2. Equip preset switch (1418) keeps full outfits (3), appearance & achieve claims intact.
    let equip_rsp: pb::CharacterEquipUpdateRsp = client
        .rpc(
            cmd::CHARACTER_EQUIP_UPDATE_REQ,
            cmd::CHARACTER_EQUIP_UPDATE_RSP,
            pb::CharacterEquipUpdateReq {
                char_id: 301_004,
                equipment_preset: Some(pb::EquipmentPreset {
                    preset_index: 1,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(equip_rsp.status, OK);
    assert_eq!(equip_rsp.character[0].outfit_presets.len(), 3);
    assert_eq!(equip_rsp.character[0].equipment_presets.len(), 3);
    let changed = &equip_rsp.character[0].equipment_presets[0];
    assert_eq!(changed.preset_index, 1);
    assert_eq!(changed.armors.len(), 4);
    assert!(changed.armors.iter().all(|a| a.armor_id == 0));
    assert!(equip_rsp.character[0].character_appearance.is_some());

    // 3. Put 301004 into team and check 1016.char_break_lv == max_level (20).
    let team_rsp: pb::UpdateTeamRsp = client
        .rpc(
            cmd::UPDATE_TEAM_REQ,
            cmd::UPDATE_TEAM_RSP,
            pb::UpdateTeamReq {
                char1: 301_004,
                char2: 101,
                char3: 0,
            },
        )
        .await;
    assert_eq!(team_rsp.status, OK);
    let world_enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(world_enter.status, OK);
    let sd: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let leader = sd.data.unwrap().players[0]
        .team
        .as_ref()
        .unwrap()
        .char1
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!((leader.char_id, leader.char_break_lv), (301_004, 20));

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn w3b_f28_f45_campfire_moonspot_scene_projection_and_negative_static_chairs() {
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let catalog = w3b_catalog(dir.path());
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap()
        }
    });
    let (mut client, _, _main_data, _, boot_scene) = boot_client(addr).await;
    assert_eq!(boot_scene.scene_id, 9999);

    // 1. F28: Place CampFire in 9999 -> too-close reject -> MoonSpot Place/Move -> return parity.
    let cf_ok: pb::PlaceCampFireRsp = rpc_after_boot_activity_notices(
        &mut client,
        cmd::PLACE_CAMP_FIRE_REQ,
        cmd::PLACE_CAMP_FIRE_RSP,
        pb::PlaceCampFireReq {
            pos: Some(pb::Vector3 {
                x: 100,
                y: 0,
                z: 100,
                decimal_places: 2,
            }),
            rot: Some(pb::Vector3::default()),
            action_id: 10_001,
        },
    )
    .await;
    assert_eq!(cf_ok.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PLACE_CAMP_FIRE_NOTICE);
    let cf_id = cf_ok.camp_fire.unwrap().id;

    let cf_cap: pb::PlaceCampFireRsp = client
        .rpc(
            cmd::PLACE_CAMP_FIRE_REQ,
            cmd::PLACE_CAMP_FIRE_RSP,
            pb::PlaceCampFireReq {
                pos: Some(pb::Vector3 {
                    x: 150,
                    y: 0,
                    z: 100,
                    decimal_places: 2,
                }),
                rot: Some(pb::Vector3::default()),
                action_id: 10_001,
            },
        )
        .await;
    assert_ne!(cf_cap.status, OK);

    let ms_place: pb::PlaceMoonSpotRsp = client
        .rpc(
            cmd::PLACE_MOON_SPOT_REQ,
            cmd::PLACE_MOON_SPOT_RSP,
            pb::PlaceMoonSpotReq {
                operate: pb::MoonSpotOperateType::OperateTypePlace as i32,
                data: Some(pb::MoonSpotData {
                    id: 3501,
                    instance_id: 1,
                    pos: Some(pb::Vector3 {
                        x: 500,
                        y: 100,
                        z: 200,
                        decimal_places: 2,
                    }),
                    rot: Some(pb::Vector3::default()),
                    create_time: 0,
                }),
            },
        )
        .await;
    assert_eq!(ms_place.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PLACE_MOON_SPOT_NOTICE);

    // 2. F45: Sit on negative int64 static chair + place character on negative static chair in 9999.
    let sit_neg: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: -101,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(sit_neg.status, OK);
    let stand_neg: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: -101,
                seat_id: 0,
                is_sit: false,
            },
        )
        .await;
    assert_eq!(stand_neg.status, OK);

    let place_neg: pb::GardenPlaceCharacterRsp = client
        .rpc(
            cmd::GARDEN_PLACE_CHARACTER_REQ,
            cmd::GARDEN_PLACE_CHARACTER_RSP,
            pb::GardenPlaceCharacterReq {
                character_id: 101,
                furniture_id: -202,
                seat_id: 0,
                is_remove: false,
            },
        )
        .await;
    assert_eq!(place_neg.status, OK);
    let place_notice: pb::GardenPlaceCharacterNotice =
        client.next().await.decode_message().unwrap();
    assert_eq!(place_notice.character.as_ref().unwrap().furniture_id, -202);
    assert!(
        place_notice
            .character
            .as_ref()
            .unwrap()
            .outfit_preset
            .is_some()
    );

    // Leave 9999 -> CampFire removed; Return 9999 -> MoonSpot + placedCharacter on -202 preserved, CampFire gone.
    let go_world: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(go_world.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let back_9999: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(back_9999.status, OK);
    let sd9999: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let d9999 = sd9999.data.unwrap();
    assert!(d9999.camp_fires.iter().all(|c| c.id != cf_id));
    assert_eq!(d9999.moon_spots.len(), 1);
    assert_eq!(d9999.moon_spots[0].pos.unwrap().x, 500);
    assert_eq!(d9999.placed_characters.len(), 1);
    assert_eq!(d9999.placed_characters[0].furniture_id, -202);

    // Move and remove MoonSpot cleanly.
    let ms_move: pb::PlaceMoonSpotRsp = client
        .rpc(
            cmd::PLACE_MOON_SPOT_REQ,
            cmd::PLACE_MOON_SPOT_RSP,
            pb::PlaceMoonSpotReq {
                operate: pb::MoonSpotOperateType::OperateTypeMove as i32,
                data: Some(pb::MoonSpotData {
                    id: 3501,
                    instance_id: 1,
                    pos: Some(pb::Vector3 {
                        x: 750,
                        y: 100,
                        z: 200,
                        decimal_places: 2,
                    }),
                    rot: Some(pb::Vector3::default()),
                    create_time: 0,
                }),
            },
        )
        .await;
    assert_eq!(ms_move.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PLACE_MOON_SPOT_NOTICE);
    let ms_rm: pb::PlaceMoonSpotRsp = client
        .rpc(
            cmd::PLACE_MOON_SPOT_REQ,
            cmd::PLACE_MOON_SPOT_RSP,
            pb::PlaceMoonSpotReq {
                operate: pb::MoonSpotOperateType::OperateTypeRemove as i32,
                data: Some(pb::MoonSpotData {
                    id: 3501,
                    instance_id: 1,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(ms_rm.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PLACE_MOON_SPOT_NOTICE);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}
