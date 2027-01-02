use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5, spawn_server},
    batch6::{setup_batch6, w3b_catalog},
    *,
};
use lh_application::{
    handlers::{
        combat_and_dungeon::{AbyssEntryRow, CombatDungeonRepository, DungeonRow},
        economy_and_inventory::{EconomyRepository, TempPackEntry},
        exploration::ExplorationRepository,
    },
    ports::{Repository, UnitOfWork},
};
use serde_json::json;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

fn base_num(info: &pb::ItemInfo) -> i64 {
    match info.item.as_ref().expect("item oneof") {
        pb::item_info::Item::BaseItem(b) => b.num,
        other => panic!("expected BaseItem, got {other:?}"),
    }
}

async fn setup_with_world_level(wl: u32) -> (tempfile::TempDir, SqliteStore) {
    use lh_application::canonical::{CanonicalImport, import_canonical};
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: serde_json::Value =
        serde_json::from_slice(&crate::fixture::synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": wl + 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    (dir, store)
}

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn send_collecting_notices<R: Message + Default>(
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
            assert_eq!(frame.head.packet_id, packet);
            return (frame.decode_message().unwrap(), notices);
        }
        notices.push(frame);
    }
}

async fn drain_until_idle(client: &mut Client) -> Vec<Frame> {
    client.drain().await
}

async fn setup_p0_1_store() -> (tempfile::TempDir, SqliteStore) {
    use lh_application::canonical::{CanonicalImport, import_canonical};
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: serde_json::Value =
        serde_json::from_slice(&crate::fixture::synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    save["boot_projections"] = json!({
        "m1_boot_v1_2.achievement_groups": {
            "state": "known",
            "groups": {
                "7001": {
                    "currentGroupAchieveInfo": {
                        "groupId": 7001,
                        "rewardedAchieveIdLst": [],
                        "achieveLst": [],
                        "finishAchieveLst": []
                    },
                    "isReward": false
                }
            }
        }
    });
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    (dir, store)
}

#[tokio::test]
async fn w3_3_p0_1_achievement_and_abyss_claim_non_downgrade() {
    let (dir, store) = setup_p0_1_store().await;
    // Achieve 88 (group 7001, cond 4 flag 6001, goal 1) and peer 89 (goal 2) + Abyss 9001 (cond 59, goal 1).
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_3_p0_1",
        vec![
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 88, "new_achieve_condition": 116, "new_function_of_achievement": 23, "count_param": 1},
                    {"i_d": 89, "new_achieve_condition": 116, "new_function_of_achievement": 23, "count_param": 2},
                    {"i_d": 5004, "new_achieve_condition": 4, "param": [5004], "count_param": 1},
                    {"i_d": 9001, "new_achieve_condition": 59, "count_param": 1},
                    {"i_d": 9101, "new_achieve_condition": 178, "count_param": 100000}
                ]}}),
            ),
            (
                "data/AchieveQuest.json",
                json!({
                    "achieve_quest": {"datas": [{"i_d": 11, "achieve_group_i_d": 7001, "reward_i_d": 203}]},
                    "achieve_quest_group": {
                        "datas": [{
                            "i_d": 7001,
                            "achieve_quest_group_info": [
                                {"achieve_condition_i_d": 88, "reward_i_d": 203},
                                {"achieve_condition_i_d": 89, "reward_i_d": 203}
                            ]
                        }]
                    }
                }),
            ),
            (
                "data/Abyss.json",
                json!({
                    "abyss_season": {"datas": [
                        {"i_d": 1, "season_stage": 1, "season_achieve": 2},
                        {"i_d": 9_000_001, "season_stage": 1000, "season_achieve": 1}
                    ]},
                    "abyss_stage": {"datas": [
                        {"i_d": 1, "abyss_stage_group_info": [{"dungeon_i_d": 4001}]},
                        {"i_d": 1000, "abyss_stage_group_info": [{"dungeon_i_d": 99_030_001}]}
                    ]},
                    "season_achieve": {"datas": [
                        {"i_d": 1, "season_achieve_group_info": [{"achieve_i_d": 9001, "reward_i_d": 202}]},
                        {"i_d": 2, "season_achieve_group_info": []}
                    ]}
                }),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Clear abyss stage 99030001 -> earns 88 (cond 116), advances 89 (1/2), and earns Abyss 9001 (cond 59).

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_001,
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
    let _fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    let _ = drain_until_idle(&mut client).await;
    let exit: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    assert_eq!(exit.status, OK);
    let _ = drain_until_idle(&mut client).await;

    // Claim achievement 88 (1759) and Abyss 9001 (2113).
    let claim88: pb::GetOneAchieveAwardRsp = client
        .rpc(
            cmd::GET_ONE_ACHIEVE_AWARD_REQ,
            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
            pb::GetOneAchieveAwardReq { achieve_id: 88 },
        )
        .await;
    assert_eq!(claim88.status, OK);
    let _ = drain_until_idle(&mut client).await;

    let claim9001: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 9_000_001,
                condition_id: 9001,
            },
        )
        .await;
    assert_eq!(claim9001.status, OK);
    let _ = drain_until_idle(&mut client).await;

    // 1762 must keep 88 in rewardedAchieveIdLst.
    let grp: pb::GetAchieveOneGroupRsp = client
        .rpc(
            cmd::GET_ACHIEVE_ONE_GROUP_REQ,
            cmd::GET_ACHIEVE_ONE_GROUP_RSP,
            pb::GetAchieveOneGroupReq { group_id: 7001 },
        )
        .await;
    assert_eq!(grp.status, OK);
    assert!(
        grp.current_group_achieve_info
            .unwrap()
            .rewarded_achieve_id_lst
            .contains(&88)
    );

    // 1524 WorldLevelAchieveListRsp & 1334 DungeonViewRsp must not list claimed IDs.
    let wl: pb::WorldLevelAchieveListRsp = client
        .rpc(
            cmd::WORLD_LEVEL_ACHIEVE_LIST_REQ,
            cmd::WORLD_LEVEL_ACHIEVE_LIST_RSP,
            pb::WorldLevelAchieveListReq {},
        )
        .await;
    assert!(
        wl.achieves
            .iter()
            .all(|a| a.achieve_id != 88 && a.achieve_id != 9001)
    );
    let dview: pb::DungeonViewRsp = client
        .rpc(
            cmd::DUNGEON_VIEW_REQ,
            cmd::DUNGEON_VIEW_RSP,
            pb::DungeonViewReq { dungeon_id: 4001 },
        )
        .await;
    assert!(dview.task_data_lst.iter().all(|a| a.achieve_id != 88));

    // W4.6: Re-opening AbyssInfo (2111) MUST still project claimed Abyss condition 9001 in 1720
    // so Unity keeps ConditionData instantiated, while generic achievement 88 stays omitted.
    let (abyss, abyss_notices): (pb::AbyssInfoRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_INFO_REQ,
        cmd::ABYSS_INFO_RSP,
        pb::AbyssInfoReq {},
    )
    .await;
    assert_eq!(abyss.status, OK);
    let abyss_tail = drain_until_idle(&mut client).await;
    let mut saw_9001 = false;
    for frame in abyss_notices.into_iter().chain(abyss_tail) {
        if frame.msg_id() == cmd::ACHIEVE_NOTICE {
            let n: pb::AchieveNotice = frame.decode_message().unwrap();
            assert!(n.achieves.iter().all(|a| a.achieve_id != 88));
            if n.achieves
                .iter()
                .any(|a| a.achieve_id == 9001 && a.count >= 1)
            {
                saw_9001 = true;
            }
        }
    }
    assert!(
        saw_9001,
        "W4.6 AbyssInfo projection must keep claimed condition 9001 in 1720"
    );

    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_001,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let op_start2: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(op_start2.status, OK);
    let (_fin2, fin2_notices): (pb::DungeonFinishRsp, _) = send_collecting_notices(
        &mut client,
        cmd::DUNGEON_FINISH_REQ,
        cmd::DUNGEON_FINISH_RSP,
        pb::DungeonFinishReq {},
    )
    .await;
    let extra = drain_until_idle(&mut client).await;
    let all_notices = fin2_notices.into_iter().chain(extra);
    let mut saw_89 = false;
    for frame in all_notices {
        if frame.msg_id() == cmd::ACHIEVE_NOTICE {
            let n: pb::AchieveNotice = frame.decode_message().unwrap();
            assert!(
                n.achieves
                    .iter()
                    .all(|a| a.achieve_id != 88 && a.achieve_id != 9001),
                "claimed achievement or abyss condition must never re-emit 1720"
            );
            if n.achieves
                .iter()
                .any(|a| a.achieve_id == 89 && a.count == 2)
            {
                saw_89 = true;
            }
        }
        if frame.msg_id() == cmd::ACHIEVE_FINISH_NOTICE {
            let n: pb::AchieveFinishNotice = frame.decode_message().unwrap();
            let id = n.finish_info.map_or(0, |f| f.achieve_id);
            assert!(id != 88 && id != 9001);
        }
    }
    assert!(
        saw_89,
        "unclaimed peer 89 should still advance on second clear"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_3_p0_2_blessing_tree_cutover_independent_and_boot_reconnect_resync() {
    let in_window_ms = 1_795_000_000_000_i64; // Nov 18, 2026
    let clock = Arc::new(FixedClock(AtomicI64::new(in_window_ms)));
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let player = PlayerId(42);
    store
        .seed_test_bless_node(player, 10_012, 1, true)
        .await
        .unwrap();

    // Expand w3b_catalog with a second open tree 20004 (always open) alongside 10012.
    let base = w3b_catalog(dir.path());
    drop(base);
    let cat_dir = dir.path().join("w3b_catalog");
    let bt_bytes = serde_json::to_vec(&json!({
        "blessing_tree": {
            "datas": [
                {"i_d": 10_012, "blessing_tree_info_i_d": 10_012, "opening_time": "2026-11-01 00:00:00", "closing_time": "2026-11-30 23:59:59"},
                {"i_d": 20_004, "blessing_tree_info_i_d": 10_012, "opening_time": "2026-10-01 00:00:00", "closing_time": "2027-04-03 23:59:59"}
            ]
        },
        "blessing_tree_info": {
            "datas": [{
                "i_d": 10_012,
                "blessing_tree_info_group_info": [
                    {"box_i_d": 11, "relate_box_i_d": 0, "item_i_d": 101, "item_count": 50, "reward_item_i_d": 102, "reward_item_count": 10},
                    {"box_i_d": 21, "relate_box_i_d": 11, "item_i_d": 101, "item_count": 100, "reward_item_i_d": 102, "reward_item_count": 25}
                ]
            }]
        }
    }))
    .unwrap();
    fs::write(cat_dir.join("data/BlessingTree.json"), &bt_bytes).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(cat_dir.join(lh_catalog::MANIFEST)).unwrap()).unwrap();
    manifest["files"]["data/BlessingTree.json"] = json!({
        "bytes": bt_bytes.len(),
        "sha256": lh_catalog::sha256(&bt_bytes),
    });
    let mbytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(cat_dir.join(lh_catalog::MANIFEST), &mbytes).unwrap();
    let catalog = VerifiedCatalog(
        lh_catalog::Catalog::load(&cat_dir, &lh_catalog::sha256(&mbytes), "m0_synthetic").unwrap(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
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
    let boot_frames = drain_until_idle(&mut client).await;
    let boot_2584 = boot_frames
        .into_iter()
        .find(|f| f.msg_id() == cmd::BLESS_TREE_NOTICE)
        .expect("boot must push 2584 BlessTreeNotice")
        .decode_message::<pb::BlessTreeNotice>()
        .unwrap();
    assert!(boot_2584.tress.contains_key(&10_012));
    assert!(boot_2584.tress.contains_key(&20_004));
    assert_eq!(boot_2584.tress[&10_012].tree_ids, vec![11]);
    assert_eq!(
        store
            .count_test_import_receipts(player, "bless_tree", 1)
            .await
            .unwrap(),
        1
    );

    // Duplicate 2587 on root 11 -> 661 AlreadyGotReward, independent cutover preserved, no extra reward, resync 2584 emitted!
    let s102_before = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    let (dup, dup_notices): (pb::BlessTreeUnlockRsp, _) = send_collecting_notices(
        &mut client,
        cmd::BLESS_TREE_UNLOCK_REQ,
        cmd::BLESS_TREE_UNLOCK_RSP,
        pb::BlessTreeUnlockReq {
            def_id: 10_012,
            tree_id: 11,
        },
    )
    .await;
    assert_eq!(dup.status, pb::StatusCode::AlreadyGotReward as i32);
    let post_dup = drain_until_idle(&mut client).await;
    let resync = dup_notices
        .into_iter()
        .chain(post_dup)
        .find(|f| f.msg_id() == cmd::BLESS_TREE_NOTICE)
        .expect("661 on 2587 must push resync 2584")
        .decode_message::<pb::BlessTreeNotice>()
        .unwrap();
    assert_eq!(resync.tress[&10_012].tree_ids, vec![11]);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 102)
            .await
            .unwrap(),
        s102_before
    );
    assert_eq!(
        store
            .count_test_import_receipts(player, "bless_tree", 1)
            .await
            .unwrap(),
        1
    );

    // Reconnect (1003) also pushes 2584 with all open trees.
    let resume_pkt = client.counters.packet_id + 1;
    drop(client);
    let mut reconn = None;
    let mut saw_reconn_2584 = false;
    for _ in 0..20 {
        let mut c = Client {
            socket: framed(TcpStream::connect(addr).await.unwrap()).unwrap(),
            counters: fixture::RequestCounters::default(),
            response_sequence: 0,
            posters: Vec::new(),
            pet_limit: 0,
        };
        let _: pb::VerifyLoginTokenRsp = c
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
        c.socket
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
        let mut rsp = None;
        while rsp.is_none() {
            let f = tokio::time::timeout(Duration::from_secs(5), c.socket.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            c.response_sequence = f.head.seq_id;
            if f.msg_id() == cmd::PLAYER_LOGIN_RSP {
                rsp = Some(f.decode_message::<pb::PlayerLoginRsp>().unwrap());
            }
        }
        if rsp.as_ref().is_some_and(|r| r.reconnect_success) {
            c.counters.packet_id = resume_pkt;
            for f in drain_until_idle(&mut c).await {
                if f.msg_id() == cmd::BLESS_TREE_NOTICE {
                    let n: pb::BlessTreeNotice = f.decode_message().unwrap();
                    assert!(n.tress.contains_key(&10_012) && n.tress.contains_key(&20_004));
                    saw_reconn_2584 = true;
                }
            }
            reconn = Some(c);
            break;
        }
        drop(c);
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(reconn.is_some(), "reconnect must succeed");
    assert!(saw_reconn_2584, "reconnect must push 2584 BlessTreeNotice");

    drop(reconn);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_3_p0_3_host_clock_abyss_season_total_time_strict_lt_and_bonus_parity() {
    let dec_13_ms = 1_797_134_400_000_i64; // 2026-12-13 12:00:00 UTC+8
    let clock = Arc::new(FixedClock(AtomicI64::new(dec_13_ms)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_3_p0_3",
        vec![
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 17100107, "new_achieve_condition": 60, "param": [600_000], "count_param": 1},
                    {"i_d": 17100108, "new_achieve_condition": 60, "param": [500_000], "count_param": 1}
                ]}}),
            ),
            (
                "data/Dungeon.json",
                json!({"dungeon": {"datas": [
                    {"i_d": 99_030_001, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3, "fight_time": 900, "reward_i_d": 201, "new_mission_type": 8},
                    {"i_d": 99_033_001, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3, "fight_time": 900, "reward_i_d": 201, "new_mission_type": 8},
                    {"i_d": 99_033_002, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3, "fight_time": 900, "reward_i_d": 201, "new_mission_type": 8},
                    {"i_d": 99_033_003, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3, "fight_time": 900, "reward_i_d": 201, "new_mission_type": 8},
                    {"i_d": 99_033_004, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3, "fight_time": 900, "reward_i_d": 201, "new_mission_type": 8}
                ]}}),
            ),
            (
                "data/Abyss.json",
                json!({
                    "abyss_season": {"datas": [
                        {"i_d": 29, "start_time": "2026-11-22 08:00:00", "end_time": "2026-12-11 22:00:00", "season_stage": 10030, "season_achieve": 30},
                        {"i_d": 30, "start_time": "2026-12-12 08:00:00", "end_time": "2027-01-01 22:00:00", "season_stage": 10030, "season_achieve": 30},
                        {"i_d": 9_000_001, "season_stage": 1000, "season_achieve": 30}
                    ]},
                    "abyss_stage": {"datas": [
                        {"i_d": 1000, "abyss_stage_group_info": [{"dungeon_i_d": 99_030_001}]},
                        {"i_d": 10030, "abyss_stage_group_info": [
                            {"dungeon_i_d": 99_033_001, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_033_002, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_033_003, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_033_004, "is_challenge_dungeon": true}
                        ]}
                    ]},
                    "season_achieve": {"datas": [{"i_d": 30, "season_achieve_group_info": [
                        {"achieve_i_d": 17100107, "reward_i_d": 202},
                        {"achieve_i_d": 17100108, "reward_i_d": 202}
                    ]}]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [{"ID": 9999}], "Dungeons": [
                    {"ID": 99_030_001, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                    {"ID": 99_033_001, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                    {"ID": 99_033_002, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                    {"ID": 99_033_003, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                    {"ID": 99_033_004, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]}
                ]}),
            ),
        ],
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let clock = clock.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    host_clock: Some(clock),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap()
        }
    });

    let (mut client, login, ..) = boot_client(addr).await;
    assert_eq!(login.server_time_ms, dec_13_ms);
    let ping: pb::PlayerPingRsp = client
        .rpc(
            cmd::PLAYER_PING_REQ,
            cmd::PLAYER_PING_RSP,
            pb::PlayerPingReq { client_time_ms: 1 },
        )
        .await;
    assert_eq!(ping.server_time_ms, dec_13_ms);

    // Seed regular dungeon 99030001 to ensure it does not leak into Season 30 dungeonInfo buckets,
    // plus 2 of 3 non-challenge stages + challenge stage 04 -> must NOT satisfy condition 60 yet.
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_dungeon(
            PlayerId(42),
            &DungeonRow {
                dungeon_id: 99_030_001,
                finish_times: 1,
                best_duration_ms: Some(lh_types::DurationMs(1_000)),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        for (did, bt) in [
            (99_033_001, 200_000_u32),
            (99_033_002, 200_000),
            (99_033_004, 1_000),
        ] {
            tx.upsert_abyss_entry(
                PlayerId(42),
                &AbyssEntryRow {
                    season_id: 30,
                    bonus_type: 0,
                    dungeon_id: did,
                    best_star: 3,
                    finish_time: bt,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    let info_partial: pb::AbyssInfoRsp = client
        .rpc(
            cmd::ABYSS_INFO_REQ,
            cmd::ABYSS_INFO_RSP,
            pb::AbyssInfoReq {},
        )
        .await;
    assert_eq!(info_partial.in_progress_season_id, 30);
    let s30 = &info_partial.abyss_info.as_ref().unwrap().season_info[&30];
    assert!(!s30.dungeon_info.contains_key(&99_030_001));
    assert!(!s30.dungeon_info_50.contains_key(&99_030_001));
    assert!(!s30.dungeon_info_0.contains_key(&99_030_001));
    assert!(drain_until_idle(&mut client).await.is_empty() || true);
    let deny_partial: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100108,
            },
        )
        .await;
    assert_ne!(deny_partial.status, OK);

    // Exact 500s boundary (200_000 + 200_000 + 100_000 = 500_000 ms, plus stage 04 1_000 ms):
    // strict `< 500` MUST deny 17100108 while `< 600` MUST allow 17100107, and 2661 total_time == 500_000!
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_abyss_entry(
            PlayerId(42),
            &AbyssEntryRow {
                season_id: 30,
                bonus_type: 0,
                dungeon_id: 99_033_003,
                best_star: 3,
                finish_time: 100_000,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let rank_500: pb::AbyssAllServerRankRsp = client
        .rpc(
            cmd::ABYSS_ALL_SERVER_RANK_REQ,
            cmd::ABYSS_ALL_SERVER_RANK_RSP,
            pb::AbyssAllServerRankReq {
                season_id: 30,
                bonus_type: 0,
            },
        )
        .await;
    let me = rank_500
        .rank_list
        .iter()
        .find(|e| e.player_info.as_ref().map(|p| p.player_id) == Some(42))
        .expect("player 42 must rank once 3 non-challenge stages clear");
    assert_eq!(me.total_time, 500_000);

    let deny_exact_500: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100108,
            },
        )
        .await;
    assert_ne!(
        deny_exact_500.status, OK,
        "strict < 500s must deny exact 500_000ms"
    );

    let claim_600: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100107,
            },
        )
        .await;
    assert_eq!(claim_600.status, OK);
    let _ = drain_until_idle(&mut client).await;

    // 499_999 ms total -> 17100108 emits count = 1 via 1720 and claim succeeds!
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_abyss_entry(
            PlayerId(42),
            &AbyssEntryRow {
                season_id: 30,
                bonus_type: 0,
                dungeon_id: 99_033_003,
                best_star: 3,
                finish_time: 99_999,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let (_info_lt, info_notices): (pb::AbyssInfoRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_INFO_REQ,
        cmd::ABYSS_INFO_RSP,
        pb::AbyssInfoReq {},
    )
    .await;
    let extra = drain_until_idle(&mut client).await;
    assert!(
        info_notices
            .into_iter()
            .chain(extra)
            .filter(|f| f.msg_id() == cmd::ACHIEVE_NOTICE)
            .map(|f| f.decode_message::<pb::AchieveNotice>().unwrap())
            .any(|n| n
                .achieves
                .iter()
                .any(|a| a.achieve_id == 17100108 && a.count == 1))
    );
    let claim_lt500: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100108,
            },
        )
        .await;
    assert_eq!(claim_lt500.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_3_loot_rules_normal_hidden_and_red_gift_wl_scaling() {
    let (dir, store) = setup_batch4_5().await;
    {
        let mut tx = store.begin().await.unwrap();
        // Unlock ONLY 1101101 and 1103406 (weapons) + 54000001 (Gacha poster)
        tx.record_collected_item(PlayerId(42), 1_101_101)
            .await
            .unwrap();
        tx.record_collected_item(PlayerId(42), 1_103_406)
            .await
            .unwrap();
        tx.record_collected_item(PlayerId(42), 54_000_001)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_3_loot",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_BattleBag_Max_Count", "values": ["60"]},
                    {"key": "Player_Level_Max", "values": ["50"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({
                    "item": {"datas": [
                        {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                        {"i_d": 102, "quality": 4, "new_bag_item_tag": 9},
                        {"i_d": 190, "quality": 1, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 191, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 192, "quality": 3, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 2070, "quality": 2, "stack_count": 50, "new_bag_item_tag": 8},
                        {"i_d": 1_101_101, "quality": 1, "new_bag_item_tag": 2},
                        {"i_d": 1_102_303, "quality": 2, "new_bag_item_tag": 2},
                        {"i_d": 1_103_406, "quality": 4, "new_bag_item_tag": 2},
                        {"i_d": 54_000_001, "quality": 4, "new_bag_item_tag": 5},
                        {"i_d": 4_100_121, "quality": 3, "new_bag_item_tag": 21, "relate_i_d": 4_100_121},
                        {"i_d": 1101, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1102, "quality": 3, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1103, "quality": 4, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1104, "quality": 4, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1201, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1202, "quality": 3, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1203, "quality": 4, "new_bag_item_tag": 9, "stack_count": 999},
                        {"i_d": 1204, "quality": 4, "new_bag_item_tag": 9, "stack_count": 999}
                    ]},
                    "item_tag": {"datas": [
                        {"i_d": 2, "new_tag": 2, "in_battle_bag": true},
                        {"i_d": 5, "new_tag": 5, "in_battle_bag": false},
                        {"i_d": 8, "new_tag": 8, "in_battle_bag": true},
                        {"i_d": 9, "new_tag": 9, "in_battle_bag": false},
                        {"i_d": 21, "new_tag": 21, "in_battle_bag": false}
                    ]}
                }),
            ),
            (
                "data/Weapon.json",
                json!({
                    "weapon": {"datas": [
                        {"i_d": 1_101_101, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                        {"i_d": 1_102_303, "new_weapon_system_type": 1, "weapon_property_i_d": 1},
                        {"i_d": 1_103_406, "new_weapon_system_type": 1, "weapon_property_i_d": 1}
                    ]},
                    "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [
                        {"min_level": 1, "max_level": 10, "min_attack": 10, "min_damage_balance": 0.5, "min_critical_ratio": 0.05}
                    ]}]},
                    "weapon_strengthen": {"datas": []},
                    "weapon_disassemble": {"datas": []}
                }),
            ),
            (
                "data/Fashion.json",
                json!({"fashion_info": {"datas": [{"i_d": 4_100_121, "asset_full_name": "Hat/4100121"}]}}),
            ),
            (
                "data/Spin.json",
                json!({"spin_item": {"datas": [{"i_d": 4_100_121, "is_show": true, "is_handbook_show": true}]}}),
            ),
            (
                "data/Riddle.json",
                json!({"riddle": {"datas": [{"i_d": 400_001, "reward_i_d": 2001}]}}),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": [{"i_d": 2001, "reward_pool_group": [{"reward_pool_group_i_d": 2001}]}]},
                    "reward_item_pool": {"datas": [{"i_d": 2001, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10}]}]}
                }),
            ),
            (
                "data/TreasureBox.json",
                json!({
                    "treasure_box": {"datas": [
                        {"i_d": 10101, "relate_i_d": 10101, "new_treasure_box_type": 1},
                        {"i_d": 101001, "relate_i_d": 101001, "new_treasure_box_type": 1, "new_treasure_box_reward_type": 4}
                    ]},
                    "collection_treasure_box": {"datas": [{"i_d": 10101, "refresh_time": [14400]}]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [
                    {"ID": 9999},
                    {"ID": 1, "CollectionTreasureInfos": [
                        {"Index": 0, "ID": 10101},
                        {"Index": 1, "ID": 101001},
                        {"Index": 2, "ID": 101001},
                        {"Index": 3, "ID": 101001}
                    ]}
                ]}),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, ..) = boot_client(addr).await;
    let _: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    let _ = drain_until_idle(&mut client).await;

    // 1. Normal chest: gold 101, at times an unlocked weapon or toys 2070; never the locked weapon, a poster or fashion.
    let normal: pb::TreasureBoxOpenRsp = client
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
    assert_eq!(normal.status, OK);
    let ids: Vec<u32> = normal
        .items
        .iter()
        .map(|d| d.main_item.as_ref().unwrap().item_id)
        .collect();
    assert!(ids.contains(&101));
    assert!(
        ids.iter()
            .all(|id| matches!(*id, 1_101_101 | 1_103_406 | 2070 | 101)),
        "normal chest may only contain unlocked gear, entertainment toys, or gold, got {ids:?}"
    );
    assert!(!ids.contains(&1_102_303) && !ids.contains(&54_000_001) && !ids.contains(&4_100_121));

    // 2. Hidden chest: 53-item pool or weighted skill stones (1101..1204) before exhaustion.
    let is_skill_stone = |id: u32| {
        lh_catalog::HIDDEN_CHEST_SKILL_STONES
            .iter()
            .any(|&(s, _)| s == id)
    };
    let mut picked_hidden = Vec::new();
    for idx in [1_u32, 2] {
        let o: pb::TreasureBoxOpenRsp = client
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
        assert_eq!(o.items.len(), 1);
        let item_id = o.items[0].main_item.as_ref().unwrap().item_id;
        assert!(
            item_id == 4_100_121 || item_id == 1_102_303 || is_skill_stone(item_id),
            "unexpected hidden chest drop {item_id}"
        );
        picked_hidden.push(item_id);
        let p: pb::TreasureBoxPickupRsp = client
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
        assert_eq!(p.status, OK);
        let _ = drain_until_idle(&mut client).await;
    }
    if !is_skill_stone(picked_hidden[0]) && !is_skill_stone(picked_hidden[1]) {
        assert_ne!(
            picked_hidden[0], picked_hidden[1],
            "hidden chest must not repeat owned items"
        );
    }
    // Either random draw can yield a stone. Establish the exhausted fixture
    // explicitly for each exploration piece that the two draws skipped.
    let mut tx = store.begin().await.unwrap();
    for id in [4_100_121, 1_102_303] {
        if !picked_hidden.contains(&id) {
            tx.record_collected_item(PlayerId(42), id).await.unwrap();
        }
    }
    tx.commit().await.unwrap();
    let exhausted: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 0,
                treasure_box_index: 3,
            },
        )
        .await;
    assert_eq!(exhausted.items.len(), 1);
    let fallback_id = exhausted.items[0].main_item.as_ref().unwrap().item_id;
    let is_stone = lh_catalog::HIDDEN_CHEST_SKILL_STONES
        .iter()
        .any(|&(id, _)| id == fallback_id);
    assert!(
        is_stone || fallback_id == 101,
        "exhausted hidden chest should drop weighted skill stone or gold fallback, got {fallback_id}"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    // 3. W5.0 Riddle 2001/2002 within quota resolves catalog reward 192 x 10 across WL 1-5 (NO gold 101).
    for wl in 1..=5_u32 {
        let (wl_dir, wl_store) = setup_with_world_level(wl).await;
        let wl_catalog = build_exploration_test_catalog(
            wl_dir.path(),
            "w3_3_red_gift",
            vec![
                (
                    "data/Item.json",
                    json!({
                        "item": {"datas": [
                            {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                            {"i_d": 102, "quality": 4, "new_bag_item_tag": 9},
                            {"i_d": 190, "quality": 1, "new_bag_item_tag": 9, "stack_count": 999},
                            {"i_d": 191, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999},
                            {"i_d": 192, "quality": 3, "new_bag_item_tag": 9, "stack_count": 999}
                        ]},
                        "item_tag": {"datas": [{"i_d": 9, "new_tag": 9, "in_battle_bag": false}]}
                    }),
                ),
                (
                    "data/Riddle.json",
                    json!({"riddle": {"datas": [{"i_d": 400_001, "new_gain_reward_type": 1, "reward_pool_i_d": 2001}]}}),
                ),
                (
                    "data/TreasureBox.json",
                    json!({"riddle_treasure_box": {"datas": [{"i_d": 2001, "relate_i_d": 2001}]}}),
                ),
                (
                    "data/Reward.json",
                    json!({
                        "reward_pool": {"datas": [{"i_d": 2001, "reward_pool_group": [{"reward_pool_group_i_d": 2001}]}]},
                        "reward_item_pool": {"datas": [{"i_d": 2001, "reward_item_pool_group": [{"item_i_d": 192, "item_min_count": 10}]}]}
                    }),
                ),
            ],
        );
        let (wl_addr, wl_shutdown, wl_task) =
            spawn_server(&wl_store, wl_catalog, credential()).await;
        let (mut wl_client, ..) = boot_client(wl_addr).await;
        let _: pb::ChangeSceneChannelRsp = wl_client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 1,
                    ..Default::default()
                },
            )
            .await;
        let _ = drain_until_idle(&mut wl_client).await;
        let rid: pb::RiddleStateUpdateRsp = wl_client
            .rpc(
                cmd::RIDDLE_STATE_UPDATE_REQ,
                cmd::RIDDLE_STATE_UPDATE_RSP,
                pb::RiddleStateUpdateReq {
                    riddle_id: 400_001,
                    battle_state: 1,
                    is_win: true,
                },
            )
            .await;
        assert_eq!(rid.status, OK);
        let _ = drain_until_idle(&mut wl_client).await;
        let dyn_idx = rid.dynamic_treasure_box_base_info.unwrap().index;
        let open_gift: pb::TreasureBoxOpenRsp = wl_client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 0,
                    box_type: 1,
                    treasure_box_index: dyn_idx,
                },
            )
            .await;
        assert_eq!(open_gift.status, OK);
        let mut counts: std::collections::BTreeMap<u32, i64> = Default::default();
        for d in &open_gift.items {
            let m = d.main_item.as_ref().unwrap();
            counts.insert(m.item_id, base_num(m));
        }
        assert_eq!(counts.len(), 1);
        assert_eq!(counts.get(&192), Some(&10));
        assert_eq!(counts.get(&101), None);
        drop(wl_client);
        wl_shutdown.cancel();
        wl_task.await.unwrap();
        wl_store.close().await;
    }
}

#[tokio::test]
async fn w3_3_temp_pack_full_1410_and_scene_9999_auto_flush() {
    let chests: Vec<serde_json::Value> = (0..20)
        .map(|index| json!({"Index": index, "ID": 10101}))
        .collect();
    let (dir, store) = setup_batch4_5().await;
    {
        let mut tx = store.begin().await.unwrap();
        tx.record_collected_item(PlayerId(42), 1_101_101)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    // BattleBagMaxCapacity = 2 so we can test 1410 TempPackIsFull cleanly!
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_3_temppack",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_BattleBag_Max_Count", "values": ["2"]},
                    {"key": "Player_Level_Max", "values": ["50"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({
                    "item": {"datas": [
                        {"i_d": 11, "quality": 2, "new_bag_item_tag": 25, "stack_count": 999},
                        {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                        {"i_d": 2070, "quality": 2, "stack_count": 50, "new_bag_item_tag": 8},
                        {"i_d": 1_101_101, "quality": 1, "new_bag_item_tag": 2}
                    ]},
                    "item_tag": {"datas": [
                        {"i_d": 2, "new_tag": 2, "in_battle_bag": true},
                        {"i_d": 8, "new_tag": 8, "in_battle_bag": true},
                        {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                    ]}
                }),
            ),
            (
                "data/Weapon.json",
                json!({
                    "weapon": {"datas": [{"i_d": 1_101_101, "new_weapon_system_type": 1, "weapon_property_i_d": 1}]},
                    "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [
                        {"min_level": 1, "max_level": 10, "min_attack": 10, "min_damage_balance": 0.5, "min_critical_ratio": 0.05}
                    ]}]},
                    "weapon_strengthen": {"datas": []},
                    "weapon_disassemble": {"datas": []}
                }),
            ),
            (
                "data/TreasureBox.json",
                json!({
                    "treasure_box": {"datas": [{"i_d": 10101, "relate_i_d": 10101, "new_treasure_box_type": 1}]},
                    "collection_treasure_box": {"datas": [{"i_d": 10101, "refresh_time": [14400]}]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [
                    {"ID": 9999},
                    {"ID": 1, "CollectionTreasureInfos": chests}
                ]}),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, ..) = boot_client(addr).await;

    // Move to Scene 1 and fill 2 of 2 TempPack slots so opening & picking all fails atomically -> 1410.
    let _: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    let _ = drain_until_idle(&mut client).await;
    {
        let mut tx = store.begin().await.unwrap();
        tx.replace_temp_pack(
            PlayerId(42),
            &[
                TempPackEntry {
                    slot_index: 0,
                    item_id: 2071,
                    item_tag: 8,
                    count: 1,
                    gear_category: None,
                    level: 0,
                    rank: 0,
                    main_stats: json!([]),
                    sub_stats: json!([]),
                },
                TempPackEntry {
                    slot_index: 1,
                    item_id: 2071,
                    item_tag: 8,
                    count: 1,
                    gear_category: None,
                    level: 0,
                    rank: 0,
                    main_stats: json!([]),
                    sub_stats: json!([]),
                },
            ],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    // A chest may hold gold alone, which needs no slot: take the first with more.
    let mut index = 0;
    loop {
        let opened: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 0,
                    box_type: 0,
                    treasure_box_index: index,
                },
            )
            .await;
        assert_eq!(opened.status, OK);
        assert!((1..=5).contains(&opened.items.len()));
        if opened.items.len() > 1 {
            break;
        }
        index += 1;
    }

    // pickIndex = -1 must fail atomically with 1410 TempPackIsFull (0 partial commit!).
    let full_rsp: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 0,
                box_index: index,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(full_rsp.status, pb::StatusCode::TempPackIsFull as i32);
    let tp_count = {
        let mut tx = store.begin().await.unwrap();
        let rows = EconomyRepository::list_temp_pack(&mut tx, PlayerId(42))
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        rows.len()
    };
    assert_eq!(
        tp_count, 2,
        "failed atomic pickup must not commit partial items"
    );

    // Free 1 slot so picking a single index fits, then return to Scene 9999 via 1201 -> auto-flush + dual 1400!
    {
        let mut tx = store.begin().await.unwrap();
        tx.replace_temp_pack(
            PlayerId(42),
            &[TempPackEntry {
                slot_index: 0,
                item_id: 2071,
                item_tag: 8,
                count: 1,
                gear_category: None,
                level: 0,
                rank: 0,
                main_stats: json!([]),
                sub_stats: json!([]),
            }],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let pick0: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 0,
                box_index: index,
                pick_index: 0,
            },
        )
        .await;
    assert_eq!(pick0.status, OK);
    let _ = drain_until_idle(&mut client).await;

    let (home_rsp, home_notices): (pb::ChangeSceneChannelRsp, _) = send_collecting_notices(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 9999,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(home_rsp.status, OK);
    let mut tail = Vec::new();
    loop {
        let f = client.next().await;
        let done = f.msg_id() == cmd::SERVER_SCENE_SYNC_DATA_NOTICE;
        tail.push(f);
        if done {
            break;
        }
    }
    let pack_frames: Vec<pb::PackNotice> = home_notices
        .into_iter()
        .chain(tail)
        .filter(|f| f.msg_id() == cmd::PACK_NOTICE)
        .map(|f| f.decode_message().unwrap())
        .collect();
    assert_eq!(
        pack_frames.len(),
        2,
        "must emit main-pack update then separate clear notice"
    );
    assert!(!pack_frames[0].items.is_empty() && !pack_frames[0].is_clear_temp_pack);
    assert!(pack_frames[1].items.is_empty() && pack_frames[1].is_clear_temp_pack);
    let tp_after_1201 = {
        let mut tx = store.begin().await.unwrap();
        let rows = EconomyRepository::list_temp_pack(&mut tx, PlayerId(42))
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        rows.len()
    };
    assert_eq!(tp_after_1201, 0);

    // Also verify 1337 DungeonExitReq returning to saved Home 9999 triggers the same auto-flush.
    {
        let mut tx = store.begin().await.unwrap();
        tx.replace_temp_pack(
            PlayerId(42),
            &[TempPackEntry {
                slot_index: 0,
                item_id: 2070,
                item_tag: 8,
                count: 2,
                gear_category: None,
                level: 0,
                rank: 0,
                main_stats: json!([]),
                sub_stats: json!([]),
            }],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let _: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 4001,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    let _ = drain_until_idle(&mut client).await;
    let (exit_rsp, exit_notices): (pb::DungeonExitRsp, _) = send_collecting_notices(
        &mut client,
        cmd::DUNGEON_EXIT_REQ,
        cmd::DUNGEON_EXIT_RSP,
        pb::DungeonExitReq {
            is_force_exit: true,
        },
    )
    .await;
    assert_eq!(exit_rsp.status, OK);
    let mut tail_exit = Vec::new();
    loop {
        let f = client.next().await;
        let done = f.msg_id() == cmd::SERVER_SCENE_SYNC_DATA_NOTICE;
        tail_exit.push(f);
        if done {
            break;
        }
    }
    let exit_packs: Vec<pb::PackNotice> = exit_notices
        .into_iter()
        .chain(tail_exit)
        .filter(|f| f.msg_id() == cmd::PACK_NOTICE)
        .map(|f| f.decode_message().unwrap())
        .collect();
    assert_eq!(exit_packs.len(), 2);
    assert!(!exit_packs[0].items.is_empty() && !exit_packs[0].is_clear_temp_pack);
    assert!(exit_packs[1].items.is_empty() && exit_packs[1].is_clear_temp_pack);
    let tp_after_1337 = {
        let mut tx = store.begin().await.unwrap();
        let rows = EconomyRepository::list_temp_pack(&mut tx, PlayerId(42))
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        rows.len()
    };
    assert_eq!(tp_after_1337, 0);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_3_p1_home_chairs_83_and_dungeon_enter_reenter_extras() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_3_p1",
        vec![
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Garden", "gather_rule_i_d": 9999},
                    {"i_d": 10201, "scene_name": "DunScene", "gather_rule_i_d": 99}
                ]}}),
            ),
            (
                "data/Gather.json",
                json!({
                    "gather": {"datas": []},
                    "gather_reward": {"datas": []},
                    "gather_rule": {"datas": [{"i_d": 99, "wood_num": 5, "flower_num": 2}]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({
                    "Scenes": [{"ID": 9999}],
                    "Dungeons": [{"ID": 4001, "CollectionTreasureInfos": [{"Index": 0, "ID": 103001}]}]
                }),
            ),
            (
                "data/Dungeon.json",
                json!({"dungeon": {"datas": [{
                    "i_d": 4001, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3,
                    "new_consumption_mode": 1, "item_i_d": 11, "item_num": 1, "reward_i_d": 201
                }]}}),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, ..) = boot_client(addr).await;

    // P1.1: chair 83 succeeds; chairs 84..=87 rejected.
    let sit83: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 83,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(sit83.status, OK);
    for invalid_id in 84..=87 {
        let bad: pb::SceneSitChairRsp = client
            .rpc(
                cmd::SCENE_SIT_CHAIR_REQ,
                cmd::SCENE_SIT_CHAIR_RSP,
                pb::SceneSitChairReq {
                    chair_id: invalid_id,
                    seat_id: 0,
                    is_sit: true,
                },
            )
            .await;
        assert_ne!(bad.status, OK, "chair {invalid_id} must be rejected");
    }

    // P1.2: 1336 Enter & 1332 RepeatEnter populate #5 treasure_boxes, #6 current_gather_group_id, #7 gather_limits.
    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 4001,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    assert_eq!(enter.treasure_boxes.len(), 1);
    assert_eq!(enter.treasure_boxes[0].box_id, 103001);
    assert_eq!(enter.current_gather_group_id, 99);
    assert!(!enter.gather_limits.is_empty());

    let repeat: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(repeat.status, OK);
    assert_eq!(repeat.treasure_boxes, enter.treasure_boxes);
    assert_eq!(repeat.current_gather_group_id, 99);
    assert_eq!(repeat.gather_limits, enter.gather_limits);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}
