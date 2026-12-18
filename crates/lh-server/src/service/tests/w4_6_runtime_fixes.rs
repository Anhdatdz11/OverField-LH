use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5},
    *,
};
use bytes::{BufMut, BytesMut};
use lh_application::{
    boot::{BootReader, Query},
    handlers::{
        combat_and_dungeon::{AbyssEntryRow, CombatDungeonRepository},
        progression::ProgressionRepository,
    },
    ports::{Repository, UnitOfWork},
};
use lh_catalog::{ABYSS_REGULAR_SEASON_ID, parse_cn_datetime};
use lh_net::FrameCodec;
use lh_types::MsgId;
use prost::Message;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::Duration,
};
use tokio_util::codec::Encoder;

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

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn drain_all(client: &mut Client) -> Vec<Frame> {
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

async fn raw_http_call(addr: std::net::SocketAddr, req: &str) -> (String, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let hdr = std::str::from_utf8(&buf[..split]).unwrap().to_owned();
    let body = buf[split + 4..].to_vec();
    (hdr, body)
}

async fn boot_with_notices(address: std::net::SocketAddr) -> (Client, Vec<Frame>) {
    let (mut client, _, _, _, _) = boot_client(address).await;
    let notices = drain_all(&mut client).await;
    (client, notices)
}

fn build_w4_6_abyss_catalog(dir: &std::path::Path, name: &str) -> VerifiedCatalog {
    build_exploration_test_catalog(
        dir,
        name,
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101", "102"]}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home", "new_scene_type": 2},
                    {"i_d": 30001, "scene_name": "Abyss30001", "new_scene_type": 4}
                ]}}),
            ),
            (
                "data/Dungeon.json",
                json!({
                    "dungeon_config": {"datas": [
                        {"i_d": 99_000_004, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_030_001, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_030_002, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_030_003, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_030_004, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_031_001, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_031_002, "scene_i_d": 30001, "new_dungeon_type": 5},
                        {"i_d": 99_031_003, "scene_i_d": 30001, "new_dungeon_type": 5}
                    ]},
                    "dungeon_quest": {"datas": [
                        {"i_d": 99_030_001, "dungeon_quest_i_d_lst": [17100101]}
                    ]}
                }),
            ),
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 17010004, "new_achieve_condition": 6, "param": [99_000_004], "count_param": 1},
                    {"i_d": 17100101, "new_achieve_condition": 59, "param": [0], "count_param": 1},
                    {"i_d": 17100102, "new_achieve_condition": 59, "param": [0], "count_param": 2},
                    {"i_d": 17100103, "new_achieve_condition": 59, "param": [0], "count_param": 3},
                    {"i_d": 17100108, "new_achieve_condition": 60, "param": [500_000], "count_param": 1},
                    {"i_d": 17203001, "new_achieve_condition": 6, "param": [99_030_004], "count_param": 1}
                ]}}),
            ),
            (
                "data/Abyss.json",
                json!({
                    "abyss_season": {"datas": [
                        {"i_d": 9_000_001, "season_stage": 9_000_001, "season_achieve": 9_000_001},
                        {
                            "i_d": 30,
                            "season_stage": 30,
                            "season_achieve": 30,
                            "start_time": "2026-12-12 05:00:00",
                            "end_time": "2026-12-25 23:59:59"
                        },
                        {
                            "i_d": 31,
                            "season_stage": 31,
                            "season_achieve": 31,
                            "start_time": "2026-12-26 05:00:00",
                            "end_time": "2027-01-08 23:59:59"
                        }
                    ]},
                    "abyss_stage": {"datas": [
                        {"i_d": 9_000_001, "abyss_stage_group_info": [
                            {"dungeon_i_d": 99_000_004, "is_challenge_dungeon": false}
                        ]},
                        {"i_d": 30, "abyss_stage_group_info": [
                            {"dungeon_i_d": 99_030_001, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_030_002, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_030_003, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_030_004, "is_challenge_dungeon": true}
                        ]},
                        {"i_d": 31, "abyss_stage_group_info": [
                            {"dungeon_i_d": 99_031_001, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_031_002, "is_challenge_dungeon": false},
                            {"dungeon_i_d": 99_031_003, "is_challenge_dungeon": false}
                        ]}
                    ]},
                    "season_achieve": {"datas": [
                        {"i_d": 9_000_001, "season_achieve_group_info": [
                            {"achieve_i_d": 17010004, "reward_i_d": 201}
                        ]},
                        {"i_d": 30, "season_achieve_group_info": [
                            {"achieve_i_d": 17100101, "reward_i_d": 201},
                            {"achieve_i_d": 17100102, "reward_i_d": 201},
                            {"achieve_i_d": 17100103, "reward_i_d": 201},
                            {"achieve_i_d": 17100108, "reward_i_d": 201},
                            {"achieve_i_d": 17203001, "reward_i_d": 201}
                        ]},
                        {"i_d": 31, "season_achieve_group_info": [
                            {"achieve_i_d": 17100101, "reward_i_d": 201},
                            {"achieve_i_d": 17100102, "reward_i_d": 201},
                            {"achieve_i_d": 17100103, "reward_i_d": 201}
                        ]}
                    ]}
                }),
            ),
        ],
    )
}

#[tokio::test]
async fn w4_6_abyss_preserves_claimed_conditions_runtime_state_and_isolates_seasons() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_6_abyss_catalog(dir.path(), "w4_6_abyss");
    let season30_ts = parse_cn_datetime("2026-12-18 12:00:00").unwrap();
    let season31_ts = parse_cn_datetime("2026-12-28 12:00:00").unwrap();

    // Seed clears in regular season 9000001 + season 30 with mixed bonus_type edge cases:
    // Stage 1..3 bonus 0 sum to 500_000 ms (does NOT meet strict < 500_000), while stage 3 has
    // challenge 99030004 (1ms) ignored by normal stage total!
    {
        let mut tx = store.begin().await.unwrap();
        for (sid, did, bonus, time) in [
            (9_000_001, 99_000_004, 0, 50_000),
            (30, 99_030_001, 0, 166_666),
            (30, 99_030_002, 0, 166_667),
            (30, 99_030_003, 0, 166_667),
            (30, 99_030_004, 0, 1_000),
            // Different bonus_type (1) on only 2 of 3 stages must NOT combine with bonus 0!
            (30, 99_030_001, 1, 1_000),
            (30, 99_030_002, 1, 1_000),
        ] {
            tx.upsert_abyss_entry(
                PlayerId(42),
                &AbyssEntryRow {
                    season_id: sid,
                    bonus_type: bonus,
                    dungeon_id: did,
                    best_star: 3,
                    finish_time: time,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    let clock = Arc::new(FixedClock(AtomicI64::new(season30_ts * 1_000)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let ctrl_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ctrl_addr = ctrl_listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let ctrl_ctx = crate::control::ControlRuntimeContext::from_catalog(PlayerId(42), &catalog.0);
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            default_player: Some(PlayerId(42)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let ctrl_task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            crate::control::run_with_runtime(ctrl_listener, shutdown, store, Some(ctrl_ctx))
                .await
                .unwrap()
        }
    });

    let (mut client, _) = boot_with_notices(addr).await;

    // 500_000 ms fails strict `< 500_000`; claiming 17100108 must fail.
    let fail_500s: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100108,
            },
        )
        .await;
    assert_ne!(fail_500s.status, OK);

    // Lower stage 3 to 166_666 ms -> total = 500_000 - 1 = 499_999 ms (< 500_000) -> succeeds!
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_abyss_entry(
            PlayerId(42),
            &AbyssEntryRow {
                season_id: 30,
                bonus_type: 0,
                dungeon_id: 99_030_003,
                best_star: 3,
                finish_time: 166_666,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let (ok_500s, _): (pb::AbyssQuestRewardRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_QUEST_REWARD_REQ,
        cmd::ABYSS_QUEST_REWARD_RSP,
        pb::AbyssQuestRewardReq {
            season_id: 30,
            condition_id: 17100108,
        },
    )
    .await;
    assert_eq!(ok_500s.status, OK);
    let _ = drain_all(&mut client).await;

    // Claim 稳定区 IV (17010004 in 9000001) & 当前周期 1/2/3 (17100101..103 in 30).
    for (sid, cid) in [
        (ABYSS_REGULAR_SEASON_ID, 17010004),
        (30, 17100101),
        (30, 17100102),
        (30, 17100103),
    ] {
        let (rsp, _): (pb::AbyssQuestRewardRsp, _) = send_collecting_notices(
            &mut client,
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: sid,
                condition_id: cid,
            },
        )
        .await;
        assert_eq!(rsp.status, OK);
        let _ = drain_all(&mut client).await;
    }

    // Duplicate claim with new request key returns error with zero extra gold!
    let gold_before = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 101)
        .map_or(0, |s| s.count);
    let dup: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100101,
            },
        )
        .await;
    assert_ne!(dup.status, OK);
    let gold_after = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 101)
        .map_or(0, |s| s.count);
    assert_eq!(gold_before, gold_after);

    // Opening AbyssInfo (2111) MUST NOT filter out claimed 17010004 / 17100101..103 / 17100108 from 1720 AchieveNotice!
    let (info_rsp, info_notices): (pb::AbyssInfoRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_INFO_REQ,
        cmd::ABYSS_INFO_RSP,
        pb::AbyssInfoReq {},
    )
    .await;
    assert_eq!(info_rsp.status, OK);
    let info_tail = drain_all(&mut client).await;
    let emitted_achieves: BTreeMap<u32, u64> = info_notices
        .into_iter()
        .chain(info_tail)
        .filter(|f| f.msg_id() == cmd::ACHIEVE_NOTICE)
        .flat_map(|f| f.decode_message::<pb::AchieveNotice>().unwrap().achieves)
        .map(|a| (a.achieve_id, a.count))
        .collect();
    for expected in [
        17010004_u32,
        17100101,
        17100102,
        17100103,
        17100108,
        17203001,
    ] {
        assert!(
            emitted_achieves.get(&expected).copied().unwrap_or(0) >= 1,
            "missing claimed/met Abyss condition {expected} in 1720: {emitted_achieves:?}"
        );
    }

    // Verify GET /local/runtime-state returns claimed_conditions & rejects browser Origin header.
    let (hdr_origin, _) = raw_http_call(
        ctrl_addr,
        &format!("GET /local/runtime-state HTTP/1.1\r\nHost: {ctrl_addr}\r\nOrigin: https://evil.example\r\n\r\n"),
    )
    .await;
    assert!(hdr_origin.starts_with("HTTP/1.1 400"));

    let (hdr, body) = raw_http_call(
        ctrl_addr,
        &format!("GET /local/runtime-state HTTP/1.1\r\nHost: {ctrl_addr}\r\n\r\n"),
    )
    .await;
    assert!(hdr.starts_with("HTTP/1.1 200 OK"), "{hdr}");
    let runtime_json: Value = serde_json::from_slice(&body).unwrap();
    let claimed_rt: Vec<u64> = runtime_json["abyss"]["claimed_conditions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(
        claimed_rt,
        vec![17010004, 17100101, 17100102, 17100103, 17100108]
    );

    // Re-login and re-open AbyssInfo (2111): claimed conditions MUST remain projected in 1720
    // and replaying 2113 MUST remain rejected with zero extra gold.
    drop(client);
    tokio::time::sleep(Duration::from_millis(60)).await;
    let (mut client, _) = boot_with_notices(addr).await;
    let (relog_info_rsp, relog_notices): (pb::AbyssInfoRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_INFO_REQ,
        cmd::ABYSS_INFO_RSP,
        pb::AbyssInfoReq {},
    )
    .await;
    assert_eq!(relog_info_rsp.status, OK);
    let relog_tail = drain_all(&mut client).await;
    let relog_achieves: BTreeMap<u32, u64> = relog_notices
        .into_iter()
        .chain(relog_tail)
        .filter(|f| f.msg_id() == cmd::ACHIEVE_NOTICE)
        .flat_map(|f| f.decode_message::<pb::AchieveNotice>().unwrap().achieves)
        .map(|a| (a.achieve_id, a.count))
        .collect();
    for expected in [17010004_u32, 17100101, 17100102, 17100103, 17100108] {
        assert!(
            relog_achieves.get(&expected).copied().unwrap_or(0) >= 1,
            "missing claimed Abyss condition {expected} after relogin in 1720: {relog_achieves:?}"
        );
    }
    let relog_dup: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 30,
                condition_id: 17100101,
            },
        )
        .await;
    assert_ne!(relog_dup.status, OK);
    let gold_relog_after = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 101)
        .map_or(0, |s| s.count);
    assert_eq!(gold_relog_after, gold_after);

    // Season 30 -> 31 isolation:
    // 17100101..103 claimed in season 30 MUST NOT leak into WorldAchievements, is_achieve_claimed_anywhere,
    // DungeonView for 99030001 once season 31 is active (Wait: 99030001 belongs to season 30 in find_stage_season),
    // or season 31 claims!
    let boot_world = store
        .boot_state(PlayerId(42), Query::WorldAchievements)
        .await
        .unwrap();
    assert!(!boot_world.rewarded_achieves.contains(&17100101));
    {
        let mut tx = store.begin().await.unwrap();
        assert!(
            !tx.is_achieve_claimed_anywhere(PlayerId(42), 17100101)
                .await
                .unwrap()
        );
        tx.upsert_abyss_entry(
            PlayerId(42),
            &AbyssEntryRow {
                season_id: 31,
                bonus_type: 0,
                dungeon_id: 99_031_001,
                best_star: 3,
                finish_time: 10_000,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    clock.0.store(season31_ts * 1_000, Ordering::SeqCst);

    let (s31_claim, _): (pb::AbyssQuestRewardRsp, _) = send_collecting_notices(
        &mut client,
        cmd::ABYSS_QUEST_REWARD_REQ,
        cmd::ABYSS_QUEST_REWARD_RSP,
        pb::AbyssQuestRewardReq {
            season_id: 31,
            condition_id: 17100101,
        },
    )
    .await;
    assert_eq!(
        s31_claim.status, OK,
        "season 31 must allow fresh claim of shared 17100101"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    ctrl_task.await.unwrap();
    store.close().await;
}

fn build_w4_6_bp_4season_catalog(dir: &std::path::Path, name: &str) -> VerifiedCatalog {
    build_exploration_test_catalog(
        dir,
        name,
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "BattlePass_BuyExp_Currency", "values": ["102:50:100"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 101, "new_bag_item_tag": 9},
                    {"i_d": 102, "new_bag_item_tag": 9},
                    {"i_d": 108, "new_bag_item_tag": 9}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [{"i_d": 9999, "scene_name": "Home"}]}}),
            ),
            (
                "data/Activity.json",
                json!({"activity": {"datas": [
                    {"i_d": 10000, "new_activity_type": 3, "activity_i_d": 10000, "opening_time": "2025-01-01 00:00:00", "closing_time": "2025-01-31 23:59:59"},
                    {"i_d": 10090, "new_activity_type": 3, "activity_i_d": 10090, "opening_time": "2025-10-01 00:00:00", "closing_time": "2025-10-31 23:59:59"},
                    {"i_d": 26_012_970, "new_activity_type": 3, "activity_i_d": 10100, "opening_time": "2026-01-29 00:00:00", "closing_time": "2026-02-28 23:59:59"},
                    {"i_d": 260_815_070, "new_activity_type": 3, "activity_i_d": 10190, "opening_time": "2026-11-01 00:00:00", "closing_time": "2026-11-30 23:59:59"}
                ]}}),
            ),
            (
                "data/BattlePass.json",
                json!({
                    "battle_pass": {"datas": [
                        {
                            "i_d": 10000, "shop_i_d": 100000, "max_exp": 15000,
                            "day_quest_i_d": 10001, "week_quest_i_d": 10002, "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 11}, {"item_i_d": 102, "item_num": 1}]}
                            ]
                        },
                        {
                            "i_d": 10090, "shop_i_d": 100090, "max_exp": 15000,
                            "day_quest_i_d": 10001, "week_quest_i_d": 10002, "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 22}]}
                            ]
                        },
                        {
                            "i_d": 10100, "shop_i_d": 100100, "max_exp": 15000,
                            "day_quest_i_d": 10001, "week_quest_i_d": 10002, "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 33}]}
                            ]
                        },
                        {
                            "i_d": 10190, "shop_i_d": 100190, "max_exp": 15000,
                            "day_quest_i_d": 10001, "week_quest_i_d": 10002, "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 100}, {"item_i_d": 102, "item_num": 10}]},
                                {"level": 2, "battle_pass_reward": [{"item_i_d": 101, "item_num": 200}, {"item_i_d": 102, "item_num": 20}]}
                            ]
                        }
                    ]},
                    "battle_pass_queset": {"datas": [
                        {"i_d": 10001, "battle_pass_queset_item": [{"achieve_i_d": 9901, "exp": 200}]},
                        {"i_d": 10002, "battle_pass_queset_item": []},
                        {"i_d": 10023, "battle_pass_queset_item": []}
                    ]}
                }),
            ),
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 9901, "new_achieve_condition": 82, "new_function_of_achievement": 19, "count_param": 1}
                ]}}),
            ),
            (
                "data/Shop.json",
                json!({
                    "info": {"datas": [
                        {"i_d": 400, "grid_i_d": 400, "new_shop_type": 2},
                        {"i_d": 100000, "grid_i_d": 100000, "new_shop_type": 5},
                        {"i_d": 100090, "grid_i_d": 100090, "new_shop_type": 5},
                        {"i_d": 100100, "grid_i_d": 100100, "new_shop_type": 5},
                        {"i_d": 100190, "grid_i_d": 100190, "new_shop_type": 5}
                    ]},
                    "grid": {"datas": [
                        {"i_d": 400, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 400, "buy_max_count": 1}]},
                        {"i_d": 100000, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100000, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]},
                        {"i_d": 100090, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100090, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]},
                        {"i_d": 100100, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100100, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]},
                        {"i_d": 100190, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100190, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]}
                    ]},
                    "pool": {"datas": [
                        {"i_d": 400, "items": [{"item_i_d": 101, "item_num": 50, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100000, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100090, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100100, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100190, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]}
                    ]}
                }),
            ),
        ],
    )
}

#[tokio::test]
async fn w4_6_battle_pass_selector_rotation_and_per_season_isolation() {
    let dec18 = parse_cn_datetime("2026-12-18 10:30:00").unwrap();
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_6_bp_4season_catalog(dir.path(), "w4_6_bp4");

    // 1. Verify monthly modulo rotation wraps deterministically across all seasons & year boundaries.
    let seasons = catalog.0.battle_pass_seasons();
    assert_eq!(seasons.len(), 4);
    let jan27 = parse_cn_datetime("2027-01-15 10:00:00").unwrap();
    let feb27 = parse_cn_datetime("2027-02-15 10:00:00").unwrap();
    let mar27 = parse_cn_datetime("2027-03-15 10:00:00").unwrap();
    let apr27 = parse_cn_datetime("2027-04-15 10:00:00").unwrap();
    assert_eq!(
        catalog
            .0
            .resolve_battle_pass_selection(dec18, None, "monthly", 202612)
            .unwrap()
            .1,
        10000
    );
    assert_eq!(
        catalog
            .0
            .resolve_battle_pass_selection(jan27, None, "monthly", 202612)
            .unwrap()
            .1,
        10090
    );
    assert_eq!(
        catalog
            .0
            .resolve_battle_pass_selection(feb27, None, "monthly", 202612)
            .unwrap()
            .1,
        10100
    );
    assert_eq!(
        catalog
            .0
            .resolve_battle_pass_selection(mar27, None, "monthly", 202612)
            .unwrap()
            .1,
        10190
    );
    assert_eq!(
        catalog
            .0
            .resolve_battle_pass_selection(apr27, None, "monthly", 202612)
            .unwrap()
            .1,
        10000
    );

    let clock = Arc::new(FixedClock(AtomicI64::new(dec18 * 1_000)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let ctrl_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ctrl_addr = ctrl_listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let ctrl_ctx = crate::control::ControlRuntimeContext::from_catalog(PlayerId(42), &catalog.0);
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            default_player: Some(PlayerId(42)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let ctrl_task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            crate::control::run_with_runtime(ctrl_listener, shutdown, store, Some(ctrl_ctx))
                .await
                .unwrap()
        }
    });

    // 2. Session A: Active default 10190 -> claim shared quest 9901, buy paid (2101), claim level 1 rewards.
    let (mut client, boot_notices) = boot_with_notices(addr).await;
    let bp_boot: pb::ActivityBattlePassInfoNotice = boot_notices
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert_eq!(bp_boot.info.len(), 1);
    assert_eq!(bp_boot.info[0].activity_id, 260_815_070);

    let qr: pb::GetActivityBattlePassQuestRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
            pb::GetActivityBattlePassQuestRewardReq {
                activity_battle_pass_id: 260_815_070,
                achieve_id: 9901,
            },
        )
        .await;
    assert_eq!(qr.status, OK);
    assert_eq!(qr.add_exp, 200);
    let _ = drain_all(&mut client).await;

    // Issue 2101 with explicit packet/seq so we can verify exact-packet replay even AFTER season switch!
    let (replay_pkt, replay_seq) = client.counters.next(cmd::CREATE_PAY_ORDER_REQ);
    let pay_10190_req = pb::CreatePayOrderReq {
        shop_id: 100190,
        grid_id: 1,
        pool_id: 100190,
        ..Default::default()
    };
    let mut replay_bytes = BytesMut::new();
    FrameCodec::default()
        .encode(
            Frame::message(
                cmd::CREATE_PAY_ORDER_REQ,
                replay_pkt,
                replay_seq,
                &pay_10190_req,
            ),
            &mut replay_bytes,
        )
        .unwrap();
    client
        .socket
        .get_mut()
        .write_all(&replay_bytes)
        .await
        .unwrap();
    client.socket.get_mut().flush().await.unwrap();
    let mut pay_10190_rsp = None;
    for _ in 0..8 {
        let f = client.next().await;
        if f.msg_id() == cmd::CREATE_PAY_ORDER_RSP {
            pay_10190_rsp = Some(f.decode_message::<pb::CreatePayOrderRsp>().unwrap());
            break;
        }
    }
    let pay_10190_rsp = pay_10190_rsp.unwrap();
    assert_eq!(pay_10190_rsp.status, OK);
    let _ = drain_all(&mut client).await;

    let lv_claim: pb::GetActivityBattlePassLevelRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
            pb::GetActivityBattlePassLevelRewardReq {
                activity_battle_pass_id: 260_815_070,
                level: 0,
                is_get_free_reward: false,
            },
        )
        .await;
    assert_eq!(lv_claim.status, OK);
    let _ = drain_all(&mut client).await;

    // Replay 一键领取 (level 0) on 10190: must stay idempotent with zero duplicate item grants.
    let count_101_before_lv_replay = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 101)
        .map_or(0, |s| s.count);
    let lv_replay: pb::GetActivityBattlePassLevelRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
            pb::GetActivityBattlePassLevelRewardReq {
                activity_battle_pass_id: 260_815_070,
                level: 0,
                is_get_free_reward: false,
            },
        )
        .await;
    let _ = drain_all(&mut client).await;
    let count_101_after_lv_replay = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 101)
        .map_or(0, |s| s.count);
    assert_eq!(count_101_after_lv_replay, count_101_before_lv_replay);
    let _ = lv_replay;

    // 3. Switch season to 10000 via control HTTP API BEFORE closing `client`:
    // Exact-packet replay of 10190's committed 2101 packet on the SAME session MUST still replay original receipt!
    let (hdr_sw, body_sw) = raw_http_call(
        ctrl_addr,
        &format!(
            "POST /local/bp-season?bp_id=10000&mode=manual HTTP/1.1\r\nHost: {ctrl_addr}\r\n\r\n"
        ),
    )
    .await;
    assert!(hdr_sw.starts_with("HTTP/1.1 200 OK"), "{hdr_sw}");
    let sw_json: Value = serde_json::from_slice(&body_sw).unwrap();
    assert_eq!(sw_json["battle_pass"]["bp_id"], 10000);
    assert_eq!(sw_json["battle_pass"]["activity_id"], 10000);
    assert_eq!(sw_json["battle_pass"]["shop_id"], 100000);

    let mut replay2 = BytesMut::new();
    FrameCodec::default()
        .encode(
            Frame::message(
                cmd::CREATE_PAY_ORDER_REQ,
                replay_pkt,
                replay_seq,
                &pay_10190_req,
            ),
            &mut replay2,
        )
        .unwrap();
    client.socket.get_mut().write_all(&replay2).await.unwrap();
    client.socket.get_mut().flush().await.unwrap();
    let replayed: pb::CreatePayOrderRsp = client.next().await.decode_message().unwrap();
    assert_eq!(replayed.status, OK);
    assert_eq!(replayed.order_id, pay_10190_rsp.order_id);

    drop(client);
    tokio::time::sleep(Duration::from_millis(60)).await;

    // Relog in `client2` & verify complete isolation on season 10000.
    let (mut client2, notices2) = boot_with_notices(addr).await;
    let bp2: pb::ActivityBattlePassInfoNotice = notices2
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert_eq!(
        bp2.info.len(),
        1,
        "only selected season 10000 may be published"
    );
    assert_eq!(bp2.info[0].activity_id, 10000);
    assert!(!bp2.info[0].has_buy, "season 10000 must start unpaid");
    assert_eq!((bp2.info[0].level, bp2.info[0].total_exp), (1, 0));
    assert!(bp2.info[0].daily_achieve_reward_lst.is_empty());

    let act_chg2: pb::ActivityChangeNotice = notices2
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_CHANGE_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert!(act_chg2.activity_id.contains(&10000));
    assert!(!act_chg2.activity_id.contains(&260_815_070));

    let shop_init2: pb::ShopInitNotice = notices2
        .iter()
        .find(|f| f.msg_id() == cmd::SHOP_INIT_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert!(shop_init2.player_shop.iter().any(|s| s.shop_id == 100000));
    assert!(!shop_init2.player_shop.iter().any(|s| s.shop_id == 100190));

    // Negative controls: stale 100190 fresh key, invalid pool, invalid recipient, stale 10190 quest/level.
    for (shop_id, pool_id, to_player_id) in [
        (100190, 100190, 0),
        (100000, 999999, 0),
        (100000, 100000, 999),
        (400, 400, 0),
    ] {
        let neg: pb::CreatePayOrderRsp = client2
            .rpc(
                cmd::CREATE_PAY_ORDER_REQ,
                cmd::CREATE_PAY_ORDER_RSP,
                pb::CreatePayOrderReq {
                    shop_id,
                    grid_id: 1,
                    pool_id,
                    to_player_id,
                    ..Default::default()
                },
            )
            .await;
        assert_ne!(neg.status, OK);
    }
    let stale_q: pb::GetActivityBattlePassQuestRewardRsp = client2
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
            pb::GetActivityBattlePassQuestRewardReq {
                activity_battle_pass_id: 260_815_070,
                achieve_id: 9901,
            },
        )
        .await;
    assert_ne!(stale_q.status, OK);

    // Buy paid & claim shared quest 9901 cleanly in season 10000!
    let ok_10000: pb::CreatePayOrderRsp = client2
        .rpc(
            cmd::CREATE_PAY_ORDER_REQ,
            cmd::CREATE_PAY_ORDER_RSP,
            pb::CreatePayOrderReq {
                shop_id: 100000,
                grid_id: 1,
                pool_id: 100000,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(ok_10000.status, OK);
    let _ = drain_all(&mut client2).await;

    let qr_10000: pb::GetActivityBattlePassQuestRewardRsp = client2
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
            pb::GetActivityBattlePassQuestRewardReq {
                activity_battle_pass_id: 10000,
                achieve_id: 9901,
            },
        )
        .await;
    assert_eq!(qr_10000.status, OK);
    assert_eq!(qr_10000.add_exp, 200);
    let _ = drain_all(&mut client2).await;

    let count_108 = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 108)
        .map_or(0, |s| s.count);
    assert_eq!(count_108, 1360);
    drop(client2);
    tokio::time::sleep(Duration::from_millis(60)).await;

    // 4. Switch back 10000 -> 10190 and confirm 10190 state remained intact!
    let (hdr_back, _) = raw_http_call(
        ctrl_addr,
        &format!(
            "POST /local/bp-season?bp_id=10190&mode=manual HTTP/1.1\r\nHost: {ctrl_addr}\r\n\r\n"
        ),
    )
    .await;
    assert!(hdr_back.starts_with("HTTP/1.1 200 OK"));
    let (client3, notices3) = boot_with_notices(addr).await;
    let bp3: pb::ActivityBattlePassInfoNotice = notices3
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert_eq!(bp3.info.len(), 1);
    assert_eq!(bp3.info[0].activity_id, 260_815_070);
    assert!(bp3.info[0].has_buy);
    assert_eq!(bp3.info[0].level, 2);
    assert_eq!(bp3.info[0].total_exp, 200);
    assert_eq!(bp3.info[0].daily_achieve_reward_lst, [9901]);
    assert_eq!(bp3.info[0].free_lv_reward_lst, [1, 2]);
    assert_eq!(bp3.info[0].payment_lv_reward_lst, [1, 2]);

    drop(client3);
    shutdown.cancel();
    task.await.unwrap();
    ctrl_task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w4_6_photowall_large_upload_and_reconnect_1003() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_6_bp_4season_catalog(dir.path(), "w4_6_photo");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let ctrl_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ctrl_addr = ctrl_listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            default_player: Some(PlayerId(42)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let ctrl_task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            crate::control::run(ctrl_listener, shutdown, store)
                .await
                .unwrap()
        }
    });

    let (mut client, _) = boot_with_notices(addr).await;

    // 1. Upload 64 KiB and 512 KiB WebP photos over raw TCP wire frames without socket drop
    // (simulating the Unity client socket while keeping `FrameCodec`'s server outbound cap at 49,152 B).
    for payload_size in [65_536_usize, 524_288_usize] {
        let mut webp = vec![0x55_u8; payload_size];
        webp[..12].copy_from_slice(b"RIFF\x00\x00\x00\x00WEBP");
        let (pkt, seq) = client.counters.next(cmd::UPLOAD_PHOTO_SHARE_REQ);
        let req_body = pb::UploadPhotoShareReq {
            file: webp.clone(),
            title: format!("Photo {payload_size}"),
            ..Default::default()
        }
        .encode_to_vec();
        let head = pb::PacketHead {
            msg_id: cmd::UPLOAD_PHOTO_SHARE_REQ.0,
            packet_id: pkt,
            seq_id: seq,
            body_len: req_body.len() as u32,
            ..Default::default()
        };
        let head_bytes = head.encode_to_vec();
        let mut wire = BytesMut::with_capacity(2 + head_bytes.len() + req_body.len());
        wire.put_u16(head_bytes.len() as u16);
        wire.extend_from_slice(&head_bytes);
        wire.extend_from_slice(&req_body);
        client.socket.get_mut().write_all(&wire).await.unwrap();
        client.socket.get_mut().flush().await.unwrap();
        let rsp_frame = client.next().await;
        assert_eq!(rsp_frame.msg_id(), cmd::UPLOAD_PHOTO_SHARE_RSP);
        let up: pb::UploadPhotoShareRsp = rsp_frame.decode_message().unwrap();
        assert_eq!(up.status, OK);
        let code = up.info.unwrap().code;
        let (hdr, body) = raw_http_call(
            ctrl_addr,
            &format!("GET /photos/{code} HTTP/1.1\r\nHost: {ctrl_addr}\r\n\r\n"),
        )
        .await;
        assert!(hdr.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(body, webp);
    }

    // Reject empty photo payload cleanly without closing TCP socket.
    let bad_img: pb::UploadPhotoShareRsp = client
        .rpc(
            cmd::UPLOAD_PHOTO_SHARE_REQ,
            cmd::UPLOAD_PHOTO_SHARE_RSP,
            pb::UploadPhotoShareReq {
                file: Vec::new(),
                title: "EmptyImage".into(),
                ..Default::default()
            },
        )
        .await;
    assert_ne!(bad_img.status, OK);

    // 2. Oversize non-2551 inbound frame (PLAYER_PING_REQ, 49_153 B) -> closes socket with NO reconnect ticket!
    let (next_pkt, next_seq) = client.counters.next(cmd::PLAYER_PING_REQ);
    let oversized_head = pb::PacketHead {
        msg_id: cmd::PLAYER_PING_REQ.0,
        packet_id: next_pkt,
        seq_id: next_seq,
        body_len: (lh_net::BODY_CAP + 1) as u32,
        ..Default::default()
    };
    let mut raw = BytesMut::new();
    raw.put_u16(oversized_head.encoded_len() as u16);
    oversized_head.encode(&mut raw).unwrap();
    raw.extend_from_slice(&vec![0xAA; lh_net::BODY_CAP + 1]);
    client.socket.get_mut().write_all(&raw).await.unwrap();
    client.socket.get_mut().flush().await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(2), client.socket.next())
            .await
            .unwrap()
            .is_none(),
        "oversize 1007 must close the session"
    );
    drop(client);
    tokio::time::sleep(Duration::from_millis(60)).await;

    // 3. Reconnect (1003 is_reconnect=true) after InvalidData MUST fail with status=2 (no bogus ticket),
    //    and early 1007 ping while Verified must NOT crash or grant session.
    let mut sock2 = framed(TcpStream::connect(addr).await.unwrap()).unwrap();
    sock2
        .send(Frame::message(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            0,
            0,
            &pb::VerifyLoginTokenReq {
                sdk_uid: "canonical-42".into(),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    let v2 = sock2.next().await.unwrap().unwrap();
    assert_eq!(
        v2.decode_message::<pb::VerifyLoginTokenRsp>()
            .unwrap()
            .status,
        OK
    );

    sock2
        .send(Frame::message(
            cmd::PLAYER_LOGIN_REQ,
            next_pkt + 1,
            0,
            &pb::PlayerLoginReq {
                is_reconnect: true,
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    let l2 = sock2
        .next()
        .await
        .unwrap()
        .unwrap()
        .decode_message::<pb::PlayerLoginRsp>()
        .unwrap();
    assert_eq!(l2.status, pb::StatusCode::Fail as i32);
    assert!(!l2.reconnect_success);

    // Early ping in Verified must close socket cleanly.
    let _ = sock2
        .send(Frame::message(
            cmd::PLAYER_PING_REQ,
            next_pkt + 2,
            0,
            &pb::PlayerPingReq::default(),
        ))
        .await;
    assert!(
        tokio::time::timeout(Duration::from_secs(2), sock2.next())
            .await
            .unwrap()
            .is_none()
    );
    drop(sock2);

    // 4. Clean fresh login recovers after InvalidData!
    let (mut clean, _) = boot_with_notices(addr).await;
    let search: pb::PhotoShareSearchRsp = clean
        .rpc(
            cmd::PHOTO_SHARE_SEARCH_REQ,
            cmd::PHOTO_SHARE_SEARCH_RSP,
            pb::PhotoShareSearchReq {
                search_type: 3,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(search.photos.len(), 2);

    drop(clean);
    shutdown.cancel();
    task.await.unwrap();
    ctrl_task.await.unwrap();
    store.close().await;
}

#[test]
#[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn w4_6_pinned_cn_catalog_abyss_and_20_bp_seasons() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    // 1. Scan all 49 Abyss seasons & 453 condition links.
    let abyss_seasons = catalog.rows("Abyss", "abyss_season");
    assert_eq!(abyss_seasons.len(), 49);
    let mut total_links = 0_usize;
    for row in abyss_seasons {
        let sid = row["i_d"].as_u64().unwrap() as u32;
        let stages = catalog.abyss_stage_dungeons(sid);
        assert!(!stages.is_empty(), "abyss season {sid} has no stages");
        for &did in &stages {
            assert!(
                catalog.dungeon_row(did).is_some(),
                "missing dungeon {did} in abyss season {sid}"
            );
        }
        for cid in catalog.abyss_season_conditions(sid) {
            total_links += 1;
            let cfg = catalog.achieve_row(cid).unwrap();
            let cond_type = cfg["new_achieve_condition"].as_u64().unwrap();
            assert!(
                matches!(cond_type, 6 | 58 | 59 | 60),
                "unexpected cond type {cond_type}"
            );
            let reward_id = catalog.abyss_season_achieve_reward(sid, cid).unwrap();
            assert!(
                catalog
                    .reward_specs(catalog.reward_reference(reward_id), 50)
                    .is_some(),
                "missing reward {reward_id}"
            );
        }
    }
    assert_eq!(total_links, 453);

    // 2. Scan all 20 BattlePass seasons (10000..=10190 step 10) & monthly modulo-20 wrap.
    let bp_seasons = catalog.battle_pass_seasons();
    assert_eq!(bp_seasons.len(), 20);
    for (idx, &(bp_id, act_id, shop_id, _, _)) in bp_seasons.iter().enumerate() {
        assert_eq!(bp_id, 10000 + (idx as u32) * 10);
        let offer = catalog.shop_offer(shop_id, 1, 50, 0, None).unwrap();
        assert_eq!(offer.item_id, 108);
        assert_eq!(offer.item_num, 680);
        let jan = parse_cn_datetime("2026-12-18 12:00:00").unwrap();
        let selected = catalog
            .resolve_battle_pass_selection(jan, Some(bp_id), "manual", 0)
            .unwrap();
        assert_eq!(
            (selected.0, selected.1, selected.2),
            (act_id, bp_id, shop_id)
        );
    }
    // Check 10090 -> 10100 transition (month offset 9 -> 10 from 202612 => 2027-09 -> 2027-10).
    let sep27 = parse_cn_datetime("2027-09-15 12:00:00").unwrap();
    let oct27 = parse_cn_datetime("2027-10-15 12:00:00").unwrap();
    assert_eq!(
        catalog
            .resolve_battle_pass_selection(sep27, None, "monthly", 202612)
            .unwrap()
            .1,
        10090
    );
    assert_eq!(
        catalog
            .resolve_battle_pass_selection(oct27, None, "monthly", 202612)
            .unwrap()
            .1,
        10100
    );
}
