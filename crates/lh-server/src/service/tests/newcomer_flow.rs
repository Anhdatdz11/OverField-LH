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
use lh_domain::progression::{
    QUEST_STATUS_COMPLETED, QUEST_STATUS_FINISH, QUEST_STATUS_IN_PROGRESS,
};
use prost::Message;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
use tokio::time::Duration;

async fn drain_notices(client: &mut Client) -> Vec<Frame> {
    client.drain().await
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
        posters: Vec::new(),
        pet_limit: 0,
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

/// Every function of the small catalog but the double jump and the ones the prologue opens.
fn initial_unlocks() -> Vec<u32> {
    UNLOCK_IDS
        .into_iter()
        .filter(|id| !matches!(id, 100_000_044..=100_000_046 | 101_000_000))
        .collect()
}

fn synthetic_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("synthetic_catalog");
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
    for id in [1_101, 1_102, 1_103, 1_104, 1_201, 1_202, 1_203, 1_204] {
        items.push(json!({"i_d": id, "new_bag_item_tag": 18}));
    }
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

    let initial_600_items: Vec<Value> = initial_unlocks()
        .into_iter()
        .map(|id| json!({"item_i_d": id, "item_min_count": 1, "item_max_count": 1}))
        .collect();
    add(
        "data/Reward.json",
        json!({
            "world_level_pool": {
                "datas": [
                    {"i_d": 1502010, "world_level_pool_group": [{"pool_i_d": 1502011}]},
                    {"i_d": 1502020, "world_level_pool_group": [{"pool_i_d": 1502021}]},
                    {"i_d": 1503010, "world_level_pool_group": [{"pool_i_d": 1503011}]},
                    {"i_d": 1503020, "world_level_pool_group": [{"pool_i_d": 1503021}]}
                ]
            },
            "reward_pool": {
                "datas": [
                    {"i_d": 1502011, "reward_pool_group": [{"reward_pool_group_i_d": 1015003}]},
                    {"i_d": 1502021, "reward_pool_group": [{"reward_pool_group_i_d": 1015004}]},
                    {"i_d": 1503011, "reward_pool_group": [{"reward_pool_group_i_d": 1015001}]},
                    {"i_d": 1503021, "reward_pool_group": [{"reward_pool_group_i_d": 1015002}]},
                    {"i_d": 600, "reward_pool_group": [{"reward_pool_group_i_d": 600}]},
                    {"i_d": 2010101, "reward_pool_group": [{"reward_pool_group_i_d": 2010101}]},
                    {"i_d": 2010102, "reward_pool_group": [{"reward_pool_group_i_d": 2010102}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 1015003, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 1015004, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 1015001, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 100, "item_max_count": 100}]},
                    {"i_d": 1015002, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 1000, "item_max_count": 1000}]},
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
                    {"i_d": 1, "need_exp": 375, "player_vitality": 120},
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
                    {"i_d": 1000002, "pre_story_unlock": 1000001, "lv_unlock": 1, "quest_i_d": 100021, "reward": 2010102},
                    {"i_d": 1000009, "pre_story_unlock": 1000002, "lv_unlock": 1, "quest_i_d": 100093}
                ]
            },
            "story_chapter": {
                "datas": [
                    {"i_d": 10000, "story_list": [1000001, 1000002, 1000009]}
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
            "quest_resource": {
                "datas": [{"i_d": 301011, "quest_resource_items": [
                    {"index": 1, "new_quest_resource_type": 1, "quest_resource_i_d": 11003, "scene_i_d": 1}
                ]}]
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
        "data/Flag.json",
        json!({"flag": {"datas": [
            {"i_d": 11003, "icon_i_d": 2, "scene_i_d": 1, "flag_group_info": [
                {"index": 1, "is_item_unlock": true, "relation_i_d": 110030}
            ]}
        ]}}),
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
                    {"i_d": 1, "item_i_d": 301, "unlock_i_d": 100},
                    {"i_d": 2, "item_i_d": 302, "unlock_i_d": 200},
                    {"i_d": 1001, "item_i_d": 351, "unlock_i_d": 100100}
                ]
            },
            "stone_unlock_data": {
                "datas": [
                    {
                        "i_d": 100,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 31, "icon_i_d": 100411, "string_i_d": 100411, "item_i_d": 301, "item_count": 1}
                        ]
                    },
                    {
                        "i_d": 200,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 1, "icon_i_d": 200111, "string_i_d": 200111, "item_i_d": 302, "item_count": 1},
                            {"box_i_d": 2, "icon_i_d": 200112, "string_i_d": 200112, "item_i_d": 302, "item_count": 1, "relate_box_i_ds": [1]}
                        ]
                    },
                    {
                        "i_d": 100100,
                        "stone_unlock_data_group_info": [
                            {"box_i_d": 31, "icon_i_d": 100100411, "string_i_d": 100100411, "item_i_d": 351, "item_count": 1},
                            {"box_i_d": 34, "icon_i_d": 100100421, "string_i_d": 100100421, "item_i_d": 351, "item_count": 3, "relate_box_i_ds": [31]}
                        ]
                    }
                ]
            }
        }),
    );

    add(
        "data/String_Simplified.json",
        json!({
            "string_item_text": {"datas": [
                {"i_d": 101, "text": ["金币", ""]},
                {"i_d": 101_000_000, "text": ["解锁二段跳", ""]}
            ]},
            "string_moon_stone_text": {"datas": [
                {"i_d": 100411, "text": ["二段跳", "二段跳", "SYSTEM", "解锁功能[二段跳]"]},
                {"i_d": 200111, "text": ["金币", "金币", "RESOURCE", "获得[金币]x5"]},
                {"i_d": 200112, "text": ["昆虫观察", "昆虫观察", "LIFE", "可以直接看见幸运结算的昆虫"]},
                {"i_d": 100100411, "text": ["金币", "金币", "RESOURCE", "获得[金币]x5"]},
                {"i_d": 100100421, "text": ["谜", "谜", "RESOURCE", "获得[没有的东西]x1"]}
            ]}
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

/// The one thing a chest shows, as (item, amount).
fn only_item(items: &[pb::ItemDetail]) -> (u32, i64) {
    let [item] = items else {
        panic!("one thing expected, got {items:?}")
    };
    let main = item.main_item.as_ref().expect("an item");
    let Some(pb::item_info::Item::BaseItem(base)) = &main.item else {
        panic!("a counted item expected, got {main:?}")
    };
    (base.item_id, base.num)
}

fn stackable_count(inv: &lh_application::state::Inventory, item_id: u32) -> i64 {
    inv.stackables
        .iter()
        .find(|s| s.item_id == item_id)
        .map_or(0, |s| s.count)
}

#[tokio::test]
async fn guide_space_to_first_world_on_a_small_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = synthetic_catalog(dir.path());
    let store = SqliteStore::open(&dir.path().join("flow_syn.sqlite3"), 4)
        .await
        .unwrap();
    let utc = "2026-12-18T12:00:00Z";
    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "flow-syn-1".into(),
            player: PlayerId(1_000_201),
            name: "FlowSyn".into(),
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
            credential: Some(Credential::new(30114, "flow-syn-1".into(), "tok-49").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // 1. Day-0 boot in Scene 100: starter vitality 10==120, zero unlocks, zero daily tasks, static 30001/30002 closed.
    let (mut client, _, _, main, _, scene) =
        boot_account(address, 30114, "flow-syn-1", "tok-49").await;
    assert_eq!(scene.scene_id, 100);
    assert!(
        main.daily_task.is_none(),
        "daily tasks stay closed before the prologue ends"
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

    // 2. The guide space chests hold 10 gold and 10 star stones, and give what they show.
    for (index, want) in [(0_u32, (101, 10)), (1, (102, 10))] {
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
        assert_eq!(only_item(&open.items), want);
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
        assert_eq!(pick.items.len(), 1);
        assert_eq!(pick.items[0].main_item, open.items[0].main_item);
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

    // 3. Each guide space battle drops its own chest once; a repeated packet repeats the answer.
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

    for (idx, want) in [(dyn1.index, (101, 100)), (dyn2.index, (101, 1_000))] {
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
        assert_eq!(only_item(&open.items), want);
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
        assert_eq!(pick.items.len(), open.items.len());
        assert!(notices.iter().any(|f| f.msg_id() == cmd::PACK_NOTICE));
    }
    let owned = store.inventory(player_id).await.unwrap();
    assert_eq!(
        [101, 102].map(|id| stackable_count(&owned, id)),
        [1_110, 10]
    );
    // 4. Leaving the guide space unlocks all of `InitialReward`, now and after a relog.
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
    let mut want_unlocks = initial_unlocks();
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
    let exp_pos = [24.153_701_8, -0.014_071_881_8, 9.597_48];
    let p = pose_9999.position().unwrap();
    assert!((p[0] - exp_pos[0]).abs() < 1e-4 && (p[2] - exp_pos[2]).abs() < 1e-4);

    // Move pose and verify relog preserves saved pose and the unlocks.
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
        boot_account(address, 30114, "flow-syn-1", "tok-49").await;
    let mut main2_unlocks = main2.unlock_functions.clone();
    main2_unlocks.sort_unstable();
    assert_eq!(main2_unlocks, want_unlocks);
    let saved_pose_9999 = store.scene_pose(player_id, 9999).await.unwrap();
    let sp = saved_pose_9999.position().unwrap();
    assert!((sp[0] - 1.23).abs() < 1e-3 && (sp[2] - (-4.56)).abs() < 1e-3);

    // 5. Story 01, area devices (which pay nothing themselves), then Story 02.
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
        let catalog_ref = synthetic_catalog(dir.path());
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

    let (area1001, _): (pb::AreaUnlockRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_UNLOCK_RSP,
        pb::AreaUnlockReq { area_id: 1001 },
    )
    .await;
    assert_eq!(area1001.status, OK);
    assert!(area1001.area.as_ref().unwrap().items.is_empty());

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

    // Accept and finish Story 02: 600 EXP is Lv.2 + 225, and condition 36 follows the level.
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
        assert_eq!(tx.player_level_and_exp(player_id).await.unwrap(), (2, 225));
        assert_eq!(
            tx.get_achieve(player_id, 60070001)
                .await
                .unwrap()
                .map(|a| a.finished),
            Some(true),
            "the Lv.2 achieve must complete"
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

    // 6. A star tree node gives what its text says.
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

    let (badge_p2b1, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq { page: 2, box_id: 1 },
    )
    .await;
    assert_eq!(badge_p2b1.status, OK);
    assert_eq!(base_item_count(&badge_p2b1.items, 101), 5);
    // `昆虫观察` is its own effect: it is paid for and gives no item.
    let (badge_p2b2, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq { page: 2, box_id: 2 },
    )
    .await;
    assert_eq!(badge_p2b2.status, OK);
    assert!(badge_p2b2.items.is_empty());
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 302),
        3
    );
    // A node that promises an unknown item stops before anything is spent.
    for (box_id, status) in [(31, OK), (34, pb::StatusCode::CfgNotFound as i32)] {
        let (rsp, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
            pb::AbilityBadgePageBoxActiveReq { page: 1001, box_id },
        )
        .await;
        assert_eq!(rsp.status, status);
    }
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 351),
        4
    );

    // 7. The first world: entering it starts an event, finishing the prologue (100093 here) opens
    // the photo wall, the wish tree and daily tasks.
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
            "daily tasks start with the end of the prologue"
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
async fn guide_space_to_story_two_on_the_game_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = load_pinned_cn_catalog();
    let store = SqliteStore::open(&dir.path().join("flow_cn_day0.sqlite3"), 4)
        .await
        .unwrap();
    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "flow-cn-slot".into(),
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
            credential: Some(Credential::new(30114, "flow-cn-slot".into(), "tok-cn").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // Boot Day-0 in Scene 100
    let (mut client, _, login, main, _, scene) =
        boot_account(address, 30114, "flow-cn-slot", "tok-cn").await;
    assert_eq!((login.scene_id, scene.scene_id), (100, 100));
    assert!(main.daily_task.is_none());
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 10),
        120
    );
    for (id, full) in [(115, 140), (116, 235)] {
        assert_eq!(
            stackable_count(&store.inventory(player_id).await.unwrap(), id),
            full
        );
    }
    assert_eq!(scene.treasure_boxes.len(), 2);

    let before = store.inventory(player_id).await.unwrap();
    for (idx, want) in [(0_u32, (101, 10)), (1, (102, 10))] {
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
        assert_eq!(only_item(&open.items), want);
        assert_eq!(pick.items.len(), 1);
    }

    for (reward_id, box_id, want) in [(1001, 3001, (101, 100)), (1002, 3002, (101, 1_000))] {
        let (gp, _): (pb::GamePlayRewardRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::GAME_PLAY_REWARD_REQ,
            cmd::GAME_PLAY_REWARD_RSP,
            pb::GamePlayRewardReq { reward_id, num: 1 },
        )
        .await;
        assert_eq!(gp.status, OK);
        assert_eq!(
            gp.dynamic_treasure_box_info.as_ref().unwrap().box_id,
            box_id
        );
        let idx = gp.dynamic_treasure_box_info.unwrap().index;
        let (open, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                treasure_box_index: idx,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Dynamic as i32,
            },
        )
        .await;
        let (pick, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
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
        assert_eq!(only_item(&open.items), want);
        assert_eq!(pick.items.len(), open.items.len());
    }
    let after = store.inventory(player_id).await.unwrap();
    assert_eq!(
        [101, 102].map(|id| stackable_count(&after, id) - stackable_count(&before, id)),
        [1_110, 10]
    );

    // Leaving the guide space unlocks every function `InitialReward` lists.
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
    assert_eq!(got.len(), 16);
    assert!(
        [100_000_009, 100_000_021, 100_000_037]
            .iter()
            .all(|id| got.contains(id))
    );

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

    // Story 01 and Story 02 pay 300 EXP each: Lv.2 + 225.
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
    assert!(area_1001.area.as_ref().unwrap().items.is_empty());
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
        assert_eq!(tx.player_level_and_exp(player_id).await.unwrap(), (2, 225));
        tx.rollback().await.unwrap();
    }

    // Star tree node (1, 31) gives the double jump, which moves the story on.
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

    // Node (1001, 34) adds one bag slot.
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
    let (slot_1001_34, _): (pb::AbilityBadgePageBoxActiveRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
        pb::AbilityBadgePageBoxActiveReq {
            page: 1001,
            box_id: 34,
        },
    )
    .await;
    assert_eq!(slot_1001_34.status, OK);
    assert_eq!(
        slot_1001_34.items[0].main_item.as_ref().unwrap().item_id,
        110_511_101
    );

    drop(client);
    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

/// Plays the first three chapters quest by quest. The game data ties most functions to the quest
/// that opens them; anything a new account gets earlier, later or twice shows up here.
#[tokio::test]
#[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn story_opens_each_function_where_the_game_data_says() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = load_pinned_cn_catalog();
    let data = load_pinned_cn_catalog().0;
    let store = SqliteStore::open(&dir.path().join("story_walk.sqlite3"), 4)
        .await
        .unwrap();
    let player = provision_blank_slot(
        &store,
        &data,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "story-walk".into(),
            player: PlayerId(1_000_203),
            name: "StoryWalker".into(),
            utc: "2026-12-18T12:00:00Z".into(),
        },
    )
    .await
    .unwrap()
    .id();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "story-walk".into(), "tok-walk").unwrap()),
            default_player: Some(player),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });
    let (mut client, ..) = boot_account(address, 30114, "story-walk", "tok-walk").await;

    let owned = async || {
        let mut tx = store.begin().await.unwrap();
        let mut ids = Vec::new();
        for id in UNLOCK_IDS {
            if tx.has_unlock_function(player, id).await.unwrap() {
                ids.push(id);
            }
        }
        tx.rollback().await.unwrap();
        ids
    };
    assert!(owned().await.is_empty(), "the guide space opens nothing");
    let (left, _): (pb::TutorialRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TUTORIAL_REQ,
        cmd::TUTORIAL_RSP,
        pb::TutorialReq {
            tutorial_id: 9,
            tutorial_name: "LeaveSpace".into(),
        },
    )
    .await;
    assert_eq!(left.status, OK);
    let mut before = owned().await;
    assert_eq!(before.len(), 16);
    assert!(before.contains(&100_000_035), "the wiki: mail opens here");

    let mut opened = Vec::new();
    let mut events = Vec::new();
    for chapter in data.rows("Story", "story_chapter").iter().take(3) {
        for story in chapter["story_list"].as_array().unwrap() {
            for quest_id in data.story_quest_chain(story.as_u64().unwrap() as u32) {
                let conditions = data
                    .quest_condition_ids(quest_id)
                    .into_iter()
                    .map(|condition_id| QuestConditionRow {
                        condition_id,
                        progress: 1,
                        status: QUEST_STATUS_COMPLETED,
                    })
                    .collect();
                let mut tx = store.begin().await.unwrap();
                tx.upsert_quest(
                    player,
                    &QuestRow {
                        quest_id,
                        quest_type: 1,
                        status: QUEST_STATUS_COMPLETED,
                        complete_count: 0,
                        bonus_times: 0,
                        activity_id: 0,
                        conditions,
                    },
                )
                .await
                .unwrap();
                tx.commit().await.unwrap();
                let (claim, _): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
                    &mut client,
                    cmd::CLAIM_QUEST_REWARD_REQ,
                    cmd::CLAIM_QUEST_REWARD_RSP,
                    pb::ClaimQuestRewardReq {
                        quest_id,
                        quest_type: 1,
                    },
                )
                .await;
                assert_eq!(claim.status, OK, "quest {quest_id}");
                let now = owned().await;
                let new: Vec<u32> = now
                    .iter()
                    .copied()
                    .filter(|id| !before.contains(id))
                    .collect();
                if !new.is_empty() {
                    opened.push((quest_id, new));
                }
                before = now;
                let mut tx = store.begin().await.unwrap();
                for event in [301_011_u32, 302_011, 303_011] {
                    if !events.iter().any(|&(_, seen)| seen == event)
                        && tx.get_quest(player, event).await.unwrap().is_some()
                    {
                        events.push((quest_id, event));
                    }
                }
                tx.rollback().await.unwrap();
            }
        }
    }
    println!("{opened:?} {events:?}");
    assert_eq!(
        opened,
        [
            (100_012, vec![100_000_007]),
            (100_022, vec![100_000_041, 101_000_002]),
            (100_031, vec![100_000_008]),
            (100_051, vec![100_000_026, 100_000_038, 100_000_039]),
            (100_098, vec![100_000_022]),
            // Events are in the quest's reward, the other three open with the prologue.
            (
                100_094,
                vec![100_000_031, 100_000_044, 100_000_045, 100_000_046]
            ),
            (101_066, vec![100_000_040, 100_000_043]),
            (101_132, vec![100_000_030]),
            (102_141, vec![100_000_033]),
        ]
    );
    assert_eq!(events.first(), Some(&(101_012, 301_011)));
    drop(client);

    // Login catch-up: an account that passed 1-6 before the game hall opened there gets it once.
    let late = provision_blank_slot(
        &store,
        &data,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "story-late".into(),
            player: PlayerId(1_000_204),
            name: "LateWalker".into(),
            utc: "2026-12-18T12:00:00Z".into(),
        },
    )
    .await
    .unwrap()
    .id();
    let mut tx = store.begin().await.unwrap();
    let row = tx.get_quest(player, 101_066).await.unwrap().unwrap();
    assert_eq!((row.status, row.complete_count), (QUEST_STATUS_FINISH, 1));
    tx.upsert_quest(late, &row).await.unwrap();
    for paid in [1, 0] {
        let grant = lh_application::newcomer::settle_story_unlocks_tx(&mut tx, &data, late)
            .await
            .unwrap();
        assert_eq!(grant.details.len(), paid);
    }
    assert!(tx.has_unlock_function(late, 100_000_043).await.unwrap());
    assert!(!tx.has_unlock_function(late, 100_000_046).await.unwrap());
    tx.rollback().await.unwrap();
    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG, LH_TEST_CANONICAL_SAVE, LH_TEST_V2_LEGACY_SAVE, and LH_TEST_RICH_SAVE"]
async fn imported_saves_skip_the_newcomer_rules() {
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

    // The small batch4_5 save is not a new account either.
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
