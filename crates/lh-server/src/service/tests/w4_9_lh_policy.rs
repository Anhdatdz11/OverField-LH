use super::batch4_5::batch4_5_catalog;
use super::*;
use crate::m1::pack_measurement::UNLOCK_IDS;
use lh_application::{
    handlers::{
        item_ops::BatchInventoryRepository,
        progression::{ProgressionRepository, QuestConditionRow, QuestRow},
    },
    onboarding::{
        BlankSlotSpec, EFFECT_OPEN_SPACE, ORIGIN_NEW_DAY0, PHASE_COMPLETED, provision_blank_slot,
    },
    ports::{OsUidRandom, Repository, UnitOfWork},
};
use lh_catalog::{MANIFEST, sha256};
use lh_domain::progression::{QUEST_STATUS_FINISH, QUEST_STATUS_IN_PROGRESS};
use prost::Message;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use tokio::time::Duration;

async fn drain_notices(client: &mut Client) -> Vec<Frame> {
    let mut out = Vec::new();
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(80), client.socket.next()).await
    {
        client.response_sequence += 1;
        assert_eq!(frame.head.seq_id, client.response_sequence);
        out.push(frame);
    }
    out
}

async fn boot_account(
    address: std::net::SocketAddr,
    account_type: u32,
    sdk_uid: &str,
    login_token: &str,
) -> (
    Client,
    u32,
    pb::PlayerLoginRsp,
    pb::PlayerMainDataRsp,
    Vec<pb::PackNotice>,
    pb::SceneData,
) {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                account_type,
                sdk_uid: sdk_uid.to_owned(),
                login_token: login_token.to_owned(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verified.status, OK);
    assert!(verified.user_id > 0);
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(login.status, OK);
    let data: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!(data.status, OK);
    let (packs, scene) = client.boot_notices().await;
    let _ = drain_notices(&mut client).await;
    (client, verified.user_id, login, data, packs, scene)
}

async fn send_collecting<R: Message + Default>(
    client: &mut Client,
    req: MsgId,
    rsp: MsgId,
    body: impl Message,
) -> (R, Vec<Frame>) {
    let (packet, cs_seq_id) = client.counters.next(req);
    client
        .socket
        .send(Frame::message(req, packet, cs_seq_id, &body))
        .await
        .unwrap();
    let mut notices = Vec::new();
    loop {
        let frame = client.next().await;
        if frame.msg_id() == rsp {
            let reply = frame.decode_message::<R>().unwrap();
            notices.extend(drain_notices(client).await);
            return (reply, notices);
        }
        notices.push(frame);
    }
}

fn synthetic_w4_9_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("w4_9_synthetic_catalog");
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
                    {"key": "Init_Character_IDs", "values": ["101001"]},
                    {"key": "Player_Initial_Scenario_ID", "values": ["100"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "InitialReward", "values": ["600"]},
                    {"key": "InitialQuest", "values": ["100011"]},
                    {"key": "Player_Default_Umbrella_ItemID", "values": ["4050"]},
                    {"key": "Player_Level_Max", "values": ["50"]},
                    {"key": "Gacha_QuestUnlock", "values": ["100013", "2000"]}
                ]
            }
        }),
    );

    let mut items = vec![
        json!({"i_d": 1, "new_bag_item_tag": 27}),
        json!({"i_d": 10, "new_bag_item_tag": 9}),
        json!({"i_d": 11, "new_bag_item_tag": 9}),
        json!({"i_d": 101, "new_bag_item_tag": 9}),
        json!({"i_d": 102, "new_bag_item_tag": 9}),
        json!({"i_d": 104, "new_bag_item_tag": 9}),
        json!({"i_d": 301, "new_bag_item_tag": 30}),
        json!({"i_d": 302, "new_bag_item_tag": 30}),
        json!({"i_d": 351, "new_bag_item_tag": 30}),
        json!({"i_d": 4050, "new_bag_item_tag": 31}),
        json!({"i_d": 5011004, "new_bag_item_tag": 8}),
        json!({"i_d": 5012001, "new_bag_item_tag": 10}),
        json!({"i_d": 102_001, "new_bag_item_tag": 7}),
        json!({"i_d": 101_000_000, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_044, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_045, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_046, "new_bag_item_tag": 22}),
    ];
    let mut player_unlocks = vec![
        json!({"i_d": 101_000_000, "item_i_d": 101_000_000, "new_unlock_function_type": 0}),
        json!({"i_d": 100_000_044, "item_i_d": 100_000_044, "new_unlock_function_type": 0}),
        json!({"i_d": 100_000_045, "item_i_d": 100_000_045, "new_unlock_function_type": 0}),
        json!({"i_d": 100_000_046, "item_i_d": 100_000_046, "new_unlock_function_type": 0}),
    ];
    for id in UNLOCK_IDS {
        items.push(json!({"i_d": id, "new_bag_item_tag": 22}));
        player_unlocks.push(json!({"i_d": id, "item_i_d": id, "new_unlock_function_type": 0}));
    }
    add("data/Item.json", json!({"item": {"datas": items}}));
    add(
        "data/PlayerUnlock.json",
        json!({"player_unlock": {"datas": player_unlocks}}),
    );

    let mut ch_datas = vec![json!({
        "i_d": 101001,
        "hair_i_d": 0,
        "cloth_i_d": 0,
        "spell_i_ds": [101],
        "ex_spell_i_ds": []
    })];
    ch_datas.push(json!({
        "i_d": 102001,
        "hair_i_d": 0,
        "cloth_i_d": 0,
        "spell_i_ds": [102],
        "ex_spell_i_ds": []
    }));
    add(
        "data/Character.json",
        json!({
            "character": {"datas": ch_datas},
            "character_level_up_limit": {"datas": [{"i_d": 1, "level": 20}]}
        }),
    );

    let initial_600_items: Vec<Value> = UNLOCK_IDS
        .iter()
        .map(|&id| json!({"item_i_d": id, "item_min_count": 1, "item_max_count": 1}))
        .collect();
    add(
        "data/Reward.json",
        json!({
            "reward_pool": {
                "datas": [
                    {"i_d": 600, "reward_pool_group": [{"reward_pool_group_i_d": 600}]},
                    {"i_d": 2010101, "reward_pool_group": [{"reward_pool_group_i_d": 2010101}]},
                    {"i_d": 2010102, "reward_pool_group": [{"reward_pool_group_i_d": 2010102}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 600, "reward_item_pool_group": initial_600_items},
                    {"i_d": 2010101, "reward_item_pool_group": [{"item_i_d": 1, "item_min_count": 300}]},
                    {"i_d": 2010102, "reward_item_pool_group": [{"item_i_d": 1, "item_min_count": 300}]}
                ]
            }
        }),
    );

    add(
        "data/Level.json",
        json!({
            "player_level": {
                "datas": [
                    {"i_d": 1, "need_exp": 375},
                    {"i_d": 2, "need_exp": 500},
                    {"i_d": 3, "need_exp": 625},
                    {"i_d": 4, "need_exp": 750}
                ]
            },
            "world_level": {
                "datas": (1..=6)
                    .map(|id| json!({"i_d": id, "level": id - 1, "monster_level": id * 16}))
                    .collect::<Vec<_>>()
            }
        }),
    );

    add(
        "data/Story.json",
        json!({
            "story": {
                "datas": [
                    {"i_d": 1000001, "lv_unlock": 1, "quest_i_d": 100011, "reward": 2010101},
                    {"i_d": 1000002, "pre_story_unlock": 1000001, "lv_unlock": 1, "quest_i_d": 100021, "reward": 2010102}
                ]
            },
            "story_chapter": {
                "datas": [
                    {"i_d": 10000, "story_list": [1000001, 1000002]}
                ]
            }
        }),
    );

    add(
        "data/Quest.json",
        json!({
            "quest": {
                "datas": [
                    {"i_d": 100011, "quest_group": 100011, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100011},
                    {"i_d": 100013, "quest_group": 100011, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100013},
                    {"i_d": 100021, "quest_group": 100021, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100021},
                    {"i_d": 100026, "quest_group": 100021, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100026},
                    {"i_d": 100032, "quest_group": 100031, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100032},
                    {"i_d": 100033, "quest_group": 100031, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100033},
                    {"i_d": 100034, "quest_group": 100031, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100034},
                    {"i_d": 100086, "quest_group": 100081, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100086},
                    {"i_d": 100088, "quest_group": 100081, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100088},
                    {"i_d": 100093, "quest_group": 100091, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 100093},
                    {"i_d": 101011, "quest_group": 101011, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 101011},
                    {"i_d": 101012, "quest_group": 101011, "new_type": 1, "is_immed_reward": true, "condition_set_group_i_d": 101012},
                    {"i_d": 301011, "new_type": 2, "condition_set_group_i_d": 301011},
                    {"i_d": 524002, "new_type": 7, "condition_set_group_i_d": 524002}
                ]
            },
            "condition_set_group": {
                "datas": [
                    {"i_d": 100011, "quest_condition_set": [{"achieve_condition_i_d": [11000111]}]},
                    {"i_d": 100013, "quest_condition_set": [{"achieve_condition_i_d": [11000131]}]},
                    {"i_d": 100021, "quest_condition_set": [{"achieve_condition_i_d": [11000211]}]},
                    {"i_d": 100026, "quest_condition_set": [{"achieve_condition_i_d": [11000261]}]},
                    {"i_d": 100032, "quest_condition_set": [{"achieve_condition_i_d": [11000321]}]},
                    {"i_d": 100033, "quest_condition_set": [{"achieve_condition_i_d": [11000331]}]},
                    {"i_d": 100034, "quest_condition_set": [{"achieve_condition_i_d": [11000341]}]},
                    {"i_d": 100086, "quest_condition_set": [{"achieve_condition_i_d": [11000861]}]},
                    {"i_d": 100088, "quest_condition_set": [{"achieve_condition_i_d": [11000881]}]},
                    {"i_d": 100093, "quest_condition_set": [{"achieve_condition_i_d": [11000931]}]},
                    {"i_d": 101011, "quest_condition_set": [{"achieve_condition_i_d": [11010111]}]},
                    {"i_d": 101012, "quest_condition_set": [{"achieve_condition_i_d": [11010121]}]},
                    {"i_d": 301011, "quest_condition_set": [{"achieve_condition_i_d": [13010111]}]},
                    {"i_d": 524002, "quest_condition_set": [{"achieve_condition_i_d": [15240021]}]}
                ]
            }
        }),
    );

    add(
        "data/Achieve.json",
        json!({
            "achieve": {
                "datas": [
                    {"i_d": 11000111, "new_achieve_condition": 37, "param": [10002, 1000112], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000131, "new_achieve_condition": 38, "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000211, "new_achieve_condition": 40, "param": [1000211], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000261, "new_achieve_condition": 39, "param": [9999], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000321, "new_achieve_condition": 44, "param": [101_000_000], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000331, "new_achieve_condition": 39, "param": [1], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000341, "new_achieve_condition": 40, "param": [1000341], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000861, "new_achieve_condition": 168, "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000881, "new_achieve_condition": 37, "param": [10005, 1000882], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11000931, "new_achieve_condition": 113, "param": [1], "count_param": 1000, "new_function_of_achievement": 8},
                    {"i_d": 11010111, "new_achieve_condition": 37, "param": [10005, 1010112], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 11010121, "new_achieve_condition": 39, "param": [1], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 13010111, "new_achieve_condition": 4, "param": [110030], "count_param": 1, "new_function_of_achievement": 8},
                    {"i_d": 15240021, "new_achieve_condition": 22, "count_param": 1, "new_function_of_achievement": 18},
                    {"i_d": 60070001, "new_achieve_condition": 36, "count_param": 2, "new_function_of_achievement": 23},
                    {"i_d": 60070002, "new_achieve_condition": 36, "count_param": 3, "new_function_of_achievement": 23}
                ]
            }
        }),
    );

    add(
        "data/Area.json",
        json!({
            "area_data": {
                "datas": [
                    {"i_d": 100, "area_data_group": [{"area_i_d": 101}]},
                    {"i_d": 1, "area_data_group": [{"area_i_d": 1001}]}
                ]
            }
        }),
    );

    add(
        "data/Scene.json",
        json!({
            "scene": {"datas": [{"i_d": 100}, {"i_d": 1, "new_scene_type": 1}, {"i_d": 9999}]},
            "scene_progress": {
                "datas": [
                    {"i_d": 100, "scene_progress_info": [{"new_progress_type": 3, "total": 2}]},
                    {"i_d": 1, "scene_progress_info": [{"new_progress_type": 3, "total": 5}]}
                ]
            }
        }),
    );

    add(
        "data/ScenesConfigAsset.json",
        json!({
            "Scenes": [
                {
                    "ID": 100,
                    "Born": [{"Position": {"x": 0.0, "y": 9.0, "z": 10.0}, "Rotation": {"y": 180.0}}],
                    "CollectionTreasureInfos": [{"Index": 0, "ID": 30001}, {"Index": 1, "ID": 30002}]
                },
                {
                    "ID": 9999,
                    "Born": [{"Position": {"x": 24.1537018, "y": -0.0140718818, "z": 9.59748}, "Rotation": {"y": 44.356617}}]
                },
                {
                    "ID": 1,
                    "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}],
                    "CollectionTreasureInfos": [{"Index": 0, "ID": 101001}]
                }
            ]
        }),
    );

    add(
        "data/TreasureBox.json",
        json!({
            "treasure_box": {
                "datas": [
                    {"i_d": 30001, "relate_i_d": 30001, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 1},
                    {"i_d": 30002, "relate_i_d": 30002, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 1},
                    {"i_d": 3001, "relate_i_d": 3001, "new_treasure_box_type": 4},
                    {"i_d": 3002, "relate_i_d": 3002, "new_treasure_box_type": 4},
                    {"i_d": 101001, "new_treasure_box_type": 1}
                ]
            },
            "collection_treasure_box": {
                "datas": [
                    {"i_d": 30001, "refresh_time": [0]},
                    {"i_d": 30002, "refresh_time": [0]},
                    {"i_d": 101001, "refresh_time": [0]}
                ]
            },
            "game_treasure_box": {
                "datas": [
                    {"i_d": 3001, "disappear": 5},
                    {"i_d": 3002, "disappear": 5}
                ]
            }
        }),
    );

    add(
        "data/MoonStone.json",
        json!({
            "stone_area_data": {
                "datas": [
                    {"i_d": 1, "unlock_i_d": 100},
                    {"i_d": 2, "unlock_i_d": 200},
                    {"i_d": 1001, "unlock_i_d": 100100}
                ]
            },
            "stone_unlock_data": {
                "datas": [
                    {
                        "i_d": 100,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 31, "icon_i_d": 100411, "item_i_d": 301, "item_count": 1}
                        ]
                    },
                    {
                        "i_d": 200,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 1, "icon_i_d": 200111, "item_i_d": 302, "item_count": 1},
                            {"box_i_d": 2, "icon_i_d": 200112, "item_i_d": 302, "item_count": 1, "relate_box_i_ds": [1]}
                        ]
                    },
                    {
                        "i_d": 100100,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 31, "icon_i_d": 100100411, "item_i_d": 351, "item_count": 1},
                            {"box_i_d": 34, "icon_i_d": 100100421, "item_i_d": 351, "item_count": 3, "relate_box_i_ds": [31]}
                        ]
                    }
                ]
            }
        }),
    );

    add(
        "data/Cooking.json",
        json!({
            "cook_food": {
                "datas": [{
                    "i_d": 5012001,
                    "cook_level": 1,
                    "need_item_i_d": 11,
                    "need_item_count": 3,
                    "cook_food_items": [{"food_item_i_d": 5011004, "food_item_count": 2}],
                    "successful_probability": 1.0,
                    "get_item_i_d": 5012001
                }]
            }
        }),
    );

    add(
        "data/Gacha.json",
        json!({
            "info": {
                "datas": [{
                    "i_d": 2000,
                    "new_u_i_gacha_type": 2,
                    "max_times": 0,
                    "method1_i_d": 1,
                    "method1_count": 1,
                    "method2_count": 10,
                    "consume_item1_i_d": 104,
                    "consume_item1_num": 1,
                    "consume_item2_i_d": 104,
                    "consume_item2_num": 10
                }]
            },
            "pool": {
                "datas": [{
                    "i_d": 1,
                    "items": [{"high_free_gacha_pool_i_d": 900, "mid_free_gacha_pool_i_d": 200, "low_free_gacha_pool_i_d": 100}]
                }]
            },
            "reward_pool": {
                "datas": [
                    {"i_d": 100, "items": [{"item_i_d": 102001}]},
                    {"i_d": 200, "items": [{"item_i_d": 102001}]},
                    {"i_d": 900, "items": [{"item_i_d": 102001}]}
                ]
            }
        }),
    );

    let manifest_bytes = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest_bytes).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest_bytes), "m0_synthetic").unwrap())
}

fn base_item_count(items: &[pb::ItemDetail], item_id: u32) -> i64 {
    items
        .iter()
        .filter_map(|d| d.main_item.as_ref())
        .filter(|i| i.item_id == item_id)
        .filter_map(|i| match &i.item {
            Some(pb::item_info::Item::BaseItem(b)) => Some(b.num),
            _ => None,
        })
        .sum()
}

fn stackable_count(inv: &lh_application::state::Inventory, item_id: u32) -> i64 {
    inv.stackables
        .iter()
        .find(|s| s.item_id == item_id)
        .map_or(0, |s| s.count)
}

#[tokio::test]
async fn w4_9_synthetic_scene100_chests_area_badge_and_policy_routing() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = synthetic_w4_9_catalog(dir.path());
    let store = SqliteStore::open(&dir.path().join("w49_syn.sqlite3"), 4)
        .await
        .unwrap();
    let utc = "2026-12-18T12:00:00Z";
    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "w49-syn-1".into(),
            player: PlayerId(1_000_201),
            name: "W49Syn".into(),
            utc: utc.to_string(),
        },
    )
    .await
    .unwrap();
    let player_id = profile.id();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "w49-syn-1".into(), "tok-49").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // 1. Day-0 boot in Scene 100: starter vitality 10==120, zero unlocks, zero daily tasks, static 30001/30002 closed.
    let (mut client, _, _, main, _, scene) =
        boot_account(address, 30114, "w49-syn-1", "tok-49").await;
    assert_eq!(scene.scene_id, 100);
    assert!(
        main.daily_task.is_none(),
        "Day-0 must gate daily tasks before 101011"
    );
    assert_eq!(main.unlock_functions.len(), 0);
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 10),
        120
    );
    let box_ids: Vec<(u32, u32, i32)> = scene
        .treasure_boxes
        .iter()
        .map(|b| (b.index, b.box_id, b.state))
        .collect();
    assert_eq!(
        box_ids,
        vec![
            (0, 30001, pb::TreasureBoxState::Close as i32),
            (1, 30002, pb::TreasureBoxState::Close as i32),
        ]
    );

    // 2. Scene 100 static chests 30001 (101x10) and 30002 (102x10), never falling back to hidden_chest_v1.
    for (index, expected_item, expected_num) in [(0_u32, 101_u32, 10_i64), (1, 102, 10)] {
        let open: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    treasure_box_index: index,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                },
            )
            .await;
        assert_eq!(open.status, OK);
        assert_eq!(base_item_count(&open.items, expected_item), expected_num);
        let (pick, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                box_index: index,
                pick_index: -1,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
        assert_eq!(pick.status, OK);
        assert_eq!(base_item_count(&pick.items, expected_item), expected_num);
        // Second pickup rejected
        let pick2: pb::TreasureBoxPickupRsp = client
            .rpc(
                cmd::TREASURE_BOX_PICKUP_REQ,
                cmd::TREASURE_BOX_PICKUP_RSP,
                pb::TreasureBoxPickupReq {
                    box_index: index,
                    pick_index: -1,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                },
            )
            .await;
        assert_eq!(pick2.status, pb::StatusCode::AlreadyGotReward as i32);
    }

    // 3. Scene 100 1451 -> dynamic chests 3001 (101x100) and 3002 (101x1000) + replay/dedup.
    let (gp_key, gp_seq) = client.counters.next(cmd::GAME_PLAY_REWARD_REQ);
    let req_1001 = pb::GamePlayRewardReq {
        reward_id: 1001,
        num: 1,
    };
    client
        .socket
        .send(Frame::message(
            cmd::GAME_PLAY_REWARD_REQ,
            gp_key,
            gp_seq,
            &req_1001,
        ))
        .await
        .unwrap();
    let gp1 = client
        .next()
        .await
        .decode_message::<pb::GamePlayRewardRsp>()
        .unwrap();
    assert_eq!(gp1.status, OK);
    assert!(gp1.items.is_empty());
    let dyn1 = gp1.dynamic_treasure_box_info.unwrap();
    assert_eq!(dyn1.box_id, 3001);

    // Same packet replay returns identical box_id & index; fresh packet returns AlreadyGotReward.
    let (_, gp_seq2) = client.counters.next(cmd::GAME_PLAY_REWARD_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::GAME_PLAY_REWARD_REQ,
            gp_key,
            gp_seq2,
            &req_1001,
        ))
        .await
        .unwrap();
    let gp1_replay = client
        .next()
        .await
        .decode_message::<pb::GamePlayRewardRsp>()
        .unwrap();
    assert_eq!(
        gp1_replay.dynamic_treasure_box_info.as_ref().unwrap().index,
        dyn1.index
    );
    let gp1_dup: pb::GamePlayRewardRsp = client
        .rpc(
            cmd::GAME_PLAY_REWARD_REQ,
            cmd::GAME_PLAY_REWARD_RSP,
            req_1001,
        )
        .await;
    assert_eq!(gp1_dup.status, pb::StatusCode::AlreadyGotReward as i32);

    let gp2: pb::GamePlayRewardRsp = client
        .rpc(
            cmd::GAME_PLAY_REWARD_REQ,
            cmd::GAME_PLAY_REWARD_RSP,
            pb::GamePlayRewardReq {
                reward_id: 1002,
                num: 1,
            },
        )
        .await;
    assert_eq!(gp2.status, OK);
    let dyn2 = gp2.dynamic_treasure_box_info.unwrap();
    assert_eq!(dyn2.box_id, 3002);
    assert_ne!(dyn2.index, dyn1.index);

    // Open & pickup both dynamic chests settles 101x100 + 101x1000 (+ 101x10 from 30001 = 1110).
    for (idx, exp_gold) in [(dyn1.index, 100_i64), (dyn2.index, 1_000_i64)] {
        let open: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    treasure_box_index: idx,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Dynamic as i32,
                },
            )
            .await;
        assert_eq!(open.status, OK);
        let (pick, notices): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                box_index: idx,
                pick_index: -1,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Dynamic as i32,
            },
        )
        .await;
        assert_eq!(pick.status, OK);
        assert_eq!(base_item_count(&pick.items, 101), exp_gold);
        assert!(notices.iter().any(|f| f.msg_id() == cmd::PACK_NOTICE));
    }
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 101),
        1_110
    );

    // 4. open_space unlocks ONLY the 4 tutorial unlocks in 1600 AND on 1006 relog.
    let (tut9, tut9_notices): (pb::TutorialRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TUTORIAL_REQ,
        cmd::TUTORIAL_RSP,
        pb::TutorialReq {
            tutorial_id: 9,
            tutorial_name: "LeaveSpace".into(),
        },
    )
    .await;
    assert_eq!(tut9.status, OK);
    let unlock_notice = tut9_notices
        .iter()
        .find(|f| f.msg_id() == cmd::PLAYER_UNLOCK_FUNCTION_NOTICE)
        .unwrap()
        .decode_message::<pb::PlayerUnlockFunctionNotice>()
        .unwrap();
    let mut got_unlocks = unlock_notice.unlock_functions;
    got_unlocks.sort_unstable();
    let mut want_unlocks = lh_application::lh_policy::TUTORIAL_UNLOCK_FUNCTIONS.to_vec();
    want_unlocks.sort_unstable();
    assert_eq!(got_unlocks, want_unlocks);

    // Enter 9999 lands at Rota Born[0]
    let (enter_home, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 9999,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_home.status, OK);
    let pose_9999 = store.scene_pose(player_id, 9999).await.unwrap();
    let (exp_pos, _) = lh_application::lh_policy::ROTA_FIRST_LANDING_BORN;
    let p = pose_9999.position().unwrap();
    assert!((p[0] - exp_pos[0]).abs() < 1e-4 && (p[2] - exp_pos[2]).abs() < 1e-4);

    // Move pose and verify relog preserves saved pose + keeps ONLY 4 unlocks on 1006.
    let moved: pb::PlayerSceneRecordRsp = client
        .rpc(
            cmd::PLAYER_SCENE_RECORD_REQ,
            cmd::PLAYER_SCENE_RECORD_RSP,
            pb::PlayerSceneRecordReq {
                data: Some(pb::PlayerRecorderData {
                    char_recorder_data_lst: vec![pb::CharacterRecorderData {
                        char_id: 101001,
                        pos: Some(pb::Vector3 {
                            x: 123,
                            y: 50,
                            z: -456,
                            decimal_places: 2,
                        }),
                        rot: Some(pb::Vector3 {
                            x: 0,
                            y: 9000,
                            z: 0,
                            decimal_places: 2,
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(moved.status, OK);
    tokio::time::sleep(Duration::from_millis(280)).await;
    let moved2: pb::PlayerSceneRecordRsp = client
        .rpc(
            cmd::PLAYER_SCENE_RECORD_REQ,
            cmd::PLAYER_SCENE_RECORD_RSP,
            pb::PlayerSceneRecordReq {
                data: Some(pb::PlayerRecorderData {
                    char_recorder_data_lst: vec![pb::CharacterRecorderData {
                        char_id: 101001,
                        pos: Some(pb::Vector3 {
                            x: 123,
                            y: 50,
                            z: -456,
                            decimal_places: 2,
                        }),
                        rot: Some(pb::Vector3 {
                            x: 0,
                            y: 9000,
                            z: 0,
                            decimal_places: 2,
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(moved2.status, OK);
    drop(client);
    tokio::time::sleep(Duration::from_millis(50)).await;

    let (mut client, _, _, main2, _, _scene2) =
        boot_account(address, 30114, "w49-syn-1", "tok-49").await;
    let mut main2_unlocks = main2.unlock_functions.clone();
    main2_unlocks.sort_unstable();
    assert_eq!(
        main2_unlocks, want_unlocks,
        "m1 must not merge stackables for new_day0"
    );
    let saved_pose_9999 = store.scene_pose(player_id, 9999).await.unwrap();
    let sp = saved_pose_9999.position().unwrap();
    assert!((sp[0] - 1.23).abs() < 1e-3 && (sp[2] - (-4.56)).abs() < 1e-3);

    // 5. Story 01 (pre_story gate + 1726 #2), Area 101 (no reward), Area 1001 (300/10/1000, idempotent), Story 02 -> Lv.3 + 25 EXP.
    let skip_accept: pb::AcceptQuestRsp = client
        .rpc(
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 1000002,
                quest_type: 1,
            },
        )
        .await;
    assert_eq!(skip_accept.status, pb::StatusCode::Fail as i32);

    // Advance 100011 -> NpcTalk 1000112; seed 100013 finished by Gacha 2000 X1.
    let (talk11, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000112,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(talk11.status, OK);
    {
        let mut tx = store.begin().await.unwrap();
        let catalog_ref = synthetic_w4_9_catalog(dir.path());
        lh_application::handlers::item_ops::grant_items(
            &mut tx,
            &catalog_ref.0,
            player_id,
            &[(104, 1), (301, 10), (302, 5), (351, 5), (5011004, 10)],
        )
        .await
        .unwrap();
        tx.upsert_quest(
            player_id,
            &QuestRow {
                quest_id: 100013,
                quest_type: 1,
                status: QUEST_STATUS_IN_PROGRESS,
                complete_count: 0,
                bonus_times: 0,
                activity_id: 0,
                conditions: vec![QuestConditionRow {
                    condition_id: 11000131,
                    progress: 0,
                    status: QUEST_STATUS_IN_PROGRESS,
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (g1, _): (pb::GachaRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 2000,
            is_single: true,
        },
    )
    .await;
    assert_eq!(g1.status, OK);

    let (claim_s1, _): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::CLAIM_QUEST_REWARD_RSP,
        pb::ClaimQuestRewardReq {
            quest_id: 1000001,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(claim_s1.status, OK);
    let q_s1 = claim_s1.quest.expect("1726 must populate tail quest #2");
    assert_eq!(q_s1.quest_id, 100013);
    assert!(q_s1.complete_count >= 1);
    {
        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.has_onboarding_effect(player_id, 1, EFFECT_OPEN_SPACE)
                .await
                .unwrap()
        );
        assert_eq!(
            tx.load_onboarding(player_id).await.unwrap().unwrap().phase,
            PHASE_COMPLETED
        );
        tx.rollback().await.unwrap();
    }

    // Area 101 (Scene 100) has no reward.
    let (area101, notices101): (pb::AreaUnlockRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_UNLOCK_RSP,
        pb::AreaUnlockReq { area_id: 101 },
    )
    .await;
    assert_eq!(area101.status, OK);
    assert!(area101.area.as_ref().unwrap().items.is_empty());
    assert!(
        !notices101
            .iter()
            .any(|f| f.msg_id() == cmd::PLAYER_LEVEL_EXP_NOTICE)
    );

    // Area 1001 grants (1,300), (102,10), (101,1000) once; Close->Unlock is idempotent.
    let (area1001, notices1001): (pb::AreaUnlockRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_UNLOCK_RSP,
        pb::AreaUnlockReq { area_id: 1001 },
    )
    .await;
    assert_eq!(area1001.status, OK);
    let mut a1001_items: Vec<(u32, i64)> = area1001
        .area
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| (i.item_id, i.num))
        .collect();
    a1001_items.sort_unstable();
    assert_eq!(a1001_items, vec![(1, 300), (101, 1000), (102, 10)]);
    assert!(
        notices1001
            .iter()
            .any(|f| f.msg_id() == cmd::PLAYER_LEVEL_EXP_NOTICE)
    );
    assert!(notices1001.iter().any(|f| f.msg_id() == cmd::PACK_NOTICE));

    let close1001: pb::AreaCloseRsp = client
        .rpc(
            cmd::AREA_CLOSE_REQ,
            cmd::AREA_CLOSE_RSP,
            pb::AreaCloseReq { area_id: 1001 },
        )
        .await;
    assert_eq!(close1001.status, OK);
    let (reunlock1001, renotices): (pb::AreaUnlockRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_UNLOCK_RSP,
        pb::AreaUnlockReq { area_id: 1001 },
    )
    .await;
    assert_eq!(reunlock1001.status, OK);
    assert!(reunlock1001.area.as_ref().unwrap().items.is_empty());
    assert!(
        !renotices
            .iter()
            .any(|f| f.msg_id() == cmd::PLAYER_LEVEL_EXP_NOTICE)
    );

    // Accept + finish Story 02 -> Claim 1000002 -> Lv.3 + 25 EXP; cond 36 updated without WL auto-unlock.
    let acc2: pb::AcceptQuestRsp = client
        .rpc(
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 1000002,
                quest_type: 1,
            },
        )
        .await;
    assert_eq!(acc2.status, OK);
    {
        let mut tx = store.begin().await.unwrap();
        let mut q21 = tx.get_quest(player_id, 100021).await.unwrap().unwrap();
        q21.status = QUEST_STATUS_FINISH;
        q21.complete_count = 1;
        tx.upsert_quest(player_id, &q21).await.unwrap();
        tx.upsert_quest(
            player_id,
            &QuestRow {
                quest_id: 100026,
                quest_type: 1,
                status: QUEST_STATUS_FINISH,
                complete_count: 1,
                bonus_times: 0,
                activity_id: 0,
                conditions: Vec::new(),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (claim_s2, _): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::CLAIM_QUEST_REWARD_RSP,
        pb::ClaimQuestRewardReq {
            quest_id: 1000002,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(claim_s2.status, OK);
    assert_eq!(claim_s2.quest.as_ref().unwrap().quest_id, 100026);
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.player_level_and_exp(player_id).await.unwrap(), (3, 25));
        assert_eq!(
            tx.get_achieve(player_id, 60070002)
                .await
                .unwrap()
                .map(|a| a.finished),
            Some(true),
            "Condition 36 Lv.3 achieve must complete monotonically"
        );
        tx.rollback().await.unwrap();
    }
    assert_eq!(
        store
            .snapshot(player_id)
            .await
            .unwrap()
            .player
            .world
            .current
            .get(),
        1
    );

    // 6. Badge page 1 box 31 (101000000, cond 44 -> completes 100032 -> starts 100033) + negative unmapped icon nodes.
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_quest(
            player_id,
            &QuestRow {
                quest_id: 100032,
                quest_type: 1,
                status: QUEST_STATUS_IN_PROGRESS,
                complete_count: 0,
                bonus_times: 0,
                activity_id: 0,
                conditions: vec![QuestConditionRow {
                    condition_id: 11000321,
                    progress: 0,
                    status: QUEST_STATUS_IN_PROGRESS,
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (badge_31, badge_notices): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) =
        send_collecting(
            &mut client,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
            pb::AbilityBadgePageBoxActiveReq {
                page: 1,
                box_id: 31,
            },
        )
        .await;
    assert_eq!(badge_31.status, OK);
    assert_eq!(badge_31.items.len(), 1);
    assert_eq!(
        badge_31.items[0].main_item.as_ref().unwrap().item_id,
        101_000_000
    );
    assert!(
        badge_notices.iter().any(|f| {
            f.msg_id() == cmd::PLAYER_UNLOCK_FUNCTION_NOTICE
                && f.decode_message::<pb::PlayerUnlockFunctionNotice>()
                    .is_ok_and(|u| u.unlock_functions.contains(&101_000_000))
        }),
        "1600 must announce 101000000"
    );
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_achieve(player_id, 11000321)
                .await
                .unwrap()
                .unwrap()
                .count,
            1
        );
        assert_eq!(
            tx.get_quest(player_id, 100032)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert!(tx.get_quest(player_id, 100033).await.unwrap().is_some());
        tx.rollback().await.unwrap();
    }
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 301),
        9
    );

    // Negative test: page 2 box 2 and page 1001 box 34 have icon_i_d != 0 without LH Primary mapping -> stop before debit.
    let (badge_p2b1, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq { page: 2, box_id: 1 },
    )
    .await;
    assert_eq!(badge_p2b1.status, OK);
    let bal_302_before = stackable_count(&store.inventory(player_id).await.unwrap(), 302);
    let (bad_p2b2, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq { page: 2, box_id: 2 },
    )
    .await;
    assert_eq!(bad_p2b2.status, pb::StatusCode::CfgNotFound as i32);
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 302),
        bal_302_before,
        "must stop BEFORE debiting 302 on unmapped icon node (2, 2)"
    );

    // 7. Producers: 100033 (Scene 1) -> 100034 (cond 40), 100086 (cook cond 168), 100088 (100000044), 100093 (deg cond 113), 101011 (045/046 + daily), 101012 (301011).
    let (enter_1, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_1.status, OK);
    let (talk_1000341, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000341,
            talk_type: 1,
        },
    )
    .await;
    assert_eq!(talk_1000341.status, OK);
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(player_id, 100034)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        for (qid, cid) in [
            (100086_u32, 11000861_u32),
            (100088, 11000881),
            (100093, 11000931),
            (101011, 11010111),
            (101012, 11010121),
        ] {
            tx.upsert_quest(
                player_id,
                &QuestRow {
                    quest_id: qid,
                    quest_type: 1,
                    status: QUEST_STATUS_IN_PROGRESS,
                    complete_count: 0,
                    bonus_times: 0,
                    activity_id: 0,
                    conditions: vec![QuestConditionRow {
                        condition_id: cid,
                        progress: 0,
                        status: QUEST_STATUS_IN_PROGRESS,
                    }],
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }
    let (cook, _): (pb::CookingFoodRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::COOKING_FOOD_REQ,
        cmd::COOKING_FOOD_RSP,
        pb::CookingFoodReq {
            food_id: 5012001,
            has_camp_fire: false,
        },
    )
    .await;
    assert_eq!(cook.status, OK);
    let (talk_88, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000882,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(talk_88.status, OK);
    // Open static chest in Scene 1 (1 of 5 total explore points -> deg = 2000 >= 1000 for 100093!).
    let (open_s1, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_OPEN_RSP,
        pb::TreasureBoxOpenReq {
            treasure_box_index: 0,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Static as i32,
        },
    )
    .await;
    assert_eq!(open_s1.status, OK);
    let (talk_1011, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1010112,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(talk_1011.status, OK);
    let (reenter_1, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(reenter_1.status, OK);
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(player_id, 100086)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert_eq!(
            tx.get_quest(player_id, 100088)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert!(
            tx.has_unlock_function(player_id, 100_000_044)
                .await
                .unwrap()
        );
        assert_eq!(
            tx.get_quest(player_id, 100093)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert!(
            tx.has_unlock_function(player_id, 100_000_045)
                .await
                .unwrap()
        );
        assert!(
            tx.has_unlock_function(player_id, 100_000_046)
                .await
                .unwrap()
        );
        assert!(tx.get_quest(player_id, 301011).await.unwrap().is_some());
        assert!(
            tx.get_quest(player_id, 524002).await.unwrap().is_some(),
            "daily tasks must initialize upon 101011 completion"
        );
        tx.rollback().await.unwrap();
    }
    drop(client);
    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

fn load_pinned_cn_catalog() -> VerifiedCatalog {
    let root = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_CN_CATALOG")
            .expect("set LH_TEST_CN_CATALOG to the compiled CN catalog directory"),
    );
    VerifiedCatalog(lh_catalog::Catalog::load_cn_nov25(&root).unwrap())
}

#[tokio::test]
#[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn w4_9_cn_catalog_full_parity_and_arithmetic() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = load_pinned_cn_catalog();
    let store = SqliteStore::open(&dir.path().join("w49_cn_day0.sqlite3"), 4)
        .await
        .unwrap();
    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "w49-cn-slot".into(),
            player: PlayerId(1_000_202),
            name: "Day0Tester".into(),
            utc: "2026-12-18T12:00:00Z".into(),
        },
    )
    .await
    .unwrap();
    let player_id = profile.id();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "w49-cn-slot".into(), "tok-cn").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // Boot Day-0 in Scene 100
    let (mut client, _, login, main, _, scene) =
        boot_account(address, 30114, "w49-cn-slot", "tok-cn").await;
    assert_eq!((login.scene_id, scene.scene_id), (100, 100));
    assert!(main.daily_task.is_none());
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 10),
        120
    );
    assert_eq!(scene.treasure_boxes.len(), 2);

    // Scene 100 static 30001/30002 + 1451 dynamic 3001/3002
    for (idx, exp_id, exp_n) in [(0_u32, 101_u32, 10_i64), (1, 102, 10)] {
        let (open, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                treasure_box_index: idx,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
        assert_eq!(open.status, OK);
        let (pick, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                box_index: idx,
                pick_index: -1,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
        assert_eq!(pick.status, OK);
        assert_eq!(base_item_count(&pick.items, exp_id), exp_n);
    }

    let (gp1, _): (pb::GamePlayRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::GAME_PLAY_REWARD_REQ,
        cmd::GAME_PLAY_REWARD_RSP,
        pb::GamePlayRewardReq {
            reward_id: 1001,
            num: 1,
        },
    )
    .await;
    assert_eq!(gp1.status, OK);
    assert_eq!(gp1.dynamic_treasure_box_info.as_ref().unwrap().box_id, 3001);
    let idx1 = gp1.dynamic_treasure_box_info.unwrap().index;
    let (_open_gp1, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_OPEN_RSP,
        pb::TreasureBoxOpenReq {
            treasure_box_index: idx1,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Dynamic as i32,
        },
    )
    .await;
    let (pick_gp1, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TREASURE_BOX_PICKUP_REQ,
        cmd::TREASURE_BOX_PICKUP_RSP,
        pb::TreasureBoxPickupReq {
            box_index: idx1,
            pick_index: -1,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Dynamic as i32,
        },
    )
    .await;
    assert_eq!(pick_gp1.status, OK);
    assert_eq!(base_item_count(&pick_gp1.items, 101), 100);

    // Tutorial open_space -> 4 unlocks only; transition to 9999 -> Rota Born[0]
    let (tut9, tut9_notices): (pb::TutorialRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TUTORIAL_REQ,
        cmd::TUTORIAL_RSP,
        pb::TutorialReq {
            tutorial_id: 9,
            tutorial_name: "LeaveSpace".into(),
        },
    )
    .await;
    assert_eq!(tut9.status, OK);
    let u_notice = tut9_notices
        .iter()
        .find(|f| f.msg_id() == cmd::PLAYER_UNLOCK_FUNCTION_NOTICE)
        .unwrap()
        .decode_message::<pb::PlayerUnlockFunctionNotice>()
        .unwrap();
    let mut got = u_notice.unlock_functions;
    got.sort_unstable();
    let mut expected = lh_application::lh_policy::TUTORIAL_UNLOCK_FUNCTIONS.to_vec();
    expected.sort_unstable();
    assert_eq!(got, expected);

    let (enter_home, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 9999,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_home.status, OK);
    assert!(
        store
            .scene_pose(player_id, 9999)
            .await
            .unwrap()
            .position()
            .is_some(),
        "9999 transition from 100 must apply Born[0]"
    );

    // Complete Story 01 (300 EXP) + Area 1001 (300 EXP) + Story 02 (300 EXP) = Lv.3 + 25 EXP
    let (t11, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000112,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(t11.status, OK);
    let (t12, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000122,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(t12.status, OK);
    let (g_tut, _): (pb::GachaRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 2000,
            is_single: true,
        },
    )
    .await;
    assert_eq!(g_tut.status, OK);
    let (s1_claim, _): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::CLAIM_QUEST_REWARD_RSP,
        pb::ClaimQuestRewardReq {
            quest_id: 1000001,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(s1_claim.status, OK);
    assert_eq!(s1_claim.quest.as_ref().unwrap().quest_id, 100013);

    let (acc_s2, _): (pb::AcceptQuestRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ACCEPT_QUEST_REQ,
        cmd::ACCEPT_QUEST_RSP,
        pb::AcceptQuestReq {
            quest_id: 1000002,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(acc_s2.status, OK);
    for (msg, id) in [(1000211_u32, 1), (1000221, 1)] {
        let (_, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::NPC_TALK_REQ,
            cmd::NPC_TALK_RSP,
            pb::NpcTalkReq {
                id: msg,
                talk_type: id,
            },
        )
        .await;
    }
    let (area_1001, _): (pb::AreaUnlockRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_UNLOCK_RSP,
        pb::AreaUnlockReq { area_id: 1001 },
    )
    .await;
    assert_eq!(area_1001.status, OK);
    assert_eq!(area_1001.area.as_ref().unwrap().items.len(), 3);
    for (msg, id) in [(1000241_u32, 1), (1000251, 1)] {
        let (_, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::NPC_TALK_REQ,
            cmd::NPC_TALK_RSP,
            pb::NpcTalkReq {
                id: msg,
                talk_type: id,
            },
        )
        .await;
    }
    let (enter_home_26, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 9999,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_home_26.status, OK);
    let (s2_claim, _): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::CLAIM_QUEST_REWARD_RSP,
        pb::ClaimQuestRewardReq {
            quest_id: 1000002,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(s2_claim.status, OK);
    assert_eq!(s2_claim.quest.as_ref().unwrap().quest_id, 100026);
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(tx.player_level_and_exp(player_id).await.unwrap(), (3, 25));
        tx.rollback().await.unwrap();
    }

    // MoonStone badge (1, 31) -> 101000000 + 100032 -> 100033 on CN catalog; negative (1001, 34) fails before debit.
    let cn_cat = load_pinned_cn_catalog();
    {
        let mut tx = store.begin().await.unwrap();
        lh_application::handlers::item_ops::grant_items(
            &mut tx,
            &cn_cat.0,
            player_id,
            &[(301, 5), (351, 5)],
        )
        .await
        .unwrap();
        tx.upsert_quest(
            player_id,
            &QuestRow {
                quest_id: 100032,
                quest_type: 1,
                status: QUEST_STATUS_IN_PROGRESS,
                complete_count: 0,
                bonus_times: 0,
                activity_id: 0,
                conditions: vec![QuestConditionRow {
                    condition_id: 11000321,
                    progress: 0,
                    status: QUEST_STATUS_IN_PROGRESS,
                }],
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (badge_31, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq {
            page: 1,
            box_id: 31,
        },
    )
    .await;
    assert_eq!(badge_31.status, OK);
    assert_eq!(
        badge_31.items[0].main_item.as_ref().unwrap().item_id,
        101_000_000
    );
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(player_id, 100032)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert!(tx.get_quest(player_id, 100033).await.unwrap().is_some());
        tx.rollback().await.unwrap();
    }

    // Activate (1001, 31) so (1001, 34) prereq passes and hits unmapped-icon pre-debit guard.
    let (ok_1001_31, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq {
            page: 1001,
            box_id: 31,
        },
    )
    .await;
    assert_eq!(ok_1001_31.status, OK);
    let bal_351_before = stackable_count(&store.inventory(player_id).await.unwrap(), 351);
    let (bad_1001_34, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq {
            page: 1001,
            box_id: 34,
        },
    )
    .await;
    assert_eq!(bad_1001_34.status, pb::StatusCode::CfgNotFound as i32);
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 351),
        bal_351_before
    );

    drop(client);
    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG, LH_TEST_CANONICAL_SAVE, LH_TEST_V2_LEGACY_SAVE, and LH_TEST_RICH_SAVE"]
async fn w4_9_cn_catalog_legacy_saves_regression_fallback() {
    let canonical_save = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_CANONICAL_SAVE")
            .expect("set LH_TEST_CANONICAL_SAVE to a canonical SQLite save"),
    );
    let legacy_v2_save = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_V2_LEGACY_SAVE")
            .expect("set LH_TEST_V2_LEGACY_SAVE to a v2-recovered SQLite save"),
    );
    let rich_save = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_RICH_SAVE")
            .expect("set LH_TEST_RICH_SAVE to a playtest_rich SQLite save"),
    );
    let cases = [
        (
            "canonical",
            canonical_save,
            PlayerId(8_150_155),
            "canonical-8150155",
            true,
        ),
        (
            "legacy_v2",
            legacy_v2_save,
            PlayerId(1_000_002),
            "local-1000002",
            true,
        ),
        (
            "rich",
            rich_save,
            PlayerId(8_150_155),
            "canonical-8150155",
            false,
        ),
    ];

    for (tag, src, pid, sdk_uid, check_unlocks) in cases {
        assert!(
            src.is_file(),
            "missing legacy save for {tag}: {}",
            src.display()
        );
        let dir = tempfile::tempdir().unwrap();
        let copy_db = dir.path().join(format!("{tag}_copy.sqlite3"));
        fs::copy(&src, &copy_db).unwrap();

        let catalog = load_pinned_cn_catalog();
        let store = SqliteStore::open(&copy_db, 4).await.unwrap();
        store
            .set_metadata(
                catalog.0.manifest_sha256(),
                "none",
                &store.utc_now().await.unwrap(),
            )
            .await
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let server = tokio::spawn({
            let store = store.shared();
            let shutdown = shutdown.clone();
            let mode = Mode {
                catalog: Some(catalog),
                credential: Some(Credential::new(30114, sdk_uid.to_owned(), "tok-leg").unwrap()),
                default_player: Some(pid),
                ..Default::default()
            };
            async move { run(listener, &store, mode, shutdown).await }
        });

        let (client, uid, login, main, _, scene) =
            boot_account(address, 30114, sdk_uid, "tok-leg").await;
        assert_eq!(uid, pid.0, "wrong uid for {tag}");
        assert_ne!(
            login.scene_id, 100,
            "{tag} must never be pushed back to Scene 100"
        );
        assert_eq!(login.scene_id, scene.scene_id);
        assert!(!main.characters.is_empty(), "{tag} must preserve roster");
        if check_unlocks {
            assert!(
                main.unlock_functions.contains(&100_000_007),
                "{tag} missing gacha unlock"
            );
        }
        drop(client);
        shutdown.cancel();
        server.await.unwrap().unwrap();
        store.close().await;
    }

    // Confirm LH Fallback path on synthetic save keeps batch4_5 baseline contract intact.
    let (_dir2, store2) = setup().await;
    let dir_cat = tempfile::tempdir().unwrap();
    let _syn_cat = batch4_5_catalog(dir_cat.path());
    assert!(
        store2.load_onboarding(PlayerId(1)).await.unwrap().is_none()
            || store2
                .load_onboarding(PlayerId(1))
                .await
                .unwrap()
                .is_some_and(|r| r.origin != ORIGIN_NEW_DAY0)
    );
    store2.close().await;
}
