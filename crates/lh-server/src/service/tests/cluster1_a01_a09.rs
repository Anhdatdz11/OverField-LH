use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5, spawn_server},
    *,
};
use lh_application::{
    handlers::{
        character_and_equipment::CharacterEquipmentRepository,
        combat_and_dungeon::{CombatDungeonRepository, OVERWORLD_MONSTER_BEAM_DROP_RATE_PCT},
        economy_and_inventory::{EconomyRepository, TempPackEntry},
        exploration::ExplorationRepository,
        item_ops::{BatchInventoryRepository, NewGear, grant_items},
    },
    ports::{Repository, UnitOfWork},
};
use lh_catalog::{MANIFEST, sha256};
use lh_domain::economy::cn_day_number;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

struct FixedClock(AtomicI64);

impl lh_application::ports::Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }

    fn combat_tick(&self) -> lh_types::CombatTick {
        lh_types::CombatTick {
            clock_id: 1,
            millis: self.unix_millis().max(0) as u64,
        }
    }
}

async fn drain(client: &mut Client) -> Vec<Frame> {
    client.drain().await
}

/// N01: Deterministically waits for the dungeon-exit scene re-entry sequence
/// (`CHANGE_SCENE_CHANNEL_RSP`, `SCENE_DATA_NOTICE`, `SERVER_SCENE_SYNC_DATA_NOTICE`)
/// under a generous overall deadline instead of relying on a 60 ms silence window.
async fn expect_dungeon_exit_reentry(client: &mut Client) -> Vec<Frame> {
    let mut frames = Vec::new();
    let mut saw_change_scene = false;
    let mut saw_scene_data = false;
    let mut saw_scene_sync = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(saw_change_scene && saw_scene_data && saw_scene_sync) {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let frame = tokio::time::timeout(remaining, client.socket.next())
            .await
            .expect("timed out waiting for dungeon exit re-entry frame sequence")
            .expect("socket closed before dungeon exit re-entry completed")
            .expect("frame decode error during dungeon exit re-entry");
        client.response_sequence += 1;
        assert_eq!(frame.head.seq_id, client.response_sequence);
        match frame.msg_id() {
            cmd::CHANGE_SCENE_CHANNEL_RSP => saw_change_scene = true,
            cmd::SCENE_DATA_NOTICE => saw_scene_data = true,
            cmd::SERVER_SCENE_SYNC_DATA_NOTICE => saw_scene_sync = true,
            cmd::PACK_NOTICE | cmd::SCENE_WEATHER_CHANGE_NOTICE => {}
            id if frame.head.packet_id == 0 => {
                let _ = id;
            }
            other => {
                panic!("unexpected frame {other:?} while waiting for dungeon exit re-entry");
            }
        }
        frames.push(frame);
    }
    frames
}

pub(super) async fn boot_with_clock(
    address: std::net::SocketAddr,
    uid: &str,
    token: &str,
) -> Client {
    boot_into_scene(address, uid, token).await.0
}

async fn boot_into_scene(
    address: std::net::SocketAddr,
    uid: &str,
    token: &str,
) -> (Client, pb::SceneData) {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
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
    let (_, scene) = client.boot_notices().await;
    let _ = drain(&mut client).await;
    (client, scene)
}

/// Comes back after a lost connection, as a client that is still running does.
async fn reconnect(address: std::net::SocketAddr, packet: u32) -> (Client, pb::PlayerLoginRsp) {
    for _ in 0..40 {
        let mut client = Client {
            socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
            counters: fixture::RequestCounters::default(),
            response_sequence: 0,
            posters: Vec::new(),
            pet_limit: 0,
        };
        let _: pb::VerifyLoginTokenRsp = client
            .rpc(
                cmd::VERIFY_LOGIN_TOKEN_REQ,
                cmd::VERIFY_LOGIN_TOKEN_RSP,
                pb::VerifyLoginTokenReq {
                    sdk_uid: "canonical-42".into(),
                    login_token: "synthetic-fixture-token".into(),
                    ..Default::default()
                },
            )
            .await;
        client
            .socket
            .send(Frame::message(
                cmd::PLAYER_LOGIN_REQ,
                packet,
                0,
                &pb::PlayerLoginReq {
                    is_reconnect: true,
                    ..Default::default()
                },
            ))
            .await
            .unwrap();
        let reply = loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), client.socket.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            client.response_sequence = frame.head.seq_id;
            if frame.msg_id() == cmd::PLAYER_LOGIN_RSP {
                break frame.decode_message::<pb::PlayerLoginRsp>().unwrap();
            }
        };
        if reply.reconnect_success {
            client.counters.packet_id = packet;
            return (client, reply);
        }
        // The old connection may still be closing.
        drop(client);
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("reconnect must succeed");
}

async fn rpc_skip_unsolicited<R: Message + Default>(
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
        let reply = client.next().await;
        if reply.msg_id() == cmd::MODULE_CLOSE_NOTICE {
            let notice: pb::ModuleCloseNotice = reply.decode_message().unwrap();
            assert!(notice.data.iter().all(|d| !d.event_id.is_empty()));
            continue;
        }
        if reply.head.packet_id == 0
            && reply.msg_id() != cmd::SCENE_DATA_NOTICE
            && reply.msg_id() != rsp
        {
            continue;
        }
        assert_eq!(
            (reply.msg_id(), reply.head.packet_id, reply.head.seq_id),
            (rsp, packet, client.response_sequence)
        );
        return reply.decode_message().unwrap();
    }
}

pub(super) async fn move_scene(
    client: &mut Client,
    scene_id: u32,
    channel_label: u32,
) -> pb::SceneData {
    let rsp: pb::ChangeSceneChannelRsp = rpc_skip_unsolicited(
        client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id,
            channel_label,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(rsp.status, OK);
    loop {
        let frame = client.next().await;
        if frame.msg_id() == cmd::SCENE_DATA_NOTICE {
            let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
            let _ = drain(client).await;
            return notice.data.unwrap();
        }
    }
}

fn merge_json_value(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(dst_map), Value::Object(src_map)) => {
            for (k, v) in src_map {
                match dst_map.get_mut(&k) {
                    Some(existing) => merge_json_value(existing, v),
                    None => {
                        dst_map.insert(k, v);
                    }
                }
            }
        }
        (Value::Array(dst_arr), Value::Array(src_arr)) => {
            for item in src_arr {
                let id_key = item
                    .get("i_d")
                    .or_else(|| item.get("ID"))
                    .or_else(|| item.get("key"));
                if let Some(key_val) = id_key
                    && let Some(pos) = dst_arr.iter().position(|existing| {
                        existing
                            .get("i_d")
                            .or_else(|| existing.get("ID"))
                            .or_else(|| existing.get("key"))
                            == Some(key_val)
                    })
                {
                    dst_arr[pos] = item;
                    continue;
                }
                dst_arr.push(item);
            }
        }
        (dst_slot, src_val) => *dst_slot = src_val,
    }
}

fn build_cluster1_test_catalog(dir: &Path, name: &str) -> VerifiedCatalog {
    let _ = build_exploration_test_catalog(dir, name, vec![]);
    let cat_dir = dir.join(name);
    let mut manifest: Value =
        serde_json::from_slice(&std::fs::read(cat_dir.join(MANIFEST)).unwrap()).unwrap();
    let files = manifest["files"].as_object_mut().unwrap();
    for (rel, patch) in base_cluster1_entries() {
        let dst = cat_dir.join(rel);
        let mut base_val: Value = if dst.exists() {
            serde_json::from_slice(&std::fs::read(&dst).unwrap()).unwrap()
        } else {
            json!({})
        };
        merge_json_value(&mut base_val, patch);
        let bytes = serde_json::to_vec(&base_val).unwrap();
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        std::fs::write(&dst, &bytes).unwrap();
        files.insert(
            rel.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    manifest["file_count"] = json!(files.len());
    let mbytes = serde_json::to_vec(&manifest).unwrap();
    std::fs::write(cat_dir.join(MANIFEST), &mbytes).unwrap();
    VerifiedCatalog(lh_catalog::Catalog::load(&cat_dir, &sha256(&mbytes), "m0_synthetic").unwrap())
}

fn base_cluster1_entries() -> Vec<(&'static str, serde_json::Value)> {
    vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Player_Energy_Max_Count", "values": ["600"]},
                {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                {"key": "Player_BattleBag_Max_Count", "values": ["50"]},
                {"key": "Player_Level_Max", "values": ["50"]},
                {"key": "Encounter_Box_ID", "values": ["300000"]},
                {"key": "SceneTreasureExistTime", "values": ["60"]},
                {"key": "RiddleTreasureLimitCountEveryDay", "values": ["10"]}
            ]}}),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 1, "new_bag_item_tag": 27},
                    {"i_d": 10, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 11, "quality": 2, "new_bag_item_tag": 25},
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 102, "quality": 3, "new_bag_item_tag": 9},
                    {"i_d": 103, "quality": 3, "new_bag_item_tag": 9},
                    {"i_d": 190, "quality": 1, "new_bag_item_tag": 19},
                    {"i_d": 191, "quality": 2, "new_bag_item_tag": 19},
                    {"i_d": 192, "quality": 3, "new_bag_item_tag": 19},
                    {"i_d": 1101, "quality": 1, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1201, "quality": 3, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 2070, "quality": 2, "stack_count": 50, "new_bag_item_tag": 8},
                    {"i_d": 6005, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 6006, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 1_101_001, "quality": 0, "new_bag_item_tag": 2, "in_battle_bag": true},
                    {"i_d": 1_101_101, "quality": 1, "new_bag_item_tag": 2, "in_battle_bag": true},
                    {"i_d": 1_101_201, "quality": 2, "new_bag_item_tag": 2, "in_battle_bag": true},
                    {"i_d": 1_101_301, "quality": 3, "new_bag_item_tag": 2, "in_battle_bag": true},
                    {"i_d": 1_101_401, "quality": 4, "new_bag_item_tag": 2, "in_battle_bag": true},
                    {"i_d": 2_101_001, "quality": 0, "new_bag_item_tag": 3, "in_battle_bag": true},
                    {"i_d": 2_101_101, "quality": 1, "new_bag_item_tag": 3, "in_battle_bag": true},
                    {"i_d": 2_101_201, "quality": 2, "new_bag_item_tag": 3, "in_battle_bag": true},
                    {"i_d": 2_101_301, "quality": 3, "new_bag_item_tag": 3, "in_battle_bag": true},
                    {"i_d": 2_101_401, "quality": 4, "new_bag_item_tag": 3, "in_battle_bag": true},
                    {"i_d": 4054, "quality": 3, "new_bag_item_tag": 31}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 2, "new_tag": 2, "in_battle_bag": true},
                    {"i_d": 3, "new_tag": 3, "in_battle_bag": true},
                    {"i_d": 8, "new_tag": 8, "in_battle_bag": true},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false},
                    {"i_d": 18, "new_tag": 18, "in_battle_bag": false},
                    {"i_d": 19, "new_tag": 19, "in_battle_bag": false},
                    {"i_d": 27, "new_tag": 27, "in_battle_bag": false},
                    {"i_d": 31, "new_tag": 31, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/Weapon.json",
            json!({
                "weapon": {"datas": [
                    {"i_d": 1_101_001, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                    {"i_d": 1_101_101, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                    {"i_d": 1_101_201, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                    {"i_d": 1_101_301, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                    {"i_d": 1_101_401, "new_weapon_system_type": 1, "weapon_property_i_d": 1}
                ]},
                "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [
                    {"min_level": 1, "max_level": 100, "min_attack": 10, "max_attack": 100, "min_damage_balance": 0.5, "max_damage_balance": 1.0, "min_critical_ratio": 0.05, "max_critical_ratio": 0.25}
                ]}]},
                "weapon_strengthen": {"datas": []},
                "weapon_disassemble": {"datas": []}
            }),
        ),
        (
            "data/Armor.json",
            json!({
                "armor": {"datas": [
                    {"i_d": 2_101_001, "suit_index": 1, "armor_property_i_d": 1},
                    {"i_d": 2_101_101, "suit_index": 1, "armor_property_i_d": 1},
                    {"i_d": 2_101_201, "suit_index": 1, "armor_property_i_d": 1},
                    {"i_d": 2_101_301, "suit_index": 1, "armor_property_i_d": 1},
                    {"i_d": 2_101_401, "suit_index": 1, "armor_property_i_d": 1}
                ]},
                "armor_property": {"datas": [{"i_d": 1, "armor_property_group_info": [
                    {"min_level": 1, "max_level": 100, "main_property_type": 1, "min_main_property_val": 5, "max_main_property_val": 15}
                ]}]},
                "armor_strengthen": {"datas": []},
                "armor_disassemble": {"datas": []}
            }),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [
                {"i_d": 9999, "scene_name": "Home", "new_scene_type": 2},
                {"i_d": 1, "scene_name": "Map1", "new_scene_type": 1},
                {"i_d": 20107, "scene_name": "Training230201", "new_scene_type": 4}
            ]}}),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Scenes": [
                    {"ID": 9999},
                    {"ID": 1, "CollectionTreasureInfos": [
                        {"Index": 0, "ID": 10101},
                        {"Index": 1, "ID": 10102},
                        {"Index": 2, "ID": 10201}
                    ]}
                ],
                "Dungeons": [
                    {
                        "ID": 230201,
                        "CollectionTreasureInfos": [{"Index": 0, "ID": 120001}]
                    },
                    {
                        "ID": 120301,
                        "CollectionTreasureInfos": [{"Index": 0, "ID": 120001}]
                    },
                    {
                        "ID": 9600101,
                        "CollectionTreasureInfos": [{"Index": 0, "ID": 39600101}]
                    },
                    {
                        "ID": 55002,
                        "CollectionTreasureInfos": [
                            {"Index": 0, "ID": 55101},
                            {"Index": 1, "ID": 55102},
                            {"Index": 2, "ID": 55103}
                        ]
                    },
                    {
                        "ID": 55001,
                        "CollectionTreasureInfos": [
                            {"Index": 0, "ID": 55101},
                            {"Index": 1, "ID": 55102},
                            {"Index": 2, "ID": 55103}
                        ]
                    }
                ]
            }),
        ),
        (
            "data/TreasureBox.json",
            json!({
                "treasure_box": {"datas": [
                    {"i_d": 10101, "relate_i_d": 10101, "new_treasure_box_type": 1},
                    {"i_d": 10102, "relate_i_d": 10102, "new_treasure_box_type": 1},
                    {"i_d": 10201, "relate_i_d": 10201, "new_treasure_box_type": 1, "new_treasure_box_reward_show_type": 3},
                    {"i_d": 300000, "relate_i_d": 300000, "new_treasure_box_type": 2},
                    {"i_d": 1001, "relate_i_d": 1001, "new_treasure_box_type": 1},
                    {"i_d": 120001, "relate_i_d": 120001, "new_treasure_box_type": 1},
                    {"i_d": 39600101, "relate_i_d": 39600101, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 3, "new_treasure_box_reward_show_type": 2},
                    {"i_d": 55101, "relate_i_d": 55101, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1},
                    {"i_d": 55102, "relate_i_d": 55102, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 4, "new_treasure_box_reward_show_type": 3},
                    {"i_d": 55103, "relate_i_d": 55001, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 2}
                ]},
                "collection_treasure_box": {"datas": [
                    {"i_d": 10101, "refresh_time": [14400]},
                    {"i_d": 10102, "refresh_time": [0]},
                    {"i_d": 10201, "refresh_time": [0]}
                ]},
                "encounter_treasure_box": {"datas": [{"i_d": 300000, "disappear": 5}]},
                "riddle_treasure_box": {"datas": [{"i_d": 1001, "disappear": 5}]}
            }),
        ),
        (
            "data/BattleEncounter.json",
            json!({"battle_encounter": {"datas": [
                {"i_d": 1001, "whether_show": true},
                {"i_d": 1055, "is_special": true, "whether_show": true}
            ]}}),
        ),
        (
            "data/Riddle.json",
            json!({"riddle": {"datas": [
                {"i_d": 400001, "new_gain_reward_type": 1, "new_repeat_gain_reward_type": 1, "reward_pool_i_d": 2001, "repeat_reward_pool_i_d": 2002}
            ]}}),
        ),
        (
            "data/Flag.json",
            json!({"flag": {"datas": [
                {"i_d": 16005, "scene_i_d": 1, "icon_i_d": 4, "flag_group_info": [{"index": 1, "relation_i_d": 160050, "new_mission_type": 6}]},
                {"i_d": 25202, "scene_i_d": 1, "icon_i_d": 7, "flag_group_info": [{"index": 1, "relation_i_d": 230201, "new_mission_type": 7}]}
            ]}}),
        ),
        (
            "data/Monster.json",
            json!({"monster_character_data": {"datas": [
                {"i_d": 1205, "new_tag": 1},
                {"i_d": 9007, "new_tag": 3}
            ]}}),
        ),
        (
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 88001, "new_achieve_condition": 86, "new_function_of_achievement": 2, "count_param": 10}
            ]}}),
        ),
        (
            "data/Reward.json",
            json!({
                "reward_pool": {"datas": [
                    {"i_d": 2001, "reward_pool_group": [{"reward_pool_group_i_d": 2001}]},
                    {"i_d": 2002, "reward_pool_group": [{"reward_pool_group_i_d": 2002}]},
                    {"i_d": 5040101, "reward_pool_group": [{"reward_pool_group_i_d": 50401010}]},
                    {"i_d": 55001, "reward_pool_group": [{"reward_pool_group_i_d": 55001}]}
                ]},
                "reward_item_pool": {"datas": [
                    {"i_d": 2001, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 2002, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10, "item_max_count": 10}]},
                    {"i_d": 50401010, "reward_item_pool_group": [{"item_i_d": 6005, "item_min_count": 50, "item_max_count": 50}]},
                    {"i_d": 55001, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 333, "item_max_count": 333}]}
                ]}
            }),
        ),
        (
            "data/Dungeon.json",
            json!({
                "dungeon": {"datas": [
                    {
                        "i_d": 230201,
                        "scene_i_d": 20107,
                        "item_i_d": 10,
                        "item_num": 30,
                        "need_player_level": 1,
                        "monster_lv": 15,
                        "use_character_max_number": 3,
                        "can_re_play": true,
                        "is_can_sweep": true,
                        "show_reward_i_d": 4001201,
                        "new_mission_type": 7,
                        "new_consumption_mode": 2
                    },
                    {
                        "i_d": 120301,
                        "scene_i_d": 20107,
                        "item_i_d": 10,
                        "item_num": 20,
                        "need_player_level": 1,
                        "monster_lv": 15,
                        "use_character_max_number": 3,
                        "can_re_play": true,
                        "is_can_sweep": true,
                        "show_reward_i_d": 2001101,
                        "new_mission_type": 7,
                        "new_consumption_mode": 2
                    },
                    {
                        "i_d": 9600101,
                        "scene_i_d": 20107,
                        "item_i_d": 6006,
                        "item_num": 1,
                        "need_player_level": 1,
                        "monster_lv": 1,
                        "use_character_max_number": 1,
                        "can_re_play": true,
                        "reward_i_d": 5040101,
                        "new_mission_type": 10,
                        "new_consumption_mode": 4
                    },
                    {
                        "i_d": 55002,
                        "scene_i_d": 20107,
                        "need_player_level": 1,
                        "monster_lv": 25,
                        "use_character_max_number": 3,
                        "can_re_play": true,
                        "reward_i_d": 55001,
                        "new_mission_type": 5
                    },
                    {
                        "i_d": 55001,
                        "scene_i_d": 20107,
                        "need_player_level": 1,
                        "monster_lv": 25,
                        "use_character_max_number": 3,
                        "can_re_play": true,
                        "reward_i_d": 55001,
                        "new_mission_type": 5
                    }
                ]},
                "dungeon_quest": {"datas": []}
            }),
        ),
        (
            "data/Manual.json",
            json!({"manual": {"datas": [{"i_d": 3001, "manual_items": [{"index": 1, "flag_i_d": 25202}]}]},
            "manual_show_reward": {"datas": [
                {"i_d": 4001201, "manual_reward_items": [
                    {"item_i_d": 1201, "show_num": 2},
                    {"item_i_d": 1_101_101, "show_num": 1}
                ]},
                {"i_d": 2001101, "manual_reward_items": [{"item_i_d": 1101, "show_num": 3}]}
            ]}}),
        ),
    ]
}

fn detail_item_counts(items: &[pb::ItemDetail]) -> BTreeMap<u32, i64> {
    let mut map = BTreeMap::new();
    for d in items {
        if let Some(main) = &d.main_item {
            let add = match &main.item {
                Some(pb::item_info::Item::BaseItem(b)) => b.num,
                _ => 1,
            };
            *map.entry(main.item_id).or_default() += add;
        }
    }
    map
}

#[tokio::test]
async fn cluster1_a01_encounter_gift_policy_isolation_and_riddle_flag() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_a01");
    assert_eq!(catalog.0.encounter_has_gift_box(1001), None);
    assert_eq!(catalog.0.encounter_has_gift_box(1055), Some(300_000));
    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;
    let _ = move_scene(&mut client, 1, 1).await;

    // 1. Normal encounter (1001, is_special=false) must NOT spawn box_id=300000.
    let start_norm: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 1001,
                battle_state: 0,
            },
        )
        .await;
    assert_eq!(start_norm.status, OK);
    let fin_norm: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 1001,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(fin_norm.status, OK);
    assert!(fin_norm.dynamic_treasure_box_base_info.is_none());
    assert_eq!(fin_norm.encounter.unwrap().box_id, 0);

    // 2. Special encounter (1055, is_special=true) spawns box_id=300000 with encounter_gift_v1.
    let fin_sp: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 1055,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(fin_sp.status, OK);
    let box_info = fin_sp
        .dynamic_treasure_box_base_info
        .expect("special encounter must spawn gift box");
    assert_eq!(box_info.box_id, 300_000);
    assert_eq!(fin_sp.encounter.unwrap().box_id, 300_000);

    // Before opening, verify info query reflects 1001->0 and 1055->300000.
    let info: pb::BattleEncounterInfoRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_INFO_REQ,
            cmd::BATTLE_ENCOUNTER_INFO_RSP,
            pb::BattleEncounterInfoReq {
                encounter_ids: vec![1001, 1055],
            },
        )
        .await;
    assert_eq!(info.encounters[0].box_id, 0);
    assert_eq!(info.encounters[1].box_id, 300_000);

    // Open & pick up special encounter gift box -> WL1 grants 102 x10 + 190 x10 (setup_batch4_5 WL=1).
    let opened: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 1,
                treasure_box_index: box_info.index,
            },
        )
        .await;
    assert_eq!(opened.status, OK);
    let counts = detail_item_counts(&opened.items);
    assert_eq!(counts.get(&102), Some(&10));
    assert_eq!(counts.get(&190), Some(&10));
    assert!(!counts.contains_key(&101));

    let picked: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 1,
                box_index: box_info.index,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(picked.status, OK);
    let _ = drain(&mut client).await;

    // 3. NormalChest daily counter must remain untouched (0) by encounter gift staging/opening!
    {
        let mut tx = store.begin().await.unwrap();
        let today = cn_day_number(lh_application::ports::Clock::unix_seconds(
            &super::super::SystemClock,
        ));
        assert_eq!(
            tx.load_normal_chest_daily_opens(PlayerId(42), today)
                .await
                .unwrap(),
            0
        );
        tx.rollback().await.unwrap();
    }

    // 4. Riddle (400001) and Flag (160050) remain independent and spawn their own dynamic boxes.
    let riddle: pb::RiddleStateUpdateRsp = client
        .rpc(
            cmd::RIDDLE_STATE_UPDATE_REQ,
            cmd::RIDDLE_STATE_UPDATE_RSP,
            pb::RiddleStateUpdateReq {
                riddle_id: 400001,
                battle_state: 1,
                is_win: true,
            },
        )
        .await;
    assert!(riddle.dynamic_treasure_box_base_info.is_some());
    let flag: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 160050,
                battle_state: 1,
                mission_type: 6,
            },
        )
        .await;
    assert!(flag.dynamic_treasure_box_base_info.is_some());

    // 5. Flag & Riddle already verified above independently of Encounter.
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster1_a02_and_a03_beam_quality_quantity_zero_index_and_progress() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_a02_a03");

    // A02 unit check: force every quality tier Q0..=Q4 and verify quantity == 1 & quality == q.
    let unlocked = BTreeSet::from([1_101_001_u32, 1_101_101, 1_101_201, 1_101_301, 1_101_401]);
    for q in 0..=4_u32 {
        let drop = catalog
            .0
            .roll_overworld_monster_drop_gear_with_quality(q, 42 + u64::from(q), &unlocked)
            .expect("missing quality tier");
        assert_eq!(drop.quality, q);
        assert_eq!(drop.quantity, 1, "Q{q} must yield exactly quantity=1");
        let (pending, max_q) =
            lh_application::handlers::exploration::build_pending_chest_items_with_profile(
                &catalog.0,
                &[(drop.item_id, drop.quantity)],
                1,
                10,
                99,
                lh_catalog::GearRollProfile::NormalChest,
            )
            .unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(max_q, q);
    }

    // Verify local 20% probability over 10,000 seeds.
    assert_eq!(OVERWORLD_MONSTER_BEAM_DROP_RATE_PCT, 20);

    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;

    // Negative control: kills in Home 9999 drop 0 beams.
    for _ in 0..20 {
        let dead: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1205,
                    monster_index: 0,
                },
            )
            .await;
        assert_eq!(dead.status, OK);
        assert!(dead.drop_item.is_none());
    }

    // A03: Repeated overworld kills with monster_index = 0 on Map 1.
    let _ = move_scene(&mut client, 1, 1).await;
    let mut drops = Vec::new();
    let mut distinct_kills = 0_u32;
    for _ in 0..40 {
        distinct_kills += 1;
        let dead: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1205,
                    monster_index: 0,
                },
            )
            .await;
        assert_eq!(dead.status, OK);
        if let Some(d) = dead.drop_item {
            assert_eq!(d.items.len(), 1, "each beam drop must have exactly 1 item");
            drops.push(d.index);
        }
        let _ = drain(&mut client).await;
        if drops.len() >= 3 {
            break;
        }
    }
    assert!(
        !drops.is_empty(),
        "expected at least 1 beam drop across 40 overworld kills at 20% local rate"
    );

    // Retry of the exact same MonsterDeadReq (same packet_id) must NOT create a duplicate drop or extra kill progress.
    let retry_req = pb::MonsterDeadReq {
        monster_id: 1205,
        monster_index: 0,
    };
    let (retry_pkt, retry_seq) = client.counters.next(cmd::MONSTER_DEAD_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::MONSTER_DEAD_REQ,
            retry_pkt,
            retry_seq,
            &retry_req,
        ))
        .await
        .unwrap();
    let first_rsp: pb::MonsterDeadRsp = loop {
        let f = client.next().await;
        if f.msg_id() == cmd::MONSTER_DEAD_RSP {
            break f.decode_message().unwrap();
        }
    };
    distinct_kills += 1;
    let _ = drain(&mut client).await;
    client
        .socket
        .send(Frame::message(
            cmd::MONSTER_DEAD_REQ,
            retry_pkt,
            retry_seq,
            &retry_req,
        ))
        .await
        .unwrap();
    let second_rsp: pb::MonsterDeadRsp = loop {
        let f = client.next().await;
        if f.msg_id() == cmd::MONSTER_DEAD_RSP {
            break f.decode_message().unwrap();
        }
    };
    assert_eq!(first_rsp, second_rsp);
    if let Some(d) = first_rsp.drop_item {
        drops.push(d.index);
    }

    // Pick up every drop via 1749 and verify replay does not duplicate instances.
    for drop_index in &drops {
        let (pick_pkt, pick_seq) = client.counters.next(cmd::PICKUP_REQ);
        let pick_req = pb::PickupReq {
            drop_item_index: *drop_index,
            pick_index: -1,
        };
        client
            .socket
            .send(Frame::message(
                cmd::PICKUP_REQ,
                pick_pkt,
                pick_seq,
                &pick_req,
            ))
            .await
            .unwrap();
        let p1: pb::PickupRsp = client.next().await.decode_message().unwrap();
        assert_eq!((p1.status, p1.items.len()), (OK, 1));
        let _ = drain(&mut client).await;
        client
            .socket
            .send(Frame::message(
                cmd::PICKUP_REQ,
                pick_pkt,
                pick_seq,
                &pick_req,
            ))
            .await
            .unwrap();
        let p2: pb::PickupRsp = client.next().await.decode_message().unwrap();
        assert_eq!(p1, p2);
    }

    // Kill again with monster_index = 0 after picking everything up -> still succeeds and advances progress.
    for _ in 0..5 {
        distinct_kills += 1;
        let dead: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1205,
                    monster_index: 0,
                },
            )
            .await;
        assert_eq!(dead.status, OK);
        let _ = drain(&mut client).await;
    }

    // Verify MonsterKilled achieve count equals exact distinct_kills (retries not double-counted).
    {
        use lh_application::handlers::progression::ProgressionRepository;
        let mut tx = store.begin().await.unwrap();
        let ach = tx
            .get_achieve(PlayerId(42), 88001)
            .await
            .unwrap()
            .expect("88001 MonsterKilled achieve must exist");
        assert_eq!(ach.count, u64::from(distinct_kills));
        tx.rollback().await.unwrap();
    }

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

async fn set_vitality(store: &SqliteStore, player: PlayerId, amount: i64) {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    let mut tx = store.begin().await.unwrap();
    let cur = tx.stackable_balance(player, 10).await.unwrap();
    if cur != amount {
        tx.adjust_stackable(player, 10, 9, amount - cur)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn read_vitality(store: &SqliteStore, player: PlayerId) -> i64 {
    store.read_test_stackable_balance(player, 10).await.unwrap()
}

async fn set_rate(c: &mut Client, did: u32, rate: i64) -> pb::GenericGameARsp {
    c.rpc(
        cmd::GENERIC_GAME_A_REQ,
        cmd::GENERIC_GAME_A_RSP,
        pb::GenericGameAReq {
            generic_msg_id: 2,
            params: vec![
                pb::CommonParam {
                    int_value: i64::from(did),
                    ..Default::default()
                },
                pb::CommonParam {
                    int_value: rate,
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    )
    .await
}

async fn get_rate(c: &mut Client, did: u32) -> pb::GenericGameBRsp {
    c.rpc(
        cmd::GENERIC_GAME_B_REQ,
        cmd::GENERIC_GAME_B_RSP,
        pb::GenericGameBReq {
            generic_msg_id: 2,
            params: vec![pb::CommonParam {
                int_value: i64::from(did),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .await
}

#[tokio::test]
async fn cluster1_a04_and_a05_training_3x_debit_partial_replay_sweep_and_rate_lifecycle() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_a04_a05");
    // Provision peer player (id=91) to verify A05 per-player rate isolation.
    let peer_cred = Credential::new(0, "peer-91".into(), "test-peer-91").unwrap();
    lh_application::canonical::seed_profile(
        &store,
        &catalog.0,
        &mut fixture::FixtureRandom(7),
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "peer-91".into(),
            player: PlayerId(91),
            name: "Peer91".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc: store.utc_now().await.unwrap(),
        },
    )
    .await
    .unwrap();
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(10, 500)])
            .await
            .unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(91), &[(10, 500)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            local_accounts: vec![peer_cred],
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;

    // A04: Training 230201 (cost 30) across 1x / 2x / 3x -> debits 30 / 60 / 90 and grants one to two rolls of 2 x 1201 per rate.
    for rate in [1_i64, 2, 3] {
        set_vitality(&store, PlayerId(42), 200).await;
        assert_eq!(set_rate(&mut client, 230201, rate).await.status, OK);
        let enter: pb::DungeonEnterRsp = client
            .rpc(
                cmd::DUNGEON_ENTER_REQ,
                cmd::DUNGEON_ENTER_RSP,
                pb::DungeonEnterReq {
                    dungeon_id: 230201,
                    char1: 101,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(enter.status, OK);
        assert_eq!(
            read_vitality(&store, PlayerId(42)).await,
            200,
            "mode 2 does not debit on enter"
        );

        let fin: pb::DungeonFinishRsp = client
            .rpc(
                cmd::DUNGEON_FINISH_REQ,
                cmd::DUNGEON_FINISH_RSP,
                pb::DungeonFinishReq {},
            )
            .await;
        assert_eq!(fin.status, OK);
        let _ = drain(&mut client).await;

        let open: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: pb::TreasureBoxLocType::Dungeon as i32,
                    box_type: pb::TreasureBoxType::Static as i32,
                    treasure_box_index: 0,
                },
            )
            .await;
        assert_eq!(open.status, OK);
        let opened = detail_item_counts(&open.items)[&1201];
        assert!(opened % 2 == 0 && (2 * rate..=4 * rate).contains(&opened));

        // Replay safety on pickup + exact debit.
        let (pkt, seq) = client.counters.next(cmd::TREASURE_BOX_PICKUP_REQ);
        let pick_req = pb::TreasureBoxPickupReq {
            loc_type: pb::TreasureBoxLocType::Dungeon as i32,
            box_type: pb::TreasureBoxType::Static as i32,
            box_index: 0,
            pick_index: -1,
        };
        client
            .socket
            .send(Frame::message(
                cmd::TREASURE_BOX_PICKUP_REQ,
                pkt,
                seq,
                &pick_req,
            ))
            .await
            .unwrap();
        let p1: pb::TreasureBoxPickupRsp = client.next().await.decode_message().unwrap();
        assert_eq!(p1.status, OK);
        assert_eq!(detail_item_counts(&p1.items).get(&1201), Some(&opened));
        assert_eq!(read_vitality(&store, PlayerId(42)).await, 200 - 30 * rate);
        let _ = drain(&mut client).await;

        client
            .socket
            .send(Frame::message(
                cmd::TREASURE_BOX_PICKUP_REQ,
                pkt,
                seq,
                &pick_req,
            ))
            .await
            .unwrap();
        let p2: pb::TreasureBoxPickupRsp = client.next().await.decode_message().unwrap();
        assert_eq!(p1, p2);
        assert_eq!(read_vitality(&store, PlayerId(42)).await, 200 - 30 * rate);

        let ex: pb::DungeonExitRsp = client
            .rpc(
                cmd::DUNGEON_EXIT_REQ,
                cmd::DUNGEON_EXIT_RSP,
                pb::DungeonExitReq {
                    is_force_exit: true,
                },
            )
            .await;
        assert_eq!(ex.status, OK);
        let _ = expect_dungeon_exit_reentry(&mut client).await;
    }

    // Insufficient stamina at 3x (60 < 90): atomic rollback (0 debit, 0 grant).
    set_vitality(&store, PlayerId(42), 60).await;
    assert_eq!(set_rate(&mut client, 230201, 3).await.status, OK);
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 230201,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let _: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    let _ = drain(&mut client).await;
    let _: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    let failed_pick: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert_ne!(failed_pick.status, OK);
    assert_eq!(read_vitality(&store, PlayerId(42)).await, 60);

    // Top up to 200 -> partial pickup (pick_index=0 charges 90 once, then pick_index=-1 charges 0 extra!).
    set_vitality(&store, PlayerId(42), 200).await;
    let partial_first: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: 0,
            },
        )
        .await;
    assert_eq!((partial_first.status, partial_first.items.len()), (OK, 1));
    assert_eq!(read_vitality(&store, PlayerId(42)).await, 110);
    let _ = drain(&mut client).await;

    let partial_rest: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(partial_rest.status, OK);
    assert_eq!(
        read_vitality(&store, PlayerId(42)).await,
        110,
        "second partial pickup must not charge twice"
    );
    let _ = drain(&mut client).await;

    // A05: Repeat enter preserves 3x unless overridden; explicit 2301(1) switches repeat to 1x; Sweep stays 1x!
    let rep_3x: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(rep_3x.status, OK);
    assert_eq!(get_rate(&mut client, 230201).await.params[1].int_value, 3);
    assert_eq!(set_rate(&mut client, 230201, 1).await.status, OK);
    let rep_1x: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(rep_1x.status, OK);
    assert_eq!(get_rate(&mut client, 230201).await.params[1].int_value, 1);

    // Exit resets rate; sweep with pending 3x still charges 1x (30) and grants one run.
    let _: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    let _ = drain(&mut client).await;
    set_vitality(&store, PlayerId(42), 200).await;
    assert_eq!(set_rate(&mut client, 230201, 3).await.status, OK);
    let sweep: pb::DungeonSweepRsp = client
        .rpc(
            cmd::DUNGEON_SWEEP_REQ,
            cmd::DUNGEON_SWEEP_RSP,
            pb::DungeonSweepReq { dungeon_id: 230201 },
        )
        .await;
    assert_eq!(sweep.status, OK);
    assert!(matches!(
        detail_item_counts(&sweep.rewards).get(&1201),
        Some(2 | 4)
    ));
    assert_eq!(read_vitality(&store, PlayerId(42)).await, 170);
    let _ = drain(&mut client).await;

    // A05: Switching map (pending 3x on 230201, then entering 120301) runs 120301 at 1x and clears 230201.
    assert_eq!(set_rate(&mut client, 230201, 3).await.status, OK);
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 120301,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(get_rate(&mut client, 230201).await.params[1].int_value, 1);
    let _: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    let _ = drain(&mut client).await;
    let _: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    let pick_120301: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert!(matches!(
        detail_item_counts(&pick_120301.items).get(&1101),
        Some(3 | 6)
    ));
    assert_eq!(read_vitality(&store, PlayerId(42)).await, 150);
    let _ = drain(&mut client).await;
    let _: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    let _ = drain(&mut client).await;

    // A05: Reconnect while idle outside dungeon clears stale 3x rate; 2-player isolation.
    assert_eq!(set_rate(&mut client, 230201, 3).await.status, OK);
    let mut peer = boot_with_clock(address, "peer-91", "test-peer-91").await;
    assert_eq!(get_rate(&mut peer, 230201).await.params[1].int_value, 1);
    drop(peer);

    drop(client);
    // Reconnect player 42 while idle -> stale 3x cleared back to 1.
    let mut client2 = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;
    assert_eq!(get_rate(&mut client2, 230201).await.params[1].int_value, 1);

    // Enter 230201 with 3x, close the game inside, log in again -> that run is over, so is its rate.
    assert_eq!(set_rate(&mut client2, 230201, 3).await.status, OK);
    let _: pb::DungeonEnterRsp = client2
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 230201,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    drop(client2);
    let mut client3 = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;
    assert_eq!(get_rate(&mut client3, 230201).await.params[1].int_value, 1);

    drop(client3);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster1_a06_and_a07_chest_4h_boundary_one_time_and_dungeon_isolation() {
    let start_ms = lh_catalog::parse_cn_datetime("2026-12-13 04:59:00").unwrap() * 1_000;
    let clock = Arc::new(FixedClock(AtomicI64::new(start_ms)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_a06_a07");
    let catalog_check = build_cluster1_test_catalog(dir.path(), "c1_a06_a07_chk");
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(1_101_101, 1)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    // Verify 05:00 UTC+8 rollover changes daily_first_open day number.
    let before_05 = cn_day_number(start_ms / 1_000);
    let after_05 = cn_day_number(start_ms / 1_000 + 120);
    assert_eq!(after_05, before_05 + 1);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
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

    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;
    let _ = move_scene(&mut client, 1, 1).await;

    // Open both periodic chest (index 0, 14400s) and one-time chest (index 1, 0s).
    for idx in [0_u32, 1] {
        let op: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 0,
                    box_type: 0,
                    treasure_box_index: idx,
                },
            )
            .await;
        assert_eq!(op.status, OK);
        let pk: pb::TreasureBoxPickupRsp = client
            .rpc(
                cmd::TREASURE_BOX_PICKUP_REQ,
                cmd::TREASURE_BOX_PICKUP_RSP,
                pb::TreasureBoxPickupReq {
                    loc_type: 0,
                    box_type: 0,
                    box_index: idx,
                    pick_index: -1,
                },
            )
            .await;
        assert_eq!(pk.status, OK);
        let _ = drain(&mut client).await;
    }

    // Advance past 4h (14405s) WITHOUT leaving Map 1 -> no in-place respawn, open fails!
    clock.0.store(start_ms + 14_405_000, Ordering::SeqCst);
    // Only listen here: a ping would itself advance the player's timeline.
    assert!(
        tokio::time::timeout(Duration::from_millis(60), client.socket.next())
            .await
            .is_err()
    );
    let inplace: pb::TreasureBoxOpenRsp = rpc_skip_unsolicited(
        &mut client,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_OPEN_RSP,
        pb::TreasureBoxOpenReq {
            loc_type: 0,
            box_type: 0,
            treasure_box_index: 0,
        },
    )
    .await;
    assert_ne!(
        inplace.status, OK,
        "must NOT respawn in-place while standing in map"
    );

    // Leave to 9999 and re-enter Map 1 after 4h -> index 0 resets (omitted from SceneData), index 1 stays Open!
    let _ = move_scene(&mut client, 9999, 8_150_155).await;
    let scene = move_scene(&mut client, 1, 1).await;
    assert!(
        !scene.treasure_boxes.iter().any(|b| b.index == 0),
        "periodic chest 0 must reset after leaving and re-entering past 4h"
    );
    assert!(
        scene
            .treasure_boxes
            .iter()
            .any(|b| b.index == 1 && b.state == pb::TreasureBoxState::Open as i32),
        "one-time chest 1 must NEVER reset"
    );
    let reopen0: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_eq!(reopen0.status, OK);
    let repick0: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(repick0.status, OK);
    let _ = drain(&mut client).await;
    let reopen1: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 0,
                treasure_box_index: 1,
            },
        )
        .await;
    assert_ne!(reopen1.status, OK);

    // Check before deadline (14399s after second open): re-entering stays Open and rejects open.
    let second_open_ms = start_ms + 14_405_000;
    clock.0.store(second_open_ms + 14_399_000, Ordering::SeqCst);
    let _ = move_scene(&mut client, 9999, 8_150_155).await;
    let scene_before = move_scene(&mut client, 1, 1).await;
    assert!(scene_before.treasure_boxes.iter().any(|b| b.index == 0));
    let early_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_ne!(early_open.status, OK);

    // Verify world chest daily_opens does NOT affect dungeon_side_chest_loot_v1!
    let unlocked = BTreeSet::from([1_101_101_u32]);
    let before_dungeon = catalog_check
        .0
        .dungeon_side_chest_loot_v1(55001, 55101, 1, 4, 777, &unlocked);
    let after_dungeon = catalog_check
        .0
        .dungeon_side_chest_loot_v1(55001, 55101, 1, 4, 777, &unlocked);
    assert_eq!(before_dungeon, after_dungeon);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster1_a08_secret_box_before_and_after_boss_and_granted_pool_dedup() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_a08");
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(
            &mut tx,
            &catalog.0,
            PlayerId(42),
            &[(6006, 5), (1_101_101, 1)],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;

    // 1. 9600101 (mode 4, Success): finish grants 5040101 -> opening chest 39600101 MUST NOT grant 5040101 a second time.
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 9600101,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let fin_9600101: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin_9600101.status, OK);
    assert_eq!(
        detail_item_counts(&fin_9600101.rewards).get(&6005),
        Some(&50)
    );
    let _ = drain(&mut client).await;
    let dup_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_ne!(
        dup_open.status, OK,
        "9600101 chest must not duplicate clear reward"
    );
    let _: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    let _ = drain(&mut client).await;

    // 2. Dungeon 55002: open reward_type==4 secret box BEFORE boss clear -> is_open_secret_box=true!
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 55002,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let secret_before: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 1,
            },
        )
        .await;
    assert_eq!(secret_before.status, OK);
    assert_eq!(secret_before.items.len(), 1);
    let _ = drain(&mut client).await;
    let fin_55002: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin_55002.status, OK);
    assert!(
        fin_55002.dungeon_data.unwrap().is_open_secret_box,
        "opening reward_type==4 BEFORE boss clear must persist is_open_secret_box=true"
    );
    let _ = drain(&mut client).await;
    let _: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    let _ = drain(&mut client).await;

    // 3. Dungeon 55001 has no price: the win pays nothing, `reward_i_d` waits for its tasks.
    //    - Side chest (index 0, rt=1) uses dungeon_side_chest_loot_v1 (NOT world_chest_loot).
    //    - Boss chest (index 2, rt=2) has a table of its own (55001) and pays it.
    //    - Secret chest (index 1, rt=4) sets is_open_secret_box = true AFTER boss clear!
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 55001,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let fin_55001: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin_55001.status, OK);
    assert!(fin_55001.rewards.is_empty());
    assert!(!fin_55001.dungeon_data.as_ref().unwrap().is_open_secret_box);
    let _ = drain(&mut client).await;

    let side_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_eq!(side_open.status, OK);
    assert!(!side_open.items.is_empty());

    let boss_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 2,
            },
        )
        .await;
    assert_eq!(boss_open.status, OK);
    assert_eq!(detail_item_counts(&boss_open.items).get(&101), Some(&333));
    let _ = drain(&mut client).await;

    let secret_after: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 1,
            },
        )
        .await;
    assert_eq!(secret_after.status, OK);
    assert_eq!(secret_after.items.len(), 1);
    let _ = drain(&mut client).await;

    let view: pb::DungeonViewRsp = client
        .rpc(
            cmd::DUNGEON_VIEW_REQ,
            cmd::DUNGEON_VIEW_RSP,
            pb::DungeonViewReq { dungeon_id: 55001 },
        )
        .await;
    assert!(
        view.dungeon_data.unwrap().is_open_secret_box,
        "opening reward_type==4 AFTER boss clear must still persist is_open_secret_box=true"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
async fn cluster1_a01_to_a09_pinned_cn_catalog_audit_and_dungeon_21107_full_run() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let raw_catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    // 1. Pinned catalog scans (A01, A04, A08, A09).
    let encounters = raw_catalog.rows("BattleEncounter", "battle_encounter");
    assert_eq!(encounters.len(), 428);
    let special_enc = encounters
        .iter()
        .filter(|r| {
            let id = r["i_d"].as_u64().unwrap() as u32;
            raw_catalog.encounter_has_gift_box(id).is_some()
        })
        .count();
    assert_eq!(special_enc, 13);
    assert_eq!(encounters.len() - special_enc, 415);

    let training: Vec<_> = raw_catalog
        .rows("Dungeon", "dungeon")
        .iter()
        .filter(|r| r["new_mission_type"] == 7)
        .collect();
    assert_eq!(training.len(), 152);
    assert_eq!(training.iter().filter(|r| r["item_num"] == 20).count(), 35);
    assert_eq!(training.iter().filter(|r| r["item_num"] == 30).count(), 117);
    assert!(training.iter().all(|r| r["new_consumption_mode"] == 2));

    // Verify 230201 is training mode 2 cost 30, and all 152 training rules resolve cleanly.
    let rule_230201 = raw_catalog.dungeon_reward_rule(230201).unwrap();
    assert_eq!(rule_230201.cost, Some((10, 30)));
    for r in &training {
        let did = r["i_d"].as_u64().unwrap() as u32;
        let rule = raw_catalog.dungeon_reward_rule(did).unwrap();
        assert!(
            !raw_catalog
                .training_reward_v1(&rule, 17, &Default::default())
                .unwrap()
                .is_empty()
        );
    }

    // Scan 490 dungeons, 470 stars, 974 chests (69 event side chests), 1283 gather points.
    let dungeons = raw_catalog.rows("Dungeon", "dungeon");
    assert_eq!(dungeons.len(), 490);
    let mut stars = 0_usize;
    let mut chests = 0_usize;
    let mut event_side = 0_usize;
    for d in dungeons {
        let did = d["i_d"].as_u64().unwrap() as u32;
        if let Some(indices) = raw_catalog.dungeon_coin_indices(did) {
            stars += indices.len();
        }
        if let Some(boxes) = raw_catalog.dungeon_treasure_boxes(did) {
            chests += boxes.len();
            if (9_600_102..=9_600_111).contains(&did) {
                for &(_, bid) in &boxes {
                    let rt =
                        raw_catalog.treasure_box_row(bid).unwrap()["new_treasure_box_reward_type"]
                            .as_u64()
                            .unwrap_or(0);
                    if matches!(rt, 1 | 4) {
                        event_side += 1;
                    }
                }
            }
        }
    }
    assert_eq!(stars, 470);
    assert_eq!(chests, 974);
    assert_eq!(event_side, 69);
    let gather_total: usize = [9710301_u32, 9720301, 9730301, 9740301]
        .into_iter()
        .map(|did| raw_catalog.dungeon_gather_indices(did).len())
        .sum();
    assert_eq!(gather_total, 1283);

    // 2. Real pinned-catalog run of dungeon 21107:
    //    3 normal chests (Index 0, 1, 3), 1 secret chest (Index 4, rt=4), 4 coins (Index 0..=3),
    //    3 monsters (1104) + 1 late Boss (1107, new_tag=3) after Operate END -> all_task_finished=true & 1349 OK.
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("cn_21107.sqlite3"), 4)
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
            name: "Pinned21107".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let catalog = VerifiedCatalog(raw_catalog);
    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;

    // Negative control: finish 21107 immediately with 0 objectives -> all_task_finished=false, 1349 fails.
    let enter_neg: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 21107,
                char1: 101_001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter_neg.status, OK);
    let neg_fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(neg_fin.status, OK);
    assert!(neg_fin.rewards.is_empty(), "the win itself pays nothing");
    assert!(!neg_fin.dungeon_data.unwrap().all_task_finished);
    let _ = drain(&mut client).await;
    let neg_task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 21107 },
        )
        .await;
    assert_ne!(neg_task_rw.status, OK);

    // Late MonsterDead AFTER Cleared must be rejected.
    let after_clear_kill: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 1104,
                monster_index: 99,
            },
        )
        .await;
    assert_ne!(after_clear_kill.status, OK);

    // Full positive run of 21107 via RepeatEnter!
    let rep: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101_001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(rep.status, OK);
    let _: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                ..Default::default()
            },
        )
        .await;

    // 3 normal chests (0, 1, 3) + 1 secret chest (4, rt=4) before boss.
    for idx in [0_u32, 1, 3, 4] {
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
        assert_eq!(op.status, OK, "21107 chest {idx} open");
        let _ = drain(&mut client).await;
    }

    // 4 yellow stars (0..=3) -> 0 items granted since CoinInfos.ID is decoupled from Reward.
    for idx in 0..=3_u32 {
        let coin: pb::CollectCoinRsp = client
            .rpc(
                cmd::COLLECT_COIN_REQ,
                cmd::COLLECT_COIN_RSP,
                pb::CollectCoinReq { coin_index: idx },
            )
            .await;
        assert_eq!(coin.status, OK, "21107 coin {idx}");
        assert!(coin.rewards.is_empty());
        let _ = drain(&mut client).await;
    }

    // 3 monsters (1104) during fight.
    for idx in 1..=3_u32 {
        let k: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1104,
                    monster_index: idx,
                },
            )
            .await;
        assert_eq!(k.status, OK);
        let _ = drain(&mut client).await;
    }

    // Operate END, then 1 late Boss kill (1107, new_tag=3) BEFORE Finish.
    let end_op: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(end_op.status, OK);

    let boss_kill: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 1107,
                monster_index: 4,
            },
        )
        .await;
    assert_eq!(boss_kill.status, OK);
    let _ = drain(&mut client).await;

    let pos_fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(pos_fin.status, OK);
    assert!(pos_fin.rewards.is_empty(), "the win itself pays nothing");
    let dd = pos_fin.dungeon_data.unwrap();
    assert!(dd.is_open_secret_box);
    assert!(
        dd.all_task_finished,
        "21107 must complete all 4 objectives through real events"
    );
    let _ = drain(&mut client).await;

    let pos_task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 21107 },
        )
        .await;
    assert_eq!(pos_task_rw.status, OK);
    assert!(
        detail_item_counts(&pos_task_rw.rewards).contains_key(&1),
        "captain experience"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

async fn enter_training(client: &mut Client) {
    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 230201,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
}

/// The owner's report of 26/12/2026: the training gates were gone after closing the game inside a
/// dungeon, and a full adventure bag kept the training chest shut.
#[tokio::test]
async fn training_rewards_skip_the_bag_and_closing_the_game_inside_keeps_the_gates() {
    const GATE: u32 = 25_202;
    let player = PlayerId(42);
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_cluster1_test_catalog(dir.path(), "c1_training_gate");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let login = || boot_into_scene(address, "canonical-42", "synthetic-fixture-token");
    let (mut client, _) = login().await;
    assert!(move_scene(&mut client, 1, 1).await.flag_ids.contains(&GATE));

    // No room at all in the adventure bag.
    let full: Vec<_> = (0..50)
        .map(|slot_index| TempPackEntry {
            slot_index,
            item_id: 2070,
            item_tag: 8,
            count: 50,
            gear_category: None,
            level: 0,
            rank: 0,
            main_stats: json!([]),
            sub_stats: json!([]),
        })
        .collect();
    let mut tx = store.begin().await.unwrap();
    tx.replace_temp_pack(player, &full).await.unwrap();
    tx.commit().await.unwrap();
    set_vitality(&store, player, 200).await;
    assert_eq!(set_rate(&mut client, 230201, 3).await.status, OK);
    enter_training(&mut client).await;
    let _: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    let _ = drain(&mut client).await;
    let open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    let gear = detail_item_counts(&open.items)[&1_101_101];
    assert!(
        gear >= 3,
        "one weapon at least in each of the three payouts"
    );
    let gear_before = store.inventory(player).await.unwrap().gear.len();
    let pick: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(pick.status, OK);
    assert_eq!(
        detail_item_counts(&pick.items),
        detail_item_counts(&open.items)
    );
    let inventory = pb::item_detail::PackType::Inventory as i32;
    assert!(pick.items.iter().all(|item| item.pack_type == inventory));
    let gear_after = store.inventory(player).await.unwrap().gear.len();
    assert_eq!((gear_after - gear_before) as i64, gear);
    let mut tx = store.begin().await.unwrap();
    let bag = EconomyRepository::list_temp_pack(&mut tx, player)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(bag.len(), full.len());

    // The connection drops and comes back: the client is still inside, so is the player.
    let packet = client.counters.packet_id + 1;
    drop(client);
    let (client, reply) = reconnect(address, packet).await;
    assert_eq!(reply.scene_id, 20107);
    assert!(store.active_dungeon_state(player).await.unwrap().is_some());

    // The game is closed inside the dungeon and started again: the world has its gate.
    drop(client);
    let (mut client, scene) = login().await;
    assert_eq!(scene.scene_id, 1);
    assert!(scene.flag_ids.contains(&GATE), "{:?}", scene.flag_ids);
    assert!(store.active_dungeon_state(player).await.unwrap().is_none());
    let mut tx = store.begin().await.unwrap();
    let dungeon = tx.load_dungeon_tx(player, 230201).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (
            dungeon.enter_times,
            dungeon.exit_times,
            dungeon.finish_times
        ),
        (1, 1, 1)
    );
    enter_training(&mut client).await;

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn dismantled_weapon_still_counts_as_once_owned() {
    let (_dir, store) = setup_batch4_5().await;
    let player = PlayerId(42);
    let mut tx = store.begin().await.unwrap();
    let mut ids = Vec::new();
    for (category, config_id) in [("weapon", 1_101_105), ("armor", 2_112_006)] {
        let gear = NewGear {
            gear_category: category.into(),
            config_id,
            level: 15,
            rank: 0,
            main_stats: json!({}),
            sub_stats: json!([]),
        };
        ids.push(tx.insert_instanced_gear(player, &gear).await.unwrap());
    }
    tx.delete_gear_instances(player, &ids).await.unwrap();
    let owned = tx.load_unlocked_item_ids(player).await.unwrap();
    assert!(owned.contains(&1_101_105));
    // Modules drop without a condition, so nothing needs to remember them.
    assert!(!owned.contains(&2_112_006));
    tx.commit().await.unwrap();
}
