use super::*;
use crate::m1::pack_measurement::UNLOCK_IDS;
use lh_application::{
    handlers::{
        exploration::{ExplorationRepository, WorldChestPhase, WorldLootRule},
        fashion_and_appearance::FashionAppearanceReader,
        progression::{AchieveRow, ProgressionRepository},
    },
    onboarding::{BlankSlotSpec, ORIGIN_NEW_DAY0, provision_blank_slot},
    ports::{OsUidRandom, Repository, UnitOfWork},
};
use lh_catalog::{MANIFEST, sha256};
use prost::Message;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const DEFAULT_HEAD: u32 = 41_101;
const DEFAULT_PHONE_BACKGROUND: u32 = 8_000;
const DEFAULT_PHONE_CASE: u32 = 7_000;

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
                    {"key": "RiddleTreasureLimitCountEveryDay", "values": ["2"]},
                    {"key": "SceneTreasureExistTime", "values": ["60"]},
                    {"key": "Player_BattleBag_Max_Count", "values": ["30"]}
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
        json!({"i_d": 110, "new_bag_item_tag": 9}),
        json!({"i_d": 115, "new_bag_item_tag": 9}),
        json!({"i_d": 116, "new_bag_item_tag": 9}),
        json!({"i_d": 132, "new_bag_item_tag": 9}),
        json!({"i_d": 192, "new_bag_item_tag": 19, "quality": 3}),
        json!({"i_d": 1101, "new_bag_item_tag": 18, "quality": 1}),
        json!({"i_d": 1102, "new_bag_item_tag": 18, "quality": 2}),
        json!({"i_d": 1103, "new_bag_item_tag": 18, "quality": 3}),
        json!({"i_d": 1104, "new_bag_item_tag": 18, "quality": 4}),
        json!({"i_d": 1201, "new_bag_item_tag": 18, "quality": 1}),
        json!({"i_d": 1202, "new_bag_item_tag": 18, "quality": 2}),
        json!({"i_d": 1203, "new_bag_item_tag": 18, "quality": 3}),
        json!({"i_d": 1204, "new_bag_item_tag": 18, "quality": 4}),
        json!({"i_d": 2020, "new_bag_item_tag": 9}),
        json!({"i_d": 2050, "new_bag_item_tag": 9}),
        json!({"i_d": 2070, "new_bag_item_tag": 9}),
        json!({"i_d": 2071, "new_bag_item_tag": 9}),
        json!({"i_d": 2072, "new_bag_item_tag": 9}),
        json!({"i_d": 2073, "new_bag_item_tag": 9}),
        json!({"i_d": 2074, "new_bag_item_tag": 9}),
        json!({"i_d": 4050, "new_bag_item_tag": 31}),
        json!({"i_d": 5000, "new_bag_item_tag": 9}),
        json!({"i_d": 6001, "new_bag_item_tag": 9}),
        json!({"i_d": 7000, "relate_i_d": 7000, "new_bag_item_tag": 42}),
        json!({"i_d": 8000, "new_bag_item_tag": 39}),
        json!({"i_d": 41101, "new_bag_item_tag": 20}),
        json!({"i_d": 4200203, "relate_i_d": 4200203, "new_bag_item_tag": 21}),
        json!({"i_d": 4100121, "relate_i_d": 4100121, "new_bag_item_tag": 21}),
        json!({"i_d": 5041907, "relate_i_d": 5041907, "new_bag_item_tag": 34}),
        json!({"i_d": 1001001, "new_bag_item_tag": 2}),
    ];
    let mut player_unlocks = Vec::new();
    for id in UNLOCK_IDS {
        items.push(json!({"i_d": id, "new_bag_item_tag": 22}));
        player_unlocks.push(json!({"i_d": id, "item_i_d": id, "new_unlock_function_type": 0}));
    }
    add("data/Item.json", json!({"item": {"datas": items}}));
    add(
        "data/PlayerUnlock.json",
        json!({"player_unlock": {"datas": player_unlocks}}),
    );
    add(
        "data/Head.json",
        json!({"head": {"datas": [{"i_d": 41101, "head_i_d": 41101, "is_show": true}]}}),
    );
    add(
        "data/Phone.json",
        json!({"phone": {"datas": [{"i_d": 7000}]}}),
    );

    add(
        "data/Character.json",
        json!({
            "character": {"datas": [{
                "i_d": 101001, "hair_i_d": 0, "cloth_i_d": 0, "spell_i_ds": [101], "ex_spell_i_ds": []
            }]},
            "character_level_up_limit": {"datas": [{"i_d": 1, "level": 20}]}
        }),
    );

    add(
        "data/Weapon.json",
        json!({
            "weapon": {"datas": [{"i_d": 1001001, "quality": 1, "level_limit": 20}]},
            "weapon_level_up_limit": {"datas": [{"i_d": 1, "level": 20}]}
        }),
    );

    add(
        "data/Reward.json",
        json!({
            "world_level_pool": {
                "datas": [
                    {"i_d": 1012010, "world_level_pool_group": [{"pool_i_d": 1012010}]},
                    {"i_d": 1502010, "world_level_pool_group": [{"pool_i_d": 1502011}]},
                    {"i_d": 1502020, "world_level_pool_group": [{"pool_i_d": 1502021}]},
                    {"i_d": 1503010, "world_level_pool_group": [{"pool_i_d": 1503011}]},
                    {"i_d": 1503020, "world_level_pool_group": [{"pool_i_d": 1503021}]}
                ]
            },
            "reward_pool": {
                "datas": [
                    {"i_d": 1012010, "reward_pool_group": [{"reward_pool_group_i_d": 1000001}]},
                    {"i_d": 1502011, "reward_pool_group": [{"reward_pool_group_i_d": 1015003}]},
                    {"i_d": 1502021, "reward_pool_group": [{"reward_pool_group_i_d": 1015004}]},
                    {"i_d": 1503011, "reward_pool_group": [{"reward_pool_group_i_d": 1015001}]},
                    {"i_d": 1503021, "reward_pool_group": [{"reward_pool_group_i_d": 1015002}]},
                    {"i_d": 600, "reward_pool_group": [{"reward_pool_group_i_d": 600}]},
                    {"i_d": 2001, "reward_pool_group": [{"reward_pool_group_i_d": 2001}]},
                    {"i_d": 2002, "reward_pool_group": [{"reward_pool_group_i_d": 2002}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 1000001, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 1015003, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 1015004, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 1015001, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 100, "item_max_count": 100}]},
                    {"i_d": 1015002, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 1000, "item_max_count": 1000}]},
                    {"i_d": 600, "reward_item_pool_group": [{"item_i_d": 100000009, "item_min_count": 1, "item_max_count": 1}]},
                    {"i_d": 2001, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 2002, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10, "item_max_count": 10}]}
                ]
            }
        }),
    );

    add(
        "data/Level.json",
        json!({
            "player_level": {"datas": [{"i_d": 1, "need_exp": 375}]},
            "world_level": {
                "datas": (1..=6)
                    .map(|id| json!({"i_d": id, "level": id - 1, "monster_level": id * 16}))
                    .collect::<Vec<_>>()
            }
        }),
    );

    add(
        "data/Scene.json",
        json!({
            "scene": {"datas": [
                {"i_d": 100},
                {"i_d": 1, "new_scene_type": 1},
                {"i_d": 9999}
            ]}
        }),
    );

    let mut scene1_boxes = Vec::new();
    for idx in 0..=11_u32 {
        let box_id = match idx {
            4 => 101005,
            5 => 101006,
            6 => 101007,
            7 => 101008,
            8 => 101101,
            9 => 101102,
            10 => 101103,
            _ => 101001 + idx,
        };
        scene1_boxes.push(json!({"Index": idx, "ID": box_id}));
    }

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
                    "ID": 1,
                    "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}],
                    "CollectionTreasureInfos": scene1_boxes
                },
                {
                    "ID": 9999,
                    "Born": [{"Position": {"x": 24.1537018, "y": -0.0140718818, "z": 9.59748}, "Rotation": {"y": 44.356617}}]
                }
            ],
            "Dungeons": [
                {
                    "ID": 2000,
                    "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}],
                    "CollectionTreasureInfos": [{"Index": 4, "ID": 101005}, {"Index": 7, "ID": 101008}]
                }
            ]
        }),
    );

    add(
        "data/Dungeon.json",
        json!({
            "dungeon": {
                "datas": [{
                    "i_d": 2000,
                    "scene_i_d": 2000,
                    "world_i_d": 1,
                    "need_player_level": 1,
                    "monster_lv": 5,
                    "new_mission_type": 14,
                    "use_character_max_number": 3
                }]
            }
        }),
    );

    let mut tb_rows = vec![
        json!({"i_d": 30001, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 1}),
        json!({"i_d": 30002, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 1}),
        json!({"i_d": 2001, "new_treasure_box_type": 3}),
        json!({"i_d": 2002, "new_treasure_box_type": 3}),
    ];
    let mut coll_tb = vec![
        json!({"i_d": 30001, "refresh_time": [0]}),
        json!({"i_d": 30002, "refresh_time": [0]}),
    ];
    for id in [
        101001_u32, 101002, 101003, 101004, 101005, 101006, 101007, 101008, 101101, 101102, 101103,
        101104,
    ] {
        tb_rows.push(
            json!({"i_d": id, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 3}),
        );
        coll_tb.push(json!({"i_d": id, "refresh_time": [0]}));
    }
    add(
        "data/TreasureBox.json",
        json!({
            "treasure_box": {"datas": tb_rows},
            "collection_treasure_box": {"datas": coll_tb},
            "riddle_treasure_box": {
                "datas": [
                    {"i_d": 2001, "relate_i_d": 2001, "disappear": 5},
                    {"i_d": 2002, "relate_i_d": 2002, "disappear": 5}
                ]
            }
        }),
    );

    add(
        "data/Riddle.json",
        json!({
            "riddle": {
                "datas": [{
                    "i_d": 400001,
                    "scene_i_d": 1,
                    "new_gain_reward_type": 1,
                    "new_repeat_gain_reward_type": 1,
                    "reward_pool_i_d": 2001,
                    "repeat_reward_pool_i_d": 2002
                }]
            }
        }),
    );

    add(
        "data/Achieve.json",
        json!({
            "achieve": {
                "datas": [
                    {"i_d": 80100106, "count_param": 5, "new_achieve_condition": 119, "new_function_of_achievement": 18},
                    {"i_d": 80100108, "count_param": 1, "new_achieve_condition": 125, "new_function_of_achievement": 18},
                    {"i_d": 80100206, "count_param": 10, "new_achieve_condition": 119, "new_function_of_achievement": 18},
                    {"i_d": 80100207, "count_param": 1, "new_achieve_condition": 139, "new_function_of_achievement": 18},
                    {"i_d": 80100301, "count_param": 1, "new_achieve_condition": 79, "new_function_of_achievement": 18}
                ]
            }
        }),
    );

    add(
        "data/Activity.json",
        json!({
            "activity": {
                "datas": [{
                    "i_d": 1001,
                    "opening_time": "2025-04-01 05:00:00",
                    "activity_i_d": 1001
                }]
            }
        }),
    );

    add(
        "data/ActivityQuest.json",
        json!({
            "activity_quest": {
                "datas": [{
                    "i_d": 1001,
                    "activity_quest_reward_i_d": 1001,
                    "activity_quest_achieve_items": [
                        {
                            "days": 1,
                            "achieve_i_d": 80100106,
                            "activity_quest_item": [{"item_i_d": 101, "item_num": 350}, {"item_i_d": 6001, "item_num": 2}]
                        },
                        {
                            "days": 1,
                            "achieve_i_d": 80100108,
                            "activity_quest_item": [{"item_i_d": 102, "item_num": 10}, {"item_i_d": 6001, "item_num": 2}]
                        },
                        {
                            "days": 2,
                            "achieve_i_d": 80100206,
                            "activity_quest_item": [{"item_i_d": 101, "item_num": 450}, {"item_i_d": 6001, "item_num": 2}]
                        },
                        {
                            "days": 2,
                            "achieve_i_d": 80100207,
                            "activity_quest_item": [{"item_i_d": 104, "item_num": 1}, {"item_i_d": 6001, "item_num": 2}]
                        },
                        {
                            "days": 3,
                            "achieve_i_d": 80100301,
                            "activity_quest_item": [{"item_i_d": 101, "item_num": 500}, {"item_i_d": 6001, "item_num": 2}]
                        }
                    ]
                }]
            },
            "activity_quest_reward": {
                "datas": [{
                    "i_d": 1001,
                    "activity_quest_reward_item": [
                        {"index": 1, "condition_item_i_d": 6001, "condition_item_num": 6, "reward_item_i_d": 104, "reward_item_num": 1}
                    ]
                }]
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
async fn new_account_looks_hidden_chests_riddles_and_support_event() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = synthetic_catalog(dir.path());
    let store = SqliteStore::open(&dir.path().join("chests_syn.sqlite3"), 4)
        .await
        .unwrap();
    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "chests-syn-1".into(),
            player: PlayerId(1_000_301),
            name: "ChestsTester".into(),
            utc: "2026-12-18T14:00:00Z".into(),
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
            credential: Some(Credential::new(30114, "chests-syn-1".into(), "tok-50").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // 1. Day-0 first login auto-provisions Fei avatar (41101), Sky wallpaper (8000), phone case (7000), and real create_time > 0.
    let (mut client, _, login, main, _, _) =
        boot_account(address, 30114, "chests-syn-1", "tok-50").await;
    assert_eq!(login.scene_id, 100);
    assert_eq!(main.head, DEFAULT_HEAD);
    assert_eq!(main.phone_background, DEFAULT_PHONE_BACKGROUND);
    assert_eq!(main.phone_case, DEFAULT_PHONE_CASE);
    assert!(
        main.create_time > 0,
        "Day-0 account must record real Unix create_time"
    );
    assert!(
        store
            .unlocked_heads(player_id)
            .await
            .unwrap()
            .contains(&DEFAULT_HEAD)
    );
    let inv = store.inventory(player_id).await.unwrap();
    assert_eq!(stackable_count(&inv, DEFAULT_HEAD), 1);
    assert_eq!(stackable_count(&inv, DEFAULT_PHONE_BACKGROUND), 1);
    assert_eq!(stackable_count(&inv, DEFAULT_PHONE_CASE), 1);

    // 2. Every hidden chest of the first world shows one thing, gives that thing, and opens once.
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

    for box_index in [4_u32, 6, 7, 10] {
        let open: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    treasure_box_index: box_index,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                },
            )
            .await;
        assert_eq!(open.status, OK);
        assert_eq!(open.items.len(), 1);
        let (pick, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                box_index,
                pick_index: 0,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
        assert_eq!(pick.status, OK);
        assert_eq!(
            pick.items[0].main_item.as_ref().unwrap().item_id,
            open.items[0].main_item.as_ref().unwrap().item_id
        );

        // A one-time chest cannot be reopened.
        let reopen: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    treasure_box_index: box_index,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                },
            )
            .await;
        assert_ne!(reopen.status, OK);
    }

    // Dungeon 2000 places the same chest templates under its own rules.
    let (enter_dg, _): (pb::DungeonEnterRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::DUNGEON_ENTER_REQ,
        cmd::DUNGEON_ENTER_RSP,
        pb::DungeonEnterReq {
            dungeon_id: 2000,
            char1: 101001,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_dg.status, OK);
    let (fin_dg, _): (pb::DungeonFinishRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::DUNGEON_FINISH_REQ,
        cmd::DUNGEON_FINISH_RSP,
        pb::DungeonFinishReq {},
    )
    .await;
    assert_eq!(fin_dg.status, OK);
    let dg_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                treasure_box_index: 7,
                loc_type: pb::TreasureBoxLocType::Dungeon as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
    assert_eq!(dg_open.status, OK);
    assert!(!dg_open.items.is_empty());
    let (exit_dg, _): (pb::DungeonExitRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::DUNGEON_EXIT_REQ,
        cmd::DUNGEON_EXIT_RSP,
        pb::DungeonExitReq {
            is_force_exit: true,
        },
    )
    .await;
    assert_eq!(exit_dg.status, OK);

    // 3. Riddle 2001/2002 within daily quota -> 192x10 (CatalogPoolV1); over quota -> RiddleQuotaFallbackV1.
    // Also backdate Staged dynamic chest deadline before reconnect and confirm 1016 retains it!
    let mut staged_box_index = 0_u32;
    for attempt in 0..3_u32 {
        let _: (pb::RiddleStateUpdateRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::RIDDLE_STATE_UPDATE_REQ,
            cmd::RIDDLE_STATE_UPDATE_RSP,
            pb::RiddleStateUpdateReq {
                riddle_id: 400001,
                battle_state: 2,
                is_win: false,
            },
        )
        .await;
        let (win, _): (pb::RiddleStateUpdateRsp, Vec<Frame>) = send_collecting(
            &mut client,
            cmd::RIDDLE_STATE_UPDATE_REQ,
            cmd::RIDDLE_STATE_UPDATE_RSP,
            pb::RiddleStateUpdateReq {
                riddle_id: 400001,
                battle_state: 1,
                is_win: true,
            },
        )
        .await;
        assert_eq!(win.status, OK);
        let box_info = win.dynamic_treasure_box_base_info.unwrap();
        if attempt < 2 {
            let mut tx = store.begin().await.unwrap();
            let row = tx
                .load_treasure_box(
                    player_id,
                    1,
                    pb::TreasureBoxLocType::Scene as i32,
                    pb::TreasureBoxType::Dynamic as i32,
                    box_info.index,
                )
                .await
                .unwrap()
                .unwrap();
            let roll = row.dynamic.unwrap();
            assert_eq!(roll.rule, WorldLootRule::CatalogPoolV1);
            assert_eq!(roll.phase, WorldChestPhase::Staged);
            tx.rollback().await.unwrap();

            if attempt == 0 {
                let (open, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
                    &mut client,
                    cmd::TREASURE_BOX_OPEN_REQ,
                    cmd::TREASURE_BOX_OPEN_RSP,
                    pb::TreasureBoxOpenReq {
                        treasure_box_index: box_info.index,
                        loc_type: pb::TreasureBoxLocType::Scene as i32,
                        box_type: pb::TreasureBoxType::Dynamic as i32,
                    },
                )
                .await;
                assert_eq!(base_item_count(&open.items, 192), 10);
                let (pick, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
                    &mut client,
                    cmd::TREASURE_BOX_PICKUP_REQ,
                    cmd::TREASURE_BOX_PICKUP_RSP,
                    pb::TreasureBoxPickupReq {
                        box_index: box_info.index,
                        pick_index: -1,
                        loc_type: pb::TreasureBoxLocType::Scene as i32,
                        box_type: pb::TreasureBoxType::Dynamic as i32,
                    },
                )
                .await;
                assert_eq!(base_item_count(&pick.items, 192), 10);
            } else {
                // Leave attempt 1 Staged and expire next_refresh_time before reconnect.
                staged_box_index = box_info.index;
                let mut tx = store.begin().await.unwrap();
                let mut r = tx
                    .load_treasure_box(
                        player_id,
                        1,
                        pb::TreasureBoxLocType::Scene as i32,
                        pb::TreasureBoxType::Dynamic as i32,
                        staged_box_index,
                    )
                    .await
                    .unwrap()
                    .unwrap();
                r.next_refresh_time = 1;
                tx.upsert_treasure_box(player_id, &r).await.unwrap();
                tx.commit().await.unwrap();
            }
        } else {
            let mut tx = store.begin().await.unwrap();
            let row = tx
                .load_treasure_box(
                    player_id,
                    1,
                    pb::TreasureBoxLocType::Scene as i32,
                    pb::TreasureBoxType::Dynamic as i32,
                    box_info.index,
                )
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                row.dynamic.unwrap().rule,
                WorldLootRule::RiddleQuotaFallbackV1
            );
            tx.rollback().await.unwrap();
        }
    }

    // Reconnect while staged_box_index has past next_refresh_time: 1016 MUST still include it with future deadline,
    // and 1745/1747 succeeds!
    drop(client);
    let (mut client, _, _, _, _, scene_relog) =
        boot_account(address, 30114, "chests-syn-1", "tok-50").await;
    let staged_entry = scene_relog
        .treasure_boxes
        .iter()
        .find(|b| b.index == staged_box_index)
        .expect("Staged dynamic chest must stay visible in 1016 across reconnect");
    assert_eq!(staged_entry.state, pb::TreasureBoxState::Close as i32);
    assert!(staged_entry.next_refresh_time > 0);
    let (open_staged, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_OPEN_RSP,
        pb::TreasureBoxOpenReq {
            treasure_box_index: staged_box_index,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Dynamic as i32,
        },
    )
    .await;
    assert_eq!(open_staged.status, OK);
    assert_eq!(base_item_count(&open_staged.items, 192), 10);
    let (pick_staged, _): (pb::TreasureBoxPickupRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TREASURE_BOX_PICKUP_REQ,
        cmd::TREASURE_BOX_PICKUP_RSP,
        pb::TreasureBoxPickupReq {
            box_index: staged_box_index,
            pick_index: 0,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Dynamic as i32,
        },
    )
    .await;
    assert_eq!(pick_staged.status, OK);
    assert_eq!(base_item_count(&pick_staged.items, 192), 10);

    // 4. ActivityQuest 1001 (`菲的新人支援`): Day 1 (80100106) and Day 2 (80100206/80100207) claim via param=day,
    // update 6001 progress bar, emit 1990 reward_achieve, reject duplicates & uncompleted Day 3, and claim progress tier 1.
    {
        let mut tx = store.begin().await.unwrap();
        for (aid, count) in [(80100106_u32, 5_u64), (80100206, 10), (80100207, 1)] {
            tx.upsert_achieve(
                player_id,
                &AchieveRow {
                    achieve_id: aid,
                    count,
                    finished: true,
                    finish_time: 1_797_603_000,
                    rewarded: false,
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    let (day1_rsp, day1_notices): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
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
    assert_eq!(day1_rsp.status, OK);
    assert_eq!(base_item_count(&day1_rsp.rewards, 101), 350);
    assert_eq!(base_item_count(&day1_rsp.rewards, 6001), 2);
    let qn1 = day1_notices
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_QUEST_DATA_NOTICE)
        .unwrap()
        .decode_message::<pb::ActivityQuestDataNotice>()
        .unwrap();
    assert!(qn1.info[0].reward_achieve.contains(&80100106));
    assert!(!qn1.info[0].reward_achieve.contains(&80100108));

    // Duplicate Day 1 claim must fail (no unclaimed finished tasks left on Day 1).
    let (day1_dup, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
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
    assert_eq!(day1_dup.status, pb::StatusCode::AlreadyGotReward as i32);

    // Day 2 claims BOTH 80100206 (101x450 + 6001x2) and 80100207 (104x1 + 6001x2) together -> 6001 reaches 6!
    let (day2_rsp, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 2,
            is_progress: false,
        },
    )
    .await;
    assert_eq!(day2_rsp.status, OK);
    assert_eq!(base_item_count(&day2_rsp.rewards, 6001), 4);
    assert_eq!(base_item_count(&day2_rsp.rewards, 104), 1);
    assert_eq!(
        stackable_count(&store.inventory(player_id).await.unwrap(), 6001),
        6
    );

    // Negative: Day 3 has no completed achieve -> NotEligible; unknown Day 99 -> CfgNotFound.
    let (day3_unmet, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 3,
            is_progress: false,
        },
    )
    .await;
    assert_ne!(day3_unmet.status, OK);
    let (day99_missing, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 99,
            is_progress: false,
        },
    )
    .await;
    assert_eq!(day99_missing.status, pb::StatusCode::CfgNotFound as i32);

    // Now progress tier 1 (requires 6001 >= 6) succeeds cleanly.
    let (prog1, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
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
    assert_eq!(prog1.status, OK);
    assert_eq!(base_item_count(&prog1.rewards, 104), 1);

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
#[ignore = "requires LH_TEST_CN_CATALOG (optional: LH_TEST_V2_LEGACY_SAVE, LH_TEST_CANONICAL_SAVE)"]
async fn opened_chests_stay_opened_on_the_game_catalog() {
    // Part A: Disposable copy of v2 legacy save recovers 12 legacy chests idempotently and never overwrites profile/existing chests.
    if let Some(legacy_src) =
        std::env::var_os("LH_TEST_V2_LEGACY_SAVE").map(std::path::PathBuf::from)
    {
        assert!(
            legacy_src.is_file(),
            "missing v2 legacy save: {}",
            legacy_src.display()
        );
        let dir_ai = tempfile::tempdir().unwrap();
        let copy_ai = dir_ai.path().join("legacy_v2_chests.sqlite3");
        fs::copy(&legacy_src, &copy_ai).unwrap();

        let catalog = load_pinned_cn_catalog();
        let store_ai = SqliteStore::open(&copy_ai, 4).await.unwrap();
        let orig_ai_player = store_ai.player(PlayerId(1_000_002)).await.unwrap();
        store_ai
            .set_metadata(
                catalog.0.manifest_sha256(),
                "none",
                &store_ai.utc_now().await.unwrap(),
            )
            .await
            .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let server = tokio::spawn({
            let store = store_ai.shared();
            let shutdown = shutdown.clone();
            let mode = Mode {
                catalog: Some(catalog),
                credential: Some(Credential::new(30114, "local-1000002".into(), "tok-ai").unwrap()),
                default_player: Some(PlayerId(1_000_002)),
                ..Default::default()
            };
            async move { run(listener, &store, mode, shutdown).await }
        });

        let (mut client_ai, _, _, _, _, _) =
            boot_account(address, 30114, "local-1000002", "tok-ai").await;
        // Original legacy profile fields remain untouched.
        let after_ai_player = store_ai.player(PlayerId(1_000_002)).await.unwrap();
        assert_eq!(after_ai_player.head_id, orig_ai_player.head_id);
        assert_eq!(
            after_ai_player.phone_background_id,
            orig_ai_player.phone_background_id
        );
        assert_eq!(
            after_ai_player.create_time_epoch,
            orig_ai_player.create_time_epoch
        );

        // Confirm import receipt + 6 static rows + 6 dyn_box effect records.
        {
            let mut tx = store_ai.begin().await.unwrap();
            assert!(
                tx.has_import_receipt(PlayerId(1_000_002), "treasure_box", 1)
                    .await
                    .unwrap()
            );
            for (sc, idx) in [(100_u32, 0_u32), (100, 1), (1, 0), (1, 7), (1, 10), (1, 14)] {
                assert!(
                    tx.load_treasure_box(
                        PlayerId(1_000_002),
                        sc,
                        pb::TreasureBoxLocType::Scene as i32,
                        pb::TreasureBoxType::Static as i32,
                        idx,
                    )
                    .await
                    .unwrap()
                    .unwrap()
                    .opened,
                    "legacy chest scene:{sc}:{idx} must be recovered as opened"
                );
            }
            assert_eq!(
                tx.count_onboarding_effects_with_prefix(
                    PlayerId(1_000_002),
                    1,
                    "legacy_v2_dyn_box:"
                )
                .await
                .unwrap(),
                6
            );
            tx.rollback().await.unwrap();
        }

        // Enter Scene 1: recovered scene:1:7 (101008) & scene:1:10 (101103) CANNOT reopen, while unopened scene:1:4 (101005) still holds one item.
        let (enter_s1, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
            &mut client_ai,
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(enter_s1.status, OK);
        for already_idx in [7_u32, 10] {
            let (blocked, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
                &mut client_ai,
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    treasure_box_index: already_idx,
                    loc_type: pb::TreasureBoxLocType::Scene as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                },
            )
            .await;
            assert_eq!(blocked.status, pb::StatusCode::TreasureBoxNotExist as i32);
        }
        let (open_4, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
            &mut client_ai,
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                treasure_box_index: 4,
                loc_type: pb::TreasureBoxLocType::Scene as i32,
                box_type: pb::TreasureBoxType::Static as i32,
            },
        )
        .await;
        assert_eq!(open_4.status, OK);
        assert_eq!(open_4.items.len(), 1);

        drop(client_ai);
        // Relog idempotency check.
        let (client_ai2, _, _, _, _, _) =
            boot_account(address, 30114, "local-1000002", "tok-ai").await;
        drop(client_ai2);
        shutdown.cancel();
        server.await.unwrap().unwrap();
        store_ai.close().await;
    }

    // Part B: Disposable copy of canonical save stays intact (head 9020, wallpaper 8070, create_time 1744373689).
    if let Some(canonical_src) =
        std::env::var_os("LH_TEST_CANONICAL_SAVE").map(std::path::PathBuf::from)
    {
        assert!(
            canonical_src.is_file(),
            "missing canonical save: {}",
            canonical_src.display()
        );
        let dir_anh = tempfile::tempdir().unwrap();
        let copy_anh = dir_anh.path().join("canonical_chests.sqlite3");
        fs::copy(&canonical_src, &copy_anh).unwrap();
        let store_anh = SqliteStore::open(&copy_anh, 4).await.unwrap();
        let p_anh = store_anh.player(PlayerId(8_150_155)).await.unwrap();
        assert_eq!(
            (
                p_anh.head_id,
                p_anh.phone_background_id,
                p_anh.phone_case_id,
                p_anh.create_time_epoch
            ),
            (9020, 8070, 7000, 1_744_373_689)
        );
        store_anh.close().await;
    }

    // Part C: Fresh new_day0 slot on pinned CN Nov25 catalog.
    let dir_cn = tempfile::tempdir().unwrap();
    let cn_cat = load_pinned_cn_catalog();
    let store_cn = SqliteStore::open(&dir_cn.path().join("day0_chests.sqlite3"), 4)
        .await
        .unwrap();
    let profile = provision_blank_slot(
        &store_cn,
        &cn_cat.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "chests-cn-day0".into(),
            player: PlayerId(1_000_302),
            name: "Day0Chests".into(),
            utc: "2026-12-18T14:00:00Z".into(),
        },
    )
    .await
    .unwrap();
    let pid = profile.id();
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let shut2 = CancellationToken::new();
    let srv2 = tokio::spawn({
        let store = store_cn.shared();
        let shutdown = shut2.clone();
        let mode = Mode {
            catalog: Some(cn_cat),
            credential: Some(Credential::new(30114, "chests-cn-day0".into(), "tok-cn").unwrap()),
            default_player: Some(pid),
            ..Default::default()
        };
        async move { run(listener2, &store, mode, shutdown).await }
    });

    let (mut cli, _, login, main, _, _) =
        boot_account(addr2, 30114, "chests-cn-day0", "tok-cn").await;
    assert_eq!(login.scene_id, 100);
    assert_eq!(
        (main.head, main.phone_background, main.phone_case),
        (DEFAULT_HEAD, DEFAULT_PHONE_BACKGROUND, DEFAULT_PHONE_CASE)
    );
    assert!(main.create_time > 0);
    assert!(
        store_cn
            .unlocked_heads(pid)
            .await
            .unwrap()
            .contains(&DEFAULT_HEAD)
    );
    {
        let mut tx = store_cn.begin().await.unwrap();
        assert_eq!(
            tx.load_onboarding(pid).await.unwrap().unwrap().origin,
            ORIGIN_NEW_DAY0
        );
        tx.rollback().await.unwrap();
    }

    // Complete 80100106 (Day 1) & 80100206/80100207 (Day 2) and claim via ActivityQuestReward 1991 on CN catalog.
    {
        let mut tx = store_cn.begin().await.unwrap();
        for (aid, count) in [(80100106_u32, 5_u64), (80100206, 10), (80100207, 1)] {
            tx.upsert_achieve(
                pid,
                &AchieveRow {
                    achieve_id: aid,
                    count,
                    finished: true,
                    finish_time: 1_797_603_000,
                    rewarded: false,
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }
    let (cn_day1, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 1,
            is_progress: false,
        },
    )
    .await;
    assert_eq!(cn_day1.status, OK);
    assert_eq!(base_item_count(&cn_day1.rewards, 6001), 2);
    let (cn_day2, _): (pb::ActivityQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_QUEST_REWARD_RSP,
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 2,
            is_progress: false,
        },
    )
    .await;
    assert_eq!(cn_day2.status, OK);
    assert_eq!(base_item_count(&cn_day2.rewards, 6001), 4);
    assert_eq!(
        stackable_count(&store_cn.inventory(pid).await.unwrap(), 6001),
        6
    );

    // Hidden chests of the first world.
    let (e_s1, _): (pb::ChangeSceneChannelRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(e_s1.status, OK);
    for idx in [4_u32, 6, 7, 10] {
        let (open, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
            &mut cli,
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
        assert_eq!(open.items.len(), 1);
    }

    let (enter_dg_cn, _): (pb::DungeonEnterRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::DUNGEON_ENTER_REQ,
        cmd::DUNGEON_ENTER_RSP,
        pb::DungeonEnterReq {
            dungeon_id: 2000,
            char1: 101001,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enter_dg_cn.status, OK);
    let (fin_dg_cn, _): (pb::DungeonFinishRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::DUNGEON_FINISH_REQ,
        cmd::DUNGEON_FINISH_RSP,
        pb::DungeonFinishReq {},
    )
    .await;
    assert_eq!(fin_dg_cn.status, OK);
    let (dg_open_cn, _): (pb::TreasureBoxOpenRsp, Vec<Frame>) = send_collecting(
        &mut cli,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_OPEN_RSP,
        pb::TreasureBoxOpenReq {
            treasure_box_index: 7,
            loc_type: pb::TreasureBoxLocType::Dungeon as i32,
            box_type: pb::TreasureBoxType::Static as i32,
        },
    )
    .await;
    assert_eq!(dg_open_cn.status, OK);
    assert!(!dg_open_cn.items.is_empty());

    drop(cli);
    shut2.cancel();
    srv2.await.unwrap().unwrap();
    store_cn.close().await;
}
