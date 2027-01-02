use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5, spawn_server},
    w4_multiplayer::join_local,
    *,
};
use lh_application::{
    handlers::item_ops::grant_items,
    ports::{Repository, UnitOfWork},
};
use lh_domain::{
    combat::compute_dungeon_stars_ms,
    scene::{
        HomeStageTheme, SceneRoom, home_item_subchair_seat_count, home_stage_static_seat_for_theme,
        home_static_seat,
    },
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn w4_2_world9999_channel_registry_isolates_presets_from_personal_gardens() {
    let registry = World9999ChannelRegistry::default_presets();
    assert_eq!(registry.all().count(), 17);
    let halloween = registry.preset(9001).expect("9001 halloween preset");
    let cake = registry.preset(9002).expect("9002 cake preset");
    let lantern = registry.preset(9003).expect("9003 lantern preset");
    assert_eq!(halloween.seed_id, "halloween_pumpkin");
    assert_eq!(cake.seed_id, "cake_tower");
    assert_eq!(lantern.seed_id, "festival_lantern");
    assert!(registry.preset(64).is_none());
    assert!(registry.preset(2333).is_some());
    assert!(registry.showcase_preset(1_168_688).is_some());

    let dir = tempfile::tempdir().unwrap();
    let catalog = build_exploration_test_catalog(dir.path(), "w4_2_reg", Vec::new());

    let public_9001 = SceneRoom {
        scene_id: 9999,
        channel_id: 9001,
        channel_label: 9001,
        garden_owner: None,
    };
    let public_64 = SceneRoom {
        scene_id: 9999,
        channel_id: 64,
        channel_label: 64,
        garden_owner: None,
    };
    let personal_8150155 = SceneRoom {
        scene_id: 9999,
        channel_id: 8_150_155,
        channel_label: 8_150_155,
        garden_owner: Some(PlayerId(8_150_155)),
    };

    assert!(
        registry
            .project_public_channel(public_9001, &catalog.0, None)
            .0
            .is_some()
    );
    assert!(
        registry
            .project_public_channel(public_64, &catalog.0, None)
            .0
            .is_none()
    );
    assert!(
        registry
            .project_public_channel(personal_8150155, &catalog.0, None)
            .0
            .is_none()
    );
}

#[tokio::test]
async fn w4_2_dungeon_multi_triple_grant_coin_chest_task_star_and_late_kill() {
    let (dir, store) = setup_batch4_5().await;
    let extra = vec![
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Dungeons": [
                    {
                        "ID": 9600102,
                        "CollectionTreasureInfos": [
                            {"Index": 1, "ID": 1001},
                            {"Index": 2, "ID": 1002},
                            {"Index": 3, "ID": 1003}
                        ],
                        "GatherPointSetInfo": [
                            {"GatherPointSets": [
                                {"LifeGatherPointers": [
                                    {"Index": 12, "GatherID": 7701}
                                ]}
                            ]}
                        ]
                    },
                    {
                        "ID": 41110,
                        "CoinInfos": [
                            {"Index": 0, "ID": 9999001}
                        ]
                    }
                ]
            }),
        ),
        (
            "data/Dungeon.json",
            json!({
                "dungeon": {"datas": [
                    {
                        "i_d": 9600102,
                        "scene_i_d": 10301,
                        "need_player_level": 1,
                        "use_character_max_number": 3,
                        "is_can_sweep": true,
                        "can_re_play": true,
                        "can_sweep": true,
                        "new_consumption_mode": 3,
                        "item_i_d": 103,
                        "item_num": 10,
                        "new_treasure_box_reward_type": 3,
                        "reward_i_d": 50001,
                        "treasure_box_i_d": 9600102,
                        "star_timer1": 0,
                        "star_timer2": 0,
                        "star_timer3": 0,
                        "dengeon_quest_i_d": 9600102,
                        "monster_lv": 1,
                        "new_mission_type": 1
                    },
                    {
                        "i_d": 41110,
                        "scene_i_d": 10301,
                        "need_player_level": 1,
                        "use_character_max_number": 3,
                        "can_re_play": true,
                        "can_sweep": true,
                        "reward_i_d": 50001,
                        "star_timer1": 60,
                        "star_timer2": 120,
                        "star_timer3": 180,
                        "dengeon_quest_i_d": 41110,
                        "monster_lv": 1,
                        "new_mission_type": 1
                    }
                ]},
                "dungeon_quest": {"datas": [
                    {"i_d": 9600102, "dungeon_quest_group_info": [{"achieve_condition_i_d": 960101}, {"achieve_condition_i_d": 960102}]},
                    {"i_d": 41110, "dungeon_quest_group_info": [{"achieve_condition_i_d": 411101}]}
                ]}
            }),
        ),
        (
            "data/TreasureBox.json",
            json!({"treasure_box": {"datas": [
                {"i_d": 1001, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 3, "relate_i_d": 50001, "reward_i_d": 50001},
                {"i_d": 1002, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 1, "relate_i_d": 50002, "reward_i_d": 50002},
                {"i_d": 1003, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 4, "relate_i_d": 50002, "reward_i_d": 50002}
            ]}}),
        ),
        (
            "data/Reward.json",
            json!({
                "reward_pool": {"datas": [
                    {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]},
                    {"i_d": 202, "reward_pool_group": [{"reward_pool_group_i_d": 202}]},
                    {"i_d": 50001, "reward_pool_group": [{"reward_pool_group_i_d": 50001}]},
                    {"i_d": 50002, "reward_pool_group": [{"reward_pool_group_i_d": 50002}]},
                    {"i_d": 9999001, "reward_pool_group": [{"reward_pool_group_i_d": 9999001}]}
                ]},
                "reward_item_pool": {"datas": [
                    {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 30}]},
                    {"i_d": 202, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 20}]},
                    {"i_d": 50001, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 100}]},
                    {"i_d": 50002, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 25}]},
                    {"i_d": 9999001, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 99}]}
                ]}
            }),
        ),
        (
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 960101, "new_achieve_condition": 167, "new_function_of_achievement": 1, "param": [9600102, 4], "count_param": 1},
                {"i_d": 960102, "new_achieve_condition": 41, "new_function_of_achievement": 1, "param": [9600102, 2], "count_param": 1},
                {"i_d": 411101, "new_achieve_condition": 34, "new_function_of_achievement": 1, "param": [41110], "count_param": 1}
            ]}}),
        ),
        (
            "data/Monster.json",
            json!({"monster_character_data": {"datas": [
                {"i_d": 9007, "new_tag": 2, "reward_pool_i_d": 0}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({
                "scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Synthetic garden", "gather_rule_i_d": 9999},
                    {"i_d": 10301, "scene_name": "Dungeon", "gather_rule_i_d": 10301}
                ]}
            }),
        ),
        (
            "data/Gather.json",
            json!({
                "gather": {"datas": [
                    {"i_d": 7701, "gather_group_info": [{"reward": 50002, "new_weapon_type": 4}]}
                ]},
                "gather_reward": {"datas": [
                    {"i_d": 50002, "gather_reward_group_info": [{"item_i_d": 101, "count": 25}]}
                ]},
                "gather_rule": {"datas": [
                    {"i_d": 10301, "flower_num": 10, "lucky_finishflower_num": 0}
                ]}
            }),
        ),
        (
            "data/Item.json",
            json!({"item": {"datas": [
                {"i_d": 1, "new_bag_item_tag": 27},
                {"i_d": 10, "new_bag_item_tag": 9},
                {"i_d": 11, "new_bag_item_tag": 25},
                {"i_d": 12, "new_bag_item_tag": 31},
                {"i_d": 101, "new_bag_item_tag": 9, "new_item_type": 1},
                {"i_d": 102, "new_bag_item_tag": 9, "new_item_type": 1},
                {"i_d": 103, "new_bag_item_tag": 9, "new_item_type": 1},
                {"i_d": 117, "new_bag_item_tag": 9},
                {"i_d": 124, "new_bag_item_tag": 9}
            ]}}),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "w4_2_dungeon", extra);
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(103, 500)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (address, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(address).await;

    // Invalid rate 4 rejected, rate 3 accepted and readable via 2303
    let bad_multi: pb::GenericGameARsp = client
        .rpc(
            cmd::GENERIC_GAME_A_REQ,
            cmd::GENERIC_GAME_A_RSP,
            pb::GenericGameAReq {
                generic_msg_id: 2,
                params: vec![
                    pb::CommonParam {
                        int_value: 9600102,
                        ..Default::default()
                    },
                    pb::CommonParam {
                        int_value: 4,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        )
        .await;
    assert_eq!(bad_multi.status, pb::StatusCode::BadReq as i32);

    let set_multi: pb::GenericGameARsp = client
        .rpc(
            cmd::GENERIC_GAME_A_REQ,
            cmd::GENERIC_GAME_A_RSP,
            pb::GenericGameAReq {
                generic_msg_id: 2,
                params: vec![
                    pb::CommonParam {
                        int_value: 9600102,
                        ..Default::default()
                    },
                    pb::CommonParam {
                        int_value: 3,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        )
        .await;
    assert_eq!(set_multi.status, OK);

    let get_multi: pb::GenericGameBRsp = client
        .rpc(
            cmd::GENERIC_GAME_B_REQ,
            cmd::GENERIC_GAME_B_RSP,
            pb::GenericGameBReq {
                generic_msg_id: 2,
                params: vec![pb::CommonParam {
                    int_value: 9600102,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .await;
    assert_eq!((get_multi.status, get_multi.params[1].int_value), (OK, 3));

    assert_eq!(compute_dungeon_stars_ms(10_000, [0, 0, 0]), 0);
    assert_eq!(compute_dungeon_stars_ms(10_000, [30, 60, 90]), 3);

    // Enter 9600102 (SpecifiedTreasure boss chest + Normal + Special side chests)
    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 9600102,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    assert!(!enter.dungeon_data.as_ref().unwrap().is_open_secret_box);

    // Pre-clear open of side Normal chest (index 2) & Special chest (index 3, reward_type 4)
    let open_normal: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: pb::TreasureBoxLocType::Dungeon as i32,
                box_type: pb::TreasureBoxType::Static as i32,
                treasure_box_index: 2,
            },
        )
        .await;
    assert_eq!(open_normal.status, OK);
    assert!(!open_normal.items.is_empty());

    let open_secret: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: pb::TreasureBoxLocType::Dungeon as i32,
                box_type: pb::TreasureBoxType::Static as i32,
                treasure_box_index: 3,
            },
        )
        .await;
    assert_eq!(open_secret.status, OK);
    let _ = w3_5_drain(&mut client).await;

    // Operate START then END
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
    let op_end: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!((op_end.status, op_end.star), (OK, 0));

    // Late MonsterDead arrives AFTER dungeon_operate END and BEFORE dungeon_finish -> succeeds + completes Condition 41
    let late_kill: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 9007,
                monster_index: 1,
            },
        )
        .await;
    assert_eq!(late_kill.status, OK);
    let _ = w3_5_drain(&mut client).await;

    // Dungeon finish: all_task_finished = true and is_open_secret_box = true
    let finish_rsp: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(finish_rsp.status, OK);
    let d_data = finish_rsp.dungeon_data.unwrap();
    assert!(d_data.is_open_secret_box);
    assert!(d_data.all_task_finished);
    let _ = w3_5_drain(&mut client).await;

    // Boss SpecifiedTreasure chest (index 1) scales reward 3x (300 gold = 3 x 100)
    let open_boss: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: pb::TreasureBoxLocType::Dungeon as i32,
                box_type: pb::TreasureBoxType::Static as i32,
                treasure_box_index: 1,
            },
        )
        .await;
    assert_eq!(open_boss.status, OK);
    let boss_gold: u32 = open_boss
        .items
        .iter()
        .filter_map(|d| d.main_item.as_ref())
        .filter(|i| i.item_id == 101)
        .filter_map(|i| match &i.item {
            Some(pb::item_info::Item::BaseItem(b)) => Some(b.num as u32),
            _ => None,
        })
        .sum();
    assert_eq!(boss_gold, 300);

    // Dungeon gather via LifeGatherPointers (SceneType = "Dungeons")
    let gather: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 12,
                    reward: 50002,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(gather.status, OK);
    let _ = w3_5_drain(&mut client).await;

    // Enter 41110 and finish WITHOUT coin -> all_task_finished MUST remain false & task reward blocked
    let enter_41110: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 41110,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter_41110.status, OK);
    let fin_41110: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin_41110.status, OK);
    assert!(fin_41110.rewards.is_empty(), "the win itself pays nothing");
    assert!(
        !fin_41110.dungeon_data.unwrap().all_task_finished,
        "must not blindly set all_task_finished=true when coin quest achieve is incomplete"
    );
    let _ = w3_5_drain(&mut client).await;
    let blocked_task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 41110 },
        )
        .await;
    assert_ne!(blocked_task_rw.status, OK);

    // Collect colliding CoinInfos ID (9999001): succeeds cleanly, rewards EMPTY, unlocks Condition 34
    let coin: pb::CollectCoinRsp = client
        .rpc(
            cmd::COLLECT_COIN_REQ,
            cmd::COLLECT_COIN_RSP,
            pb::CollectCoinReq { coin_index: 0 },
        )
        .await;
    assert_eq!(coin.status, OK);
    assert!(coin.rewards.is_empty());
    let _ = w3_5_drain(&mut client).await;

    let unlocked_task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 41110 },
        )
        .await;
    assert_eq!(unlocked_task_rw.status, OK);
    assert!(!unlocked_task_rw.rewards.is_empty());
    let _ = w3_5_drain(&mut client).await;

    // The dungeon can be played again, but its reward came once (project owner, 02/01/2027).
    let again: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(again.status, OK);
    let _ = w3_5_drain(&mut client).await;
    let fin_again: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin_again.status, OK);
    assert!(fin_again.rewards.is_empty());
    assert_eq!(fin_again.dungeon_data.unwrap().finish_times, 2);
    let _ = w3_5_drain(&mut client).await;
    let second_task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 41110 },
        )
        .await;
    assert_ne!(second_task_rw.status, OK);
    // No dungeon of the data has a reward for its stars, so asking for one brings nothing.
    let star_rw: pb::DungeonStarRewardRsp = client
        .rpc(
            cmd::DUNGEON_STAR_REWARD_REQ,
            cmd::DUNGEON_STAR_REWARD_RSP,
            pb::DungeonStarRewardReq { dungeon_id: 41110 },
        )
        .await;
    assert!(star_rw.rewards.is_empty());

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

async fn w3_5_drain(client: &mut Client) -> Vec<Frame> {
    client.drain().await
}

async fn rpc_collect<R: Message + Default>(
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
        let reply = client.next().await;
        if reply.head.packet_id == 0 {
            notices.push(reply);
            continue;
        }
        assert_eq!(
            (reply.msg_id(), reply.head.packet_id, reply.head.seq_id),
            (rsp, packet, client.response_sequence)
        );
        return (reply.decode_message().unwrap(), notices);
    }
}

#[tokio::test]
async fn w4_2_beacon_cycle_and_party_quit_dismiss_notices() {
    let tmp = tempfile::tempdir().unwrap();
    let catalog = build_exploration_test_catalog(
        tmp.path(),
        "w4_2_mp_cat",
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
                "data/TeamGameplay.json",
                json!({
                    "mode": {"datas": [{
                        "i_d": 1001,
                        "mode_items": [{
                            "sub_mode_id": 100101,
                            "new_play_mode": 1,
                            "player_min": 2,
                            "player_max": 4,
                            "room_cost": [101, 10]
                        }]
                    }]},
                    "sub_mode": {"datas": [{
                        "i_d": 100101,
                        "sub_mode_items": [{"index": 1}]
                    }]}
                }),
            ),
        ],
    );
    let store = SqliteStore::open(&tmp.path().join("w4_2_mp.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let mut local_accounts = vec![];
    let mut rng = fixture::FixtureRandom(9);
    for (id, uid) in [(191, "alice_w42"), (192, "bob_w42")] {
        lh_application::canonical::seed_profile(
            &store,
            &catalog.0,
            &mut rng,
            ProvisionPlayer {
                account_type: 0,
                sdk_uid: uid.into(),
                player: PlayerId(id),
                name: uid.into(),
                tier: UidTier::Standard,
                world_level: 0.try_into().unwrap(),
                scene: GardenChannel::SCENE,
                utc: utc.clone(),
            },
        )
        .await
        .unwrap();
        local_accounts.push(Credential::new(0, uid.into(), &format!("test-{uid}")).unwrap());
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let token = shutdown.clone();
    let shared = store.shared();
    let task = tokio::spawn(async move {
        run(
            listener,
            &shared,
            Mode {
                catalog: Some(catalog),
                local_accounts,
                ..Default::default()
            },
            token,
        )
        .await
        .unwrap();
    });

    let mut alice = join_local(address, "alice_w42").await;
    let mut bob = join_local(address, "bob_w42").await;
    let _ = w3_5_drain(&mut alice).await;
    let _ = w3_5_drain(&mut bob).await;
    for peer in [&mut alice, &mut bob] {
        let ch: pb::ChangeSceneChannelRsp = peer
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 9999,
                    channel_label: 64,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(ch.status, OK);
    }
    let _ = w3_5_drain(&mut alice).await;
    let _ = w3_5_drain(&mut bob).await;

    let created: pb::MpTeamCreateRsp = alice
        .rpc(
            cmd::MP_TEAM_CREATE_REQ,
            cmd::MP_TEAM_CREATE_RSP,
            pb::MpTeamCreateReq {
                team_name: "w42-team".into(),
                mode_id: 1001,
                sub_mode_id: 100101,
                character_id: 101,
            },
        )
        .await;
    assert_eq!(created.status, OK);
    let team_id = created.team_detail.unwrap().base.unwrap().team_id;

    // 1. PLACE (action=1) -> SceneMpBeaconNotice keyed by owner_id (191), not team_id
    let (placed, _): (pb::MpBeaconActionRsp, _) = rpc_collect(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 1,
            position: Some(pb::Vector3 {
                x: 100,
                decimal_places: 2,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(placed.status, OK);
    let bob_notices = w3_5_drain(&mut bob).await;
    let scene_notice = bob_notices
        .iter()
        .find(|f| f.msg_id() == cmd::SCENE_MP_BEACON_NOTICE)
        .unwrap()
        .decode_message::<pb::SceneMpBeaconNotice>()
        .unwrap();
    assert!(scene_notice.beacons.contains_key(&191));
    assert!(!scene_notice.beacons.contains_key(&team_id));

    // 2. MOVE (action=2, NO position) keeps existing coords and sets status=2
    let (moved, _): (pb::MpBeaconActionRsp, _) = rpc_collect(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 2,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(moved.status, OK);
    let b = moved.beacon.unwrap();
    assert_eq!(b.status, 2);
    assert_eq!(b.position.unwrap().x, 100);

    // 3. Re-PLACE (action=1 with new position) while holding/moving beacon updates coords
    let (replaced, _): (pb::MpBeaconActionRsp, _) = rpc_collect(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 1,
            position: Some(pb::Vector3 {
                x: 250,
                decimal_places: 2,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(replaced.status, OK);
    let b2 = replaced.beacon.unwrap();
    assert_eq!(b2.status, 1);
    assert_eq!(b2.position.unwrap().x, 250);

    // 4. RETRIVE (action=3) emits MpTeamBeaconNotice with beacon = None
    let _ = w3_5_drain(&mut alice).await;
    let (retracted, mut alice_retract_notices): (pb::MpBeaconActionRsp, _) = rpc_collect(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 3,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(retracted.status, OK);
    assert!(retracted.beacon.is_none());
    alice_retract_notices.extend(w3_5_drain(&mut alice).await);
    let team_beacon = alice_retract_notices
        .iter()
        .find(|f| f.msg_id() == cmd::MP_TEAM_BEACON_NOTICE)
        .unwrap()
        .decode_message::<pb::MpTeamBeaconNotice>()
        .unwrap();
    assert!(team_beacon.beacon.is_none());

    // 5. Alice invites Bob, Bob joins then quits -> Bob receives 2453 MpTeamDismissNotice + 2448 MpTeamQuitRsp
    let (inv, _): (pb::MpTeamInviteRsp, _) = rpc_collect(
        &mut alice,
        cmd::MP_TEAM_INVITE_REQ,
        cmd::MP_TEAM_INVITE_RSP,
        pb::MpTeamInviteReq { target_id: 192 },
    )
    .await;
    assert_eq!(inv.status, OK);
    let _ = w3_5_drain(&mut bob).await;

    let (joined, _): (pb::MpTeamJoinRsp, _) = rpc_collect(
        &mut bob,
        cmd::MP_TEAM_JOIN_REQ,
        cmd::MP_TEAM_JOIN_RSP,
        pb::MpTeamJoinReq {
            team_id,
            character_id: 101,
        },
    )
    .await;
    assert_eq!(joined.status, OK);
    let _ = w3_5_drain(&mut alice).await;
    let _ = w3_5_drain(&mut bob).await;

    let (quit, mut bob_after_quit): (pb::MpTeamQuitRsp, _) = rpc_collect(
        &mut bob,
        cmd::MP_TEAM_QUIT_REQ,
        cmd::MP_TEAM_QUIT_RSP,
        pb::MpTeamQuitReq {},
    )
    .await;
    assert_eq!(quit.status, OK);
    bob_after_quit.extend(w3_5_drain(&mut bob).await);
    assert!(
        bob_after_quit
            .iter()
            .any(|f| f.msg_id() == cmd::MP_TEAM_DISMISS_NOTICE)
    );

    drop((alice, bob));
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w4_2_photowall_cdn_routes_and_webp_headers() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(dir.path(), &[]);
    let store = SqliteStore::open(&dir.path().join("photo_cdn.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let mut rng = fixture::FixtureRandom(11);
    lh_application::canonical::seed_profile(
        &store,
        &catalog.0,
        &mut rng,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "cdn_user".into(),
            player: PlayerId(291),
            name: "cdn_user".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let cred = Credential::new(0, "cdn_user".into(), "test-cdn_user").unwrap();
    let game_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let game_addr = game_listener.local_addr().unwrap();
    let control_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let control_addr = control_listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let shared_game = store.shared();
    let shared_ctrl = store.shared();
    let game_tok = shutdown.clone();
    let ctrl_tok = shutdown.clone();
    let game_task = tokio::spawn(async move {
        run(
            game_listener,
            &shared_game,
            Mode {
                catalog: Some(catalog),
                local_accounts: vec![cred],
                ..Default::default()
            },
            game_tok,
        )
        .await
        .unwrap();
    });
    let ctrl_task = tokio::spawn(async move {
        crate::control::run(control_listener, ctrl_tok, shared_ctrl)
            .await
            .unwrap();
    });

    let mut client = join_local(game_addr, "cdn_user").await;
    let webp =
        b"RIFF\x18\x00\x00\x00WEBPVP8 \x0c\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
    let uploaded: pb::UploadPhotoShareRsp = client
        .rpc(
            cmd::UPLOAD_PHOTO_SHARE_REQ,
            cmd::UPLOAD_PHOTO_SHARE_RSP,
            pb::UploadPhotoShareReq {
                file: webp.clone(),
                title: "webp-test".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(uploaded.status, OK);
    let code = uploaded.info.unwrap().code;

    for (method, path, want_body) in [
        ("GET", format!("/photos/thumb/{code}"), true),
        ("GET", format!("/photos/{code}"), true),
        ("GET", format!("/thumb/{code}?v=1"), true),
        ("GET", format!("/{code}?w=256"), true),
        ("HEAD", format!("/photos/thumb/{code}"), false),
    ] {
        let mut s = TcpStream::connect(control_addr).await.unwrap();
        let req = format!("{method} {path} HTTP/1.1\r\nHost: {control_addr}\r\n\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let hdr = std::str::from_utf8(&buf[..split]).unwrap();
        let body = &buf[split + 4..];
        assert!(hdr.starts_with("HTTP/1.1 200 OK"), "{path}: {hdr}");
        assert!(hdr.contains("Content-Type: image/webp"), "{path}: {hdr}");
        if want_body {
            assert_eq!(body, webp.as_slice(), "{path}");
        } else {
            assert!(body.is_empty(), "{path}");
        }
    }

    drop(client);
    shutdown.cancel();
    game_task.await.unwrap();
    ctrl_task.await.unwrap();
    store.close().await;
}

#[test]
fn w4_2_global_chair_catalog_covers_christmas_30004_stages_and_multi_chairroot() {
    assert!(home_static_seat(1, 0));
    assert!(home_static_seat(58, 2));
    assert!(!home_static_seat(84, 0));

    // Christmas 2.0 sofa 30004 (2 seats: 0 and 1, rejects 2)
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30004,
        0
    ));
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30004,
        1
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30004,
        2
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Halloween),
        30004,
        0
    ));

    // Union allows FerrisWheel, Anniversary, Halloween
    assert!(home_stage_static_seat_for_theme(None, 10016, 2));
    assert!(home_stage_static_seat_for_theme(None, 10084, 3));
    assert!(home_stage_static_seat_for_theme(None, 240015, 0));

    // Multi-ChairRoot HomeItem prefab 5043910
    assert_eq!(home_item_subchair_seat_count(5_043_910, 20_009), Some(2));
    assert_eq!(home_item_subchair_seat_count(5_043_910, 20_010), Some(2));
    assert_eq!(home_item_subchair_seat_count(5_043_910, 20_011), Some(2));
    assert_eq!(home_item_subchair_seat_count(5_043_910, 20_012), None);
}

#[test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
fn w4_2_pinned_cn_catalog_full_dungeon_coin_chest_gather_chair_turntable_audit() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    // 1. All 490 dungeons: 334 zero-timer + 156 timed
    let dungeons = catalog.rows("Dungeon", "dungeon");
    assert_eq!(dungeons.len(), 490);
    let zero_timers = dungeons
        .iter()
        .filter(|r| {
            ["star_timer1", "star_timer2", "star_timer3"]
                .iter()
                .all(|k| r[*k].as_u64().unwrap_or(0) == 0)
        })
        .count();
    assert_eq!(zero_timers, 334);

    // 2. All 470 coin placements across 113 dungeons; 8 colliding IDs do NOT leak Reward pools
    let mut total_coins = 0usize;
    let mut coin_dungeons = 0usize;
    for d in dungeons {
        let did = d["i_d"].as_u64().unwrap() as u32;
        if let Some(indices) = catalog.dungeon_coin_indices(did)
            && !indices.is_empty()
        {
            coin_dungeons += 1;
            for idx in indices {
                assert!(catalog.dungeon_coin_placement(did, idx).is_some());
                assert!(
                    catalog.dungeon_coin_pool(did, idx).is_none(),
                    "dungeon {did} coin {idx} unexpectedly mapped to a reward pool"
                );
                total_coins += 1;
            }
        }
    }
    assert_eq!(coin_dungeons, 113);
    assert_eq!(total_coins, 470);
    for colliding in [21105_u32, 41110, 41111, 41112, 41113, 41114, 41115, 41116] {
        assert!(catalog.dungeon_coin_placement(colliding, 0).is_some());
        assert_eq!(catalog.dungeon_coin_pool(colliding, 0), None);
    }

    // 3. All 974 dungeon chests + 69 side chests in 9600102..=9600111
    let mut total_chests = 0usize;
    let mut event_side = 0usize;
    for d in dungeons {
        let did = d["i_d"].as_u64().unwrap() as u32;
        if let Some(boxes) = catalog.dungeon_treasure_boxes(did) {
            total_chests += boxes.len();
            if (9_600_102..=9_600_111).contains(&did) {
                for &(_, bid) in &boxes {
                    let row = catalog.treasure_box_row(bid).unwrap();
                    let rt = row["new_treasure_box_reward_type"].as_u64().unwrap_or(0);
                    if matches!(rt, 1 | 4) {
                        event_side += 1;
                    }
                }
            }
        }
    }
    assert_eq!(total_chests, 974);
    assert_eq!(event_side, 69);

    // 4. All 1,283 LifeGatherPointers across 9710301..=9740301
    let mut gather_points = 0usize;
    for did in [9710301_u32, 9720301, 9730301, 9740301] {
        for idx in catalog.dungeon_gather_indices(did) {
            assert!(catalog.dungeon_gather_reward(did, idx, 0).is_some());
            gather_points += 1;
        }
    }
    assert_eq!(gather_points, 1283);

    // 5. All 28 capsule machines, each in its latest run
    let dec17 = lh_catalog::parse_cn_datetime("2026-12-17 12:00:00").unwrap();
    let machines = catalog.active_turntable_activities(dec17);
    assert_eq!(machines.len(), 28);
    for run in [
        (260_715_017, 7003),
        (260_715_012, 7016),
        (260_715_013, 7017),
        (260_514_013, 7024),
    ] {
        assert!(machines.iter().any(|m| (m.0, m.1) == run), "{run:?}");
    }

    // 6. Active HomeStage on 2026-12-17 resolves Christmas and validates sofa 30004
    let theme_path = catalog.active_home_stage_theme(dec17).unwrap();
    let theme = HomeStageTheme::from_asset_path(theme_path).unwrap();
    assert_eq!(theme, HomeStageTheme::Christmas);
    assert!(home_stage_static_seat_for_theme(Some(theme), 30004, 0));
    assert!(home_stage_static_seat_for_theme(Some(theme), 30004, 1));
}
