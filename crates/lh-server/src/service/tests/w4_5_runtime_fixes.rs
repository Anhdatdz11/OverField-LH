use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5, spawn_server},
    w4_3::build_w4_3_test_catalog,
    w4_multiplayer::join_local,
    *,
};
use crate::service::{
    multiplayer::normalize_photo_upload_time_secs,
    world9999_channels::{FURNITURE_BUDGET_BYTES, World9999ChannelRegistry},
};
use lh_application::{
    handlers::{
        character_and_equipment::CharacterEquipmentRepository,
        fashion_and_appearance::FashionDyeSchemeRow, item_ops::grant_items,
    },
    ports::{Repository, UnitOfWork},
    state::Equipment,
};
use lh_domain::{fashion::DyeColor, scene::SceneRoom};
use prost::Message;
use serde_json::json;
use std::collections::BTreeSet;
use tokio::time::Duration;

async fn drain_w45(client: &mut Client) -> Vec<Frame> {
    let mut frames = Vec::new();
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(60), client.socket.next()).await
    {
        client.response_sequence += 1;
        assert_eq!(frame.head.seq_id, client.response_sequence);
        frames.push(frame);
    }
    frames
}

async fn boot_w45(address: std::net::SocketAddr, uid: &str, token: &str) -> Client {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
    };
    let v: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: uid.into(),
                login_token: token.into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(v.status, OK);
    let l: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(l.status, OK);
    let m: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!(m.status, OK);
    let _ = client.boot_notices().await;
    let _ = drain_w45(&mut client).await;
    client
}

fn build_w4_5_21108_catalog(dir: &std::path::Path, name: &str) -> VerifiedCatalog {
    let mut monsters = Vec::new();
    for i in 1..=4_u32 {
        monsters.push(json!({"Index": i, "UnitID": 1104}));
    }
    build_exploration_test_catalog(
        dir,
        name,
        vec![
            (
                "data/GlobalConfig.json",
                json!({
                    "config": {
                        "datas": [
                            {"key": "Init_Character_IDs", "values": ["101"]},
                            {"key": "MaxPublicChannelId", "values": ["10000"]}
                        ]
                    }
                }),
            ),
            (
                "data/Scene.json",
                json!({
                    "scene": {
                        "datas": [
                            {"i_d": 9999, "scene_name": "Home", "new_scene_type": 2},
                            {"i_d": 20008, "scene_name": "Dungeon21108", "new_scene_type": 4}
                        ]
                    }
                }),
            ),
            (
                "data/Monster.json",
                json!({
                    "monster_character_data": {
                        "datas": [
                            {"i_d": 1104, "new_tag": 1},
                            {"i_d": 1106, "new_tag": 1},
                            {"i_d": 1107, "new_tag": 3},
                            {"i_d": 1108, "new_tag": 2}
                        ]
                    }
                }),
            ),
            (
                "data/Dungeon.json",
                json!({
                    "dungeon": {
                        "datas": [{
                            "i_d": 21108,
                            "world_i_d": 2,
                            "scene_i_d": 20008,
                            "new_mission_type": 5,
                            "reward_i_d": 3_020_841,
                            "star_reward_i_d": 201,
                            "task_finish_reward_i_d": 201,
                            "fight_time": -1
                        }]
                    }
                }),
            ),
            (
                "data/Achieve.json",
                json!({
                    "achieve": {
                        "datas": [
                            {"i_d": 20_102_081, "new_achieve_condition": 41, "new_function_of_achievement": 2, "param": [21108, 3], "count_param": 1},
                            {"i_d": 20_102_082, "new_achieve_condition": 167, "new_function_of_achievement": 2, "param": [21108, 1], "count_param": 4},
                            {"i_d": 20_102_083, "new_achieve_condition": 42, "new_function_of_achievement": 2, "param": [21108, 1104], "count_param": 4},
                            {"i_d": 20_102_084, "new_achieve_condition": 34, "new_function_of_achievement": 2, "param": [21108], "count_param": 4}
                        ]
                    }
                }),
            ),
            (
                "data/TreasureBox.json",
                json!({
                    "treasure_box": {
                        "datas": [
                            {"i_d": 221_108_101, "relate_i_d": 221_108_101, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1},
                            {"i_d": 221_108_201, "relate_i_d": 221_108_201, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1},
                            {"i_d": 221_108_202, "relate_i_d": 221_108_202, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1},
                            {"i_d": 221_108_203, "relate_i_d": 221_108_203, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1},
                            {"i_d": 22_110_802, "relate_i_d": 22_110_802, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 4}
                        ]
                    }
                }),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {
                        "datas": [
                            {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]},
                            {"i_d": 3_020_841, "reward_pool_group": [{"reward_pool_group_i_d": 201}]}
                        ]
                    },
                    "reward_item_pool": {
                        "datas": [
                            {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 60, "item_max_count": 60, "min_level_limit": 1, "max_level_limit": 100}]}
                        ]
                    }
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({
                    "Scenes": [
                        {"ID": 9999, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]}
                    ],
                    "Dungeons": [
                        {
                            "ID": 21108,
                            "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}],
                            "CollectionTreasureInfos": [
                                {"Index": 0, "ID": 221_108_101},
                                {"Index": 1, "ID": 221_108_201},
                                {"Index": 2, "ID": 221_108_202},
                                {"Index": 3, "ID": 221_108_203},
                                {"Index": 5, "ID": 22_110_802}
                            ],
                            "CoinInfos": [
                                {"Index": 0, "ID": 200_801},
                                {"Index": 1, "ID": 200_802},
                                {"Index": 2, "ID": 200_803},
                                {"Index": 3, "ID": 200_804}
                            ],
                            "MonsterInfos": monsters
                        }
                    ]
                }),
            ),
        ],
    )
}

#[tokio::test]
async fn w4_5_item1_dungeon_21108_boss_kill_index_zero_collision_and_retry() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_5_21108_catalog(dir.path(), "w4_5_21108");
    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let mut client = boot_w45(address, "canonical-42", "synthetic-fixture-token").await;

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 21108,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let op_start: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(op_start.status, OK);

    // Exact Audit-W44 sequence: 1106 (tag 1, index 0), 1108 (tag 2, index 0), 1106 (index 0)
    // before boss 1107 (tag 3, index 0). Boss MUST still advance achieve 20102081 ([21108, 3] x1)!
    for monster_id in [1106_u32, 1108, 1106] {
        let rsp: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id,
                    monster_index: 0,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
    }

    let (boss_pkt, boss_seq) = client.counters.next(cmd::MONSTER_DEAD_REQ);
    let boss_req = pb::MonsterDeadReq {
        monster_id: 1107,
        monster_index: 0,
    };
    client
        .socket
        .send(Frame::message(
            cmd::MONSTER_DEAD_REQ,
            boss_pkt,
            boss_seq,
            &boss_req,
        ))
        .await
        .unwrap();
    let boss_rsp_frame = client.next().await;
    assert_eq!(boss_rsp_frame.msg_id(), cmd::MONSTER_DEAD_RSP);
    let boss_rsp: pb::MonsterDeadRsp = boss_rsp_frame.decode_message().unwrap();
    assert_eq!(boss_rsp.status, OK);
    let boss_notices = drain_w45(&mut client).await;
    let mut boss_achieves = Vec::new();
    for frame in boss_notices {
        if frame.msg_id() == cmd::ACHIEVE_NOTICE {
            let notice: pb::AchieveNotice = frame.decode_message().unwrap();
            boss_achieves.extend(notice.achieves);
        }
    }
    assert!(
        boss_achieves
            .iter()
            .any(|a| a.achieve_id == 20_102_081 && a.count == 1),
        "1107 tag-3 boss with index 0 must advance 20102081 even after 1106 index 0: {boss_achieves:?}"
    );

    // Retry same boss packet MUST replay cached response without incrementing 20102081 past 1.
    client
        .socket
        .send(Frame::message(
            cmd::MONSTER_DEAD_REQ,
            boss_pkt,
            boss_seq,
            &boss_req,
        ))
        .await
        .unwrap();
    let retry_frame = client.next().await;
    assert_eq!(retry_frame.msg_id(), cmd::MONSTER_DEAD_RSP);
    assert_eq!(
        retry_frame.decode_message::<pb::MonsterDeadRsp>().unwrap(),
        boss_rsp
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(50), client.socket.next())
            .await
            .is_err(),
        "retry must not emit duplicate achieve notice"
    );

    // Static MonsterInfos indices 1..=4 (1104) + duplicate index 1 guard.
    for idx in 1..=4_u32 {
        let rsp: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1104,
                    monster_index: idx,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
        let _ = drain_w45(&mut client).await;
    }
    let dup_static: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 1104,
                monster_index: 1,
            },
        )
        .await;
    assert_eq!(dup_static.status, OK);
    assert!(drain_w45(&mut client).await.is_empty());

    // 4 chests (0..=3) + 1 secret box (5) + 4 coins (0..=3).
    for idx in [0_u32, 1, 2, 3, 5] {
        let op: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 1,
                    box_type: 0,
                    treasure_box_index: idx,
                },
            )
            .await;
        assert_eq!(op.status, OK);
        let _ = drain_w45(&mut client).await;
    }
    for idx in 0..=3_u32 {
        let coin: pb::CollectCoinRsp = client
            .rpc(
                cmd::COLLECT_COIN_REQ,
                cmd::COLLECT_COIN_RSP,
                pb::CollectCoinReq { coin_index: idx },
            )
            .await;
        assert_eq!(coin.status, OK);
        let _ = drain_w45(&mut client).await;
    }

    let fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin.status, OK);
    let dd = fin.dungeon_data.unwrap();
    assert!(dd.is_open_secret_box);
    assert!(
        dd.all_task_finished,
        "21108 must set all_task_finished=true"
    );
    let _ = drain_w45(&mut client).await;

    let task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 21108 },
        )
        .await;
    assert_eq!(task_rw.status, OK);
    let _ = drain_w45(&mut client).await;

    let replay_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 21108 },
        )
        .await;
    assert_ne!(replay_rw.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn w4_5_item1_pinned_cn_catalog_all_111_type41_dungeons() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let raw_catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    let mut type41_dungeons = BTreeSet::new();
    let mut tag3_count = 0_usize;
    let mut tag2_count = 0_usize;
    let mut static_index_zero = 0_usize;
    for a in raw_catalog.rows("Achieve", "achieve") {
        if a["new_achieve_condition"] == 41
            && let Some(param) = a["param"].as_array()
            && let (Some(did), Some(tag)) = (
                param.first().and_then(|v| v.as_u64()),
                param.get(1).and_then(|v| v.as_u64()),
            )
        {
            type41_dungeons.insert(did as u32);
            if tag == 3 {
                tag3_count += 1;
            } else if tag == 2 {
                tag2_count += 1;
            }
        }
    }
    assert_eq!(type41_dungeons.len(), 111);
    assert_eq!((tag3_count, tag2_count), (111, 1)); // 112 Achieve condition-41 rows (dungeon 11107 has 2 tag-3 achieves) across 111 unique dungeons
    let scenes_asset: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("data/ScenesConfigAsset.json")).unwrap())
            .unwrap();
    let dungeons_arr = scenes_asset["Dungeons"].as_array().unwrap();
    for did in &type41_dungeons {
        assert!(
            raw_catalog.dungeon_row(*did).is_some(),
            "missing dungeon {did}"
        );
        if let Some(asset) = dungeons_arr
            .iter()
            .find(|d| d["ID"].as_u64() == Some(u64::from(*did)))
            && let Some(monsters) = asset.get("MonsterInfos").and_then(|v| v.as_array())
            && monsters
                .iter()
                .any(|m| m["Index"].as_u64().unwrap_or(0) == 0)
        {
            static_index_zero += 1;
        }
    }
    assert_eq!(
        static_index_zero, 0,
        "static MonsterInfos never uses Index 0"
    );

    // Live TCP verification of 21108 against pinned CN catalog reproducing exact Audit-W44 sequence.
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("cn_21108.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(raw_catalog.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    lh_application::canonical::seed_profile(
        &store,
        &raw_catalog,
        &mut lh_application::ports::OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PlayerId(42),
            name: "Pinned21108".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let (address, shutdown, task) =
        spawn_server(&store, VerifiedCatalog(raw_catalog), credential()).await;
    let mut client = boot_w45(address, "canonical-42", "synthetic-fixture-token").await;

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 21108,
                char1: 101_001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let _ = drain_w45(&mut client).await;
    let op_start: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(op_start.status, OK);
    let _ = drain_w45(&mut client).await;

    for (monster_id, monster_index) in [
        (1106_u32, 0_u32),
        (1108, 0),
        (1106, 0),
        (1104, 1),
        (1104, 3),
        (1104, 4),
        (1104, 2),
        (1106, 0),
        (1107, 0),
    ] {
        let rsp: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id,
                    monster_index,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
        let _ = drain_w45(&mut client).await;
    }

    for idx in [0_u32, 1, 2, 3, 5] {
        let op: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 1,
                    box_type: 0,
                    treasure_box_index: idx,
                },
            )
            .await;
        assert_eq!(op.status, OK, "21108 chest {idx}");
        let _ = drain_w45(&mut client).await;
    }
    for idx in 0..=3_u32 {
        let coin: pb::CollectCoinRsp = client
            .rpc(
                cmd::COLLECT_COIN_REQ,
                cmd::COLLECT_COIN_RSP,
                pb::CollectCoinReq { coin_index: idx },
            )
            .await;
        assert_eq!(coin.status, OK);
        let _ = drain_w45(&mut client).await;
    }

    let fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin.status, OK);
    let dd = fin.dungeon_data.unwrap();
    assert!(dd.is_open_secret_box);
    assert!(
        dd.all_task_finished,
        "pinned 21108 must satisfy all 4 achieves including 20102081"
    );
    let _ = drain_w45(&mut client).await;

    let rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 21108 },
        )
        .await;
    assert_eq!(rw.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w4_5_item2_photowall_seconds_legacy_ms_outfit_snapshot_and_2561_copy() {
    // 1. Pure normalization bounds matching native DateTime.Add(val * 1000) limit (+/- 315_537_897_599_999 ms).
    const MAX_DOTNET_MS: i64 = 315_537_897_599_999;
    let legacy_ms = 1_797_557_666_930_i64;
    let sec = normalize_photo_upload_time_secs(legacy_ms);
    assert_eq!(sec, 1_797_557_666);
    assert_eq!(
        normalize_photo_upload_time_secs(sec),
        sec,
        "must never double-divide seconds"
    );
    assert!(sec * 1000 <= MAX_DOTNET_MS);

    let dir = tempfile::tempdir().unwrap();
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w4_5_photo_cat",
        vec![
            (
                "data/GlobalConfig.json",
                json!({
                    "config": {
                        "datas": [
                            {"key": "Init_Character_IDs", "values": ["101"]},
                            {"key": "MaxPublicChannelId", "values": ["10000"]},
                            {"key": "Fashion_ColoringPlan_Count", "values": ["5"]},
                            {"key": "PhotoWall_CopyDye_Currency", "values": ["102", "50"]}
                        ]
                    }
                }),
            ),
            (
                "data/Scene.json",
                json!({
                    "scene": {
                        "datas": [
                            {"i_d": 9999, "scene_name": "Home", "new_scene_type": 2}
                        ]
                    }
                }),
            ),
            (
                "data/Item.json",
                json!({
                    "item": {
                        "datas": [
                            {"i_d": 102, "new_bag_item_tag": 9},
                            {"i_d": 601, "new_bag_item_tag": 2},
                            {"i_d": 5030, "new_bag_item_tag": 33},
                            {"i_d": 8001, "new_bag_item_tag": 7},
                            {"i_d": 8002, "new_bag_item_tag": 7}
                        ]
                    }
                }),
            ),
            (
                "data/Fashion.json",
                json!({"fashion_info": {"datas": [{"i_d": 8001}, {"i_d": 8002}]}}),
            ),
            (
                "data/Weapon.json",
                json!({
                    "weapon": {"datas": [{"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1}]},
                    "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [
                        {"min_level": 1, "max_level": 100, "min_attack": 10, "max_attack": 100, "min_damage_balance": 0.5, "max_damage_balance": 1.0, "min_critical_ratio": 0.05, "max_critical_ratio": 0.25}
                    ]}]},
                    "weapon_strengthen": {"datas": []},
                    "weapon_disassemble": {"datas": []}
                }),
            ),
            (
                "data/Character.json",
                json!({
                    "character": {"datas": [{"i_d": 101, "new_weapon_system_type": 7, "cloth_i_d": 8001}]},
                    "level": {"datas": []},
                    "level_rule": {"datas": []},
                    "character_star": {"datas": []},
                    "character_achieve": {"datas": []},
                    "character_achieve_reward": {"datas": []}
                }),
            ),
        ],
    );
    let store = SqliteStore::open(&dir.path().join("w4_5_photo.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    for (uid, id) in [
        ("alice_p2", 601_u32),
        ("bob_p2", 602_u32),
        ("charlie_p2", 603_u32),
    ] {
        lh_application::canonical::seed_profile(
            &store,
            &catalog.0,
            &mut fixture::FixtureRandom(id as u64),
            ProvisionPlayer {
                account_type: 0,
                sdk_uid: uid.into(),
                player: PlayerId(id),
                name: uid.into(),
                tier: UidTier::Standard,
                world_level: 1.try_into().unwrap(),
                scene: lh_domain::GardenChannel::SCENE,
                utc: utc.clone(),
            },
        )
        .await
        .unwrap();
    }

    // Seed one legacy ms photo directly to verify read-side normalization.
    let legacy_meta = pb::PhotoDetailInfo {
        player_id: 601,
        player_label: 1001,
        player_name: "alice_p2".into(),
        upload_time: legacy_ms,
        title: "LegacyMsPhoto".into(),
        status: 1,
        ..Default::default()
    };
    let legacy_code = store
        .upload_photo(
            601,
            legacy_ms,
            legacy_meta.encode_to_vec(),
            b"RIFF\x14\x00\x00\x00WEBPVP8 ".to_vec(),
            "legacy-ms-seed-key",
            10,
        )
        .await
        .unwrap()
        .unwrap();

    // Equip alice with weapon 601, badge item 5030, outfit 8001 + custom dye scheme.
    {
        use lh_application::handlers::fashion_and_appearance::FashionAppearanceRepository;
        let mut tx = store.begin().await.unwrap();
        grant_items(
            &mut tx,
            &catalog.0,
            PlayerId(601),
            &[(8001, 1), (601, 1), (5030, 1)],
        )
        .await
        .unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(602), &[(8001, 1), (102, 120)])
            .await
            .unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(603), &[(102, 10)])
            .await
            .unwrap();
        tx.save_dye_scheme(
            PlayerId(601),
            8001,
            &FashionDyeSchemeRow {
                scheme_index: 0,
                is_unlocked: true,
                colors: vec![
                    DyeColor {
                        pos: 1,
                        red: 210,
                        green: 80,
                        blue: 150,
                    },
                    DyeColor {
                        pos: 2,
                        red: 40,
                        green: 200,
                        blue: 255,
                    },
                ],
            },
        )
        .await
        .unwrap();
        let gear_map = tx.load_all_gear_map(PlayerId(601)).await.unwrap();
        let wep_iid = gear_map
            .values()
            .find(|g| g.config_id == 601)
            .expect("granted weapon 601")
            .instance_id;
        tx.set_gear_wearer(PlayerId(601), wep_iid, Some(101))
            .await
            .unwrap();
        tx.save_equipment_preset(
            PlayerId(601),
            101,
            &Equipment {
                preset_index: 0,
                weapon_instance_id: Some(wep_iid),
                armor_instance_ids: Vec::new(),
                poster_instance_ids: Vec::new(),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let creds = vec![
        Credential::new(0, "alice_p2".into(), "test-alice_p2").unwrap(),
        Credential::new(0, "bob_p2".into(), "test-bob_p2").unwrap(),
        Credential::new(0, "charlie_p2".into(), "test-charlie_p2").unwrap(),
    ];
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
                    catalog: Some(catalog),
                    local_accounts: creds,
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });

    let mut alice = join_local(address, "alice_p2").await;
    let mut bob = join_local(address, "bob_p2").await;
    let mut charlie = join_local(address, "charlie_p2").await;

    let badge_rsp: pb::UpdateCharacterAppearanceRsp = alice
        .rpc(
            cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
            cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
            pb::UpdateCharacterAppearanceReq {
                char_id: 101,
                appearance: Some(pb::CharacterAppearance {
                    badge: 5030,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(badge_rsp.status, OK);

    // Legacy ms detail check: returns seconds, not ms!
    let legacy_detail: pb::PhotoShareDetailRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_DETAIL_REQ,
            cmd::PHOTO_SHARE_DETAIL_RSP,
            pb::PhotoShareDetailReq {
                code: legacy_code,
                ..Default::default()
            },
        )
        .await;
    let l_info = legacy_detail.info.unwrap();
    assert_eq!(l_info.upload_time, 1_797_557_666);
    assert!(l_info.upload_time * 1000 <= MAX_DOTNET_MS);

    // Alice uploads fresh photo -> upload_time in seconds & #8/#9/#10/#21 populated from character snapshot.
    let up: pb::UploadPhotoShareRsp = alice
        .rpc(
            cmd::UPLOAD_PHOTO_SHARE_REQ,
            cmd::UPLOAD_PHOTO_SHARE_RSP,
            pb::UploadPhotoShareReq {
                file: b"RIFF\x14\x00\x00\x00WEBPVP8 ".to_vec(),
                title: "OutfitSnap".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(up.status, OK);
    let snap_info = up.info.unwrap();
    let snap_code = snap_info.code;
    assert!(snap_info.upload_time > 1_000_000_000 && snap_info.upload_time < 100_000_000_000);
    assert!(snap_info.upload_time * 1000 <= MAX_DOTNET_MS);
    assert_eq!(snap_info.character_id, 101);
    assert_eq!(snap_info.weapon_id, 601);
    assert_eq!(snap_info.badge, 5030);
    assert!(snap_info.outfit_ids.contains(&8001));
    let copied_outfit = snap_info
        .outfits
        .iter()
        .find(|o| o.outfit_id == 8001)
        .expect("clothes 8001 snapshot present")
        .clone();
    assert_eq!(copied_outfit.dye_schemes.as_ref().unwrap().colors.len(), 2);

    // Mutating alice's live dye after upload does NOT alter the frozen photo snapshot.
    {
        use lh_application::handlers::fashion_and_appearance::FashionAppearanceRepository;
        let mut tx = store.begin().await.unwrap();
        tx.save_dye_scheme(
            PlayerId(601),
            8001,
            &FashionDyeSchemeRow {
                scheme_index: 0,
                is_unlocked: true,
                colors: vec![DyeColor {
                    pos: 1,
                    red: 1,
                    green: 2,
                    blue: 3,
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    // Bob queries 2557 -> confirms frozen snapshot + seconds timestamp.
    let detail: pb::PhotoShareDetailRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_DETAIL_REQ,
            cmd::PHOTO_SHARE_DETAIL_RSP,
            pb::PhotoShareDetailReq {
                code: snap_code,
                ..Default::default()
            },
        )
        .await;
    let d_info = detail.info.unwrap();
    assert_eq!(d_info.upload_time, snap_info.upload_time);
    assert_eq!(d_info.weapon_id, 601);
    assert_eq!(d_info.badge, 5030);
    assert_eq!(d_info.outfit_ids, snap_info.outfit_ids);
    assert_eq!(
        d_info.outfits[0].dye_schemes.as_ref().unwrap().colors[0].red,
        210
    );

    // Bob copies alice's dye via 2561 -> OK, charges 50 of 102 (120 -> 70), saves scheme 0, increments dye_download_total to 1.
    let (copy_pkt, copy_seq) = bob.counters.next(cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ);
    let copy_req = pb::PhotoShareCopyFashionDyeReq {
        code: snap_code,
        outfit: Some(copied_outfit.clone()),
        activity_id: 0,
    };
    bob.socket
        .send(Frame::message(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            copy_pkt,
            copy_seq,
            &copy_req,
        ))
        .await
        .unwrap();
    let copy_rsp: pb::PhotoShareCopyFashionDyeRsp = bob.next().await.decode_message().unwrap();
    assert_eq!(copy_rsp.status, OK);
    let pack = bob.pack_notice().await;
    assert_pack_balance(&pack, 102, 70);
    let first_copy_notices = drain_w45(&mut bob).await;
    assert!(
        first_copy_notices
            .iter()
            .any(|f| f.msg_id() == cmd::OUTFIT_PRESET_UPDATE_NOTICE),
        "committed 2561 dye copy should publish OUTFIT_PRESET_UPDATE_NOTICE"
    );

    // Retry same packet -> replays OK without double-charging or double-counting downloads.
    bob.socket
        .send(Frame::message(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            copy_pkt,
            copy_seq,
            &copy_req,
        ))
        .await
        .unwrap();
    let retry_rsp: pb::PhotoShareCopyFashionDyeRsp = bob.next().await.decode_message().unwrap();
    assert_eq!(retry_rsp.status, OK);
    assert!(
        tokio::time::timeout(Duration::from_millis(50), bob.socket.next())
            .await
            .is_err()
    );

    let after_copy: pb::PhotoShareDetailRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_DETAIL_REQ,
            cmd::PHOTO_SHARE_DETAIL_RSP,
            pb::PhotoShareDetailReq {
                code: snap_code,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(after_copy.info.unwrap().dye_download_total, 1);

    // Verify saved dye colors persisted on Bob's account (602).
    {
        use lh_application::handlers::fashion_and_appearance::FashionAppearanceRepository;
        let mut tx = store.begin().await.unwrap();
        let saved = tx.load_dye_schemes(PlayerId(602), 8001).await.unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].colors[0].red, 210);
        assert_eq!(saved[0].colors[1].blue, 255);
    }

    // Negative controls: locked scheme 1, unowned outfit, nonexistent code, bad color pos, empty req.
    let locked_slot: pb::PhotoShareCopyFashionDyeRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
            pb::PhotoShareCopyFashionDyeReq {
                code: snap_code,
                outfit: Some(pb::PhotoShareOutfit {
                    outfit_id: 8001,
                    dye_schemes: Some(pb::OutfitDyeScheme {
                        scheme_index: 1,
                        colors: copied_outfit.dye_schemes.as_ref().unwrap().colors.clone(),
                        is_un_lock: true,
                    }),
                }),
                activity_id: 0,
            },
        )
        .await;
    assert_ne!(locked_slot.status, OK);

    let unowned: pb::PhotoShareCopyFashionDyeRsp = charlie
        .rpc(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
            copy_req.clone(),
        )
        .await;
    assert_ne!(unowned.status, OK);

    let bad_code: pb::PhotoShareCopyFashionDyeRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
            pb::PhotoShareCopyFashionDyeReq {
                code: 99999,
                outfit: Some(copied_outfit),
                activity_id: 0,
            },
        )
        .await;
    assert_ne!(bad_code.status, OK);

    let bad_pos: pb::PhotoShareCopyFashionDyeRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
            pb::PhotoShareCopyFashionDyeReq {
                code: snap_code,
                outfit: Some(pb::PhotoShareOutfit {
                    outfit_id: 8001,
                    dye_schemes: Some(pb::OutfitDyeScheme {
                        scheme_index: 0,
                        colors: vec![pb::PosColor {
                            pos: 1,
                            red: 999,
                            green: 2,
                            blue: 3,
                        }],
                        is_un_lock: true,
                    }),
                }),
                activity_id: 0,
            },
        )
        .await;
    assert_eq!(bad_pos.status, pb::StatusCode::BadReq as i32);

    let empty: pb::PhotoShareCopyFashionDyeRsp = bob
        .rpc(
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
            pb::PhotoShareCopyFashionDyeReq::default(),
        )
        .await;
    assert_eq!(empty.status, pb::StatusCode::Fail as i32);

    drop((alice, bob, charlie));
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[test]
fn w4_5_item3_world9999_8_presets_heights_budget_and_preserved_404_1168688() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = build_w4_3_test_catalog(dir.path(), "w4_5_presets");
    let reg = World9999ChannelRegistry::default_presets();
    let targets = [39_u32, 2333, 1314, 1225, 8888, 1000, 2000, 3000];
    let mut total_placements = 0_usize;
    for ch in targets {
        let preset = reg.preset(ch).expect("preset must exist");
        total_placements += preset.furniture.len();
        let room = SceneRoom {
            scene_id: 9999,
            channel_id: preset.channel_id,
            channel_label: preset.channel_label,
            garden_owner: None,
        };
        let (garden, _) = reg.project_channel(room, &catalog.0, None);
        let garden = garden.expect("preset must project SceneGardenData");
        assert!(
            garden.encoded_len() <= FURNITURE_BUDGET_BYTES,
            "channel {ch} exceeds 1016 furniture budget"
        );
        for item in &preset.furniture {
            let y = item.position[1];
            assert!(
                (y - (-0.47)).abs() > 1e-4,
                "channel {ch} item {} must not remain at legacy floating -0.47",
                item.item_id
            );
            assert!(
                (-7.50..=-3.00).contains(&y),
                "channel {ch} item {} height {y} out of calibrated collider band",
                item.item_id
            );
        }
    }
    assert_eq!(total_placements, 94);

    // Channel 1000 preserves relative vertical offsets for stacked props above grounded pedestals.
    let c1000 = &reg.preset(1000).unwrap().furniture;
    assert!((c1000[2].position[1] - (-6.05)).abs() < 1e-6); // 5_043_213 base
    assert!((c1000[3].position[1] - (-4.78)).abs() < 1e-6); // +1.27
    assert!((c1000[4].position[1] - (-3.38)).abs() < 1e-6); // +2.67
    assert!((c1000[10].position[1] - (-5.60)).abs() < 1e-6); // 5_043_730 base
    assert!((c1000[11].position[1] - (-4.78)).abs() < 1e-6); // +0.82

    // Channel 404 (C+D) and 1168688 (65 DMP) are strictly preserved.
    let c404 = reg.preset(404).unwrap();
    assert_eq!(c404.scene_clusters, "C+D");
    assert!(c404.furniture.is_empty());
    let dmp = reg.preset(1_168_688).unwrap();
    assert_eq!(dmp.furniture.len(), 65);
    assert!(
        dmp.furniture
            .iter()
            .any(|f| (f.position[1] - 10.24).abs() < 1e-4)
    );
}
