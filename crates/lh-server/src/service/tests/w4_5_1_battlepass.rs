use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5},
    *,
};
use lh_application::handlers::events_and_activities::ActivitiesReader;
use lh_catalog::{parse_cn_datetime, rolling_cn_month_window};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
use tokio::time::Duration;

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn boot_bp(address: std::net::SocketAddr, uid: &str, token: &str) -> Client {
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
    let _ = drain_bp(&mut client).await;
    client
}

async fn drain_bp(client: &mut Client) -> Vec<Frame> {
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

fn build_bp_multi_season_catalog(dir: &std::path::Path, name: &str) -> VerifiedCatalog {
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
                "data/Activity.json",
                json!({"activity": {"datas": [
                    {
                        "i_d": 10180,
                        "new_activity_type": 3,
                        "activity_i_d": 10180,
                        "opening_time": "2026-10-01 00:00:00",
                        "closing_time": "2026-10-31 23:59:59"
                    },
                    {
                        "i_d": 260_815_070,
                        "new_activity_type": 3,
                        "activity_i_d": 10190,
                        "opening_time": "2026-11-01 00:00:00",
                        "closing_time": "2026-11-30 23:59:59"
                    }
                ]}}),
            ),
            (
                "data/BattlePass.json",
                json!({
                    "battle_pass": {"datas": [
                        {
                            "i_d": 10180,
                            "shop_i_d": 100180,
                            "max_exp": 15000,
                            "day_quest_i_d": 10001,
                            "week_quest_i_d": 10002,
                            "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 50}]}
                            ]
                        },
                        {
                            "i_d": 10190,
                            "shop_i_d": 100190,
                            "max_exp": 15000,
                            "day_quest_i_d": 10001,
                            "week_quest_i_d": 10002,
                            "season_quest_i_d": 10023,
                            "battle_pass_level_ups": [
                                {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 100}, {"item_i_d": 102, "item_num": 10}]},
                                {"level": 2, "battle_pass_reward": [{"item_i_d": 101, "item_num": 200}, {"item_i_d": 102, "item_num": 20}]},
                                {"level": 3, "battle_pass_reward": [{"item_i_d": 101, "item_num": 300}, {"item_i_d": 102, "item_num": 30}]}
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
                        {"i_d": 100180, "grid_i_d": 100180, "new_shop_type": 5},
                        {"i_d": 100190, "grid_i_d": 100190, "new_shop_type": 5}
                    ]},
                    "grid": {"datas": [
                        {"i_d": 400, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 400, "buy_max_count": 1}]},
                        {"i_d": 100180, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100180, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]},
                        {"i_d": 100190, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100190, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]}
                    ]},
                    "pool": {"datas": [
                        {"i_d": 400, "items": [{"item_i_d": 101, "item_num": 50, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100180, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]},
                        {"i_d": 100190, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]}
                    ]}
                }),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [{"i_d": 9999, "scene_name": "Home"}]}}),
            ),
        ],
    )
}

#[tokio::test]
async fn w4_5_1_battlepass_window_pay_order_isolation_idempotency_and_batch_claim() {
    // 1. Fixed CN calendar-month window helper checks (including leap Feb).
    let dec18 = parse_cn_datetime("2026-12-18 10:30:00").unwrap();
    assert_eq!(
        rolling_cn_month_window(dec18),
        (
            parse_cn_datetime("2026-12-01 00:00:00").unwrap(),
            parse_cn_datetime("2026-12-31 23:59:59").unwrap(),
        )
    );
    let feb28_leap = parse_cn_datetime("2028-02-15 12:00:00").unwrap();
    assert_eq!(
        rolling_cn_month_window(feb28_leap),
        (
            parse_cn_datetime("2028-02-01 00:00:00").unwrap(),
            parse_cn_datetime("2028-02-29 23:59:59").unwrap(),
        )
    );
    let feb27_common = parse_cn_datetime("2027-02-15 12:00:00").unwrap();
    assert_eq!(
        rolling_cn_month_window(feb27_common),
        (
            parse_cn_datetime("2027-02-01 00:00:00").unwrap(),
            parse_cn_datetime("2027-02-28 23:59:59").unwrap(),
        )
    );

    let (dir, store) = setup_batch4_5().await;
    let catalog = build_bp_multi_season_catalog(dir.path(), "w4_5_1_bp");

    // In-season date (2026-11-15) keeps shipped catalog window unchanged.
    let nov15 = parse_cn_datetime("2026-11-15 12:00:00").unwrap();
    assert_eq!(
        catalog.0.active_battle_pass_shop(nov15).unwrap(),
        (
            260_815_070,
            10190,
            100190,
            parse_cn_datetime("2026-11-01 00:00:00").unwrap(),
            parse_cn_datetime("2026-11-30 23:59:59").unwrap(),
        )
    );

    // Post-expiry date (2026-12-18) keeps ONLY latest season 10190 / shop 100190 with Dec CN window.
    let dec18_open = parse_cn_datetime("2026-12-01 00:00:00").unwrap();
    let dec18_close = parse_cn_datetime("2026-12-31 23:59:59").unwrap();
    assert_eq!(
        catalog.0.active_battle_pass_shop(dec18).unwrap(),
        (260_815_070, 10190, 100190, dec18_open, dec18_close)
    );

    let clock = Arc::new(FixedClock(AtomicI64::new(dec18 * 1_000)));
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

    let (mut client, _, _, _, _) = boot_client(addr).await;
    let boot = drain_bp(&mut client).await;

    // 2. Boot 1706 SHOP_INIT_NOTICE & 2138 ACTIVITY_BATTLE_PASS_INFO_NOTICE reflect active Dec season cleanly.
    let shop_init = boot
        .iter()
        .find(|f| f.msg_id() == cmd::SHOP_INIT_NOTICE)
        .unwrap()
        .decode_message::<pb::ShopInitNotice>()
        .unwrap();
    assert!(
        shop_init
            .player_shop
            .iter()
            .any(|s| s.shop_id == 100190 && s.grids.len() == 1 && s.grids[0].buy_times == 0),
        "boot 1706 must seed active BP shop 100190 grid 1 with buy_times=0: {shop_init:?}"
    );
    let bp_init = boot
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
        .unwrap()
        .decode_message::<pb::ActivityBattlePassInfoNotice>()
        .unwrap();
    assert_eq!(bp_init.info.len(), 1);
    assert_eq!(bp_init.info[0].activity_id, 260_815_070);
    assert_eq!(bp_init.info[0].open_time, dec18_open * 1_000);
    assert_eq!(bp_init.info[0].close_time, dec18_close * 1_000);
    assert!(!bp_init.info[0].has_buy);

    // 1675 SHOP_INFO_REQ for 100190 works directly.
    let shop_info_before: pb::ShopInfoRsp = client
        .rpc(
            cmd::SHOP_INFO_REQ,
            cmd::SHOP_INFO_RSP,
            pb::ShopInfoReq { shop_id: 100190 },
        )
        .await;
    assert_eq!(shop_info_before.status, OK);
    assert_eq!(shop_info_before.grids.len(), 1);
    assert_eq!(
        (
            shop_info_before.grids[0].grid_id,
            shop_info_before.grids[0].buy_times
        ),
        (1, 0)
    );

    // Claiming paid reward before purchase must fail.
    let paid_before: pb::GetActivityBattlePassLevelRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
            pb::GetActivityBattlePassLevelRewardReq {
                activity_battle_pass_id: 260_815_070,
                level: 1,
                is_get_free_reward: false,
            },
        )
        .await;
    assert_ne!(paid_before.status, OK);

    // 3. Negative controls for 2101 CREATE_PAY_ORDER_REQ.
    for (shop_id, grid_id, label) in [
        (0_u32, 1_u32, "shop_id=0"),
        (100180, 1, "expired BP shop 100180"),
        (400, 1, "non-BP shop 400"),
        (100190, 0, "grid_id=0"),
        (100190, 99, "missing grid_id=99"),
    ] {
        let neg: pb::CreatePayOrderRsp = client
            .rpc(
                cmd::CREATE_PAY_ORDER_REQ,
                cmd::CREATE_PAY_ORDER_RSP,
                pb::CreatePayOrderReq {
                    shop_id,
                    grid_id,
                    ..Default::default()
                },
            )
            .await;
        assert_ne!(neg.status, OK, "2101 must reject {label}");
        assert!(
            neg.order_id.is_empty(),
            "rejected {label} must not issue order_id"
        );
    }
    assert!(
        store
            .list_battle_pass_rows(PlayerId(42))
            .await
            .unwrap()
            .into_iter()
            .all(|r| r.bp_id != 10180 || !r.is_paid),
        "expired BP 10180 must never become paid"
    );

    // 4. Positive purchase of 100190 grid 1 + exact-packet retry idempotency + duplicate new-packet rejection.
    let (pay_pkt, pay_seq) = client.counters.next(cmd::CREATE_PAY_ORDER_REQ);
    let pay_req = pb::CreatePayOrderReq {
        shop_id: 100190,
        grid_id: 1,
        ..Default::default()
    };
    client
        .socket
        .send(Frame::message(
            cmd::CREATE_PAY_ORDER_REQ,
            pay_pkt,
            pay_seq,
            &pay_req,
        ))
        .await
        .unwrap();
    let pay_rsp_frame = client.next().await;
    assert_eq!(pay_rsp_frame.msg_id(), cmd::CREATE_PAY_ORDER_RSP);
    let pay_rsp: pb::CreatePayOrderRsp = pay_rsp_frame.decode_message().unwrap();
    assert_eq!(pay_rsp.status, OK);
    assert!(!pay_rsp.order_id.is_empty());
    let notices = drain_bp(&mut client).await;
    assert!(notices.iter().any(|f| f.msg_id() == cmd::PACK_NOTICE));
    assert!(
        notices
            .iter()
            .any(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_BUY_NOTICE)
    );
    assert!(notices.iter().any(|f| {
        f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
            && f.decode_message::<pb::ActivityBattlePassInfoNotice>()
                .unwrap()
                .info
                .iter()
                .any(|i| {
                    i.activity_id == 260_815_070 && i.has_buy && i.close_time == dec18_close * 1_000
                })
    }));
    assert!(notices.iter().any(|f| {
        f.msg_id() == cmd::PAY_SEND_GOODS_NOTICE
            && f.decode_message::<pb::PaySendGoodsNotice>()
                .unwrap()
                .shop_id
                == 100190
    }));

    let inv_after_pay = store.inventory(PlayerId(42)).await.unwrap();
    let diamond_after_pay = inv_after_pay
        .stackables
        .iter()
        .find(|s| s.item_id == 108)
        .map_or(0, |s| s.count);
    assert_eq!(diamond_after_pay, 680);

    // Retry exact same packet -> identical order_id, zero extra notices, no second grant.
    client
        .socket
        .send(Frame::message(
            cmd::CREATE_PAY_ORDER_REQ,
            pay_pkt,
            pay_seq,
            &pay_req,
        ))
        .await
        .unwrap();
    let replay_rsp: pb::CreatePayOrderRsp = client.next().await.decode_message().unwrap();
    assert_eq!(replay_rsp.status, OK);
    assert_eq!(replay_rsp.order_id, pay_rsp.order_id);
    assert!(
        drain_bp(&mut client).await.is_empty(),
        "replayed 2101 must emit zero duplicate notices"
    );

    // Distinct second 2101 request -> AlreadyGotReward, no second grant.
    let second_buy: pb::CreatePayOrderRsp = client
        .rpc(
            cmd::CREATE_PAY_ORDER_REQ,
            cmd::CREATE_PAY_ORDER_RSP,
            pay_req,
        )
        .await;
    assert_eq!(second_buy.status, pb::StatusCode::AlreadyGotReward as i32);

    // 1675 SHOP_INFO_REQ reflects buy_times == 1.
    let shop_info_after: pb::ShopInfoRsp = client
        .rpc(
            cmd::SHOP_INFO_REQ,
            cmd::SHOP_INFO_RSP,
            pb::ShopInfoReq { shop_id: 100190 },
        )
        .await;
    assert_eq!(shop_info_after.grids[0].buy_times, 1);

    // 5. Complete BP quest + 一键领取 (`level = 0`) claims both free & paid tiers cleanly and replays safely.
    let q_claim: pb::GetActivityBattlePassQuestRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
            pb::GetActivityBattlePassQuestRewardReq {
                activity_battle_pass_id: 260_815_070,
                achieve_id: 0,
            },
        )
        .await;
    assert_eq!(
        (q_claim.status, q_claim.add_exp, q_claim.current_lv),
        (OK, 200, 3)
    );
    let _ = drain_bp(&mut client).await;

    let (lv_pkt, lv_seq) = client
        .counters
        .next(cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ);
    let lv_req = pb::GetActivityBattlePassLevelRewardReq {
        activity_battle_pass_id: 260_815_070,
        level: 0,
        is_get_free_reward: true,
    };
    client
        .socket
        .send(Frame::message(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            lv_pkt,
            lv_seq,
            &lv_req,
        ))
        .await
        .unwrap();
    let lv_rsp: pb::GetActivityBattlePassLevelRewardRsp =
        client.next().await.decode_message().unwrap();
    assert_eq!((lv_rsp.status, lv_rsp.rewards.len()), (OK, 6));
    let lv_notices = drain_bp(&mut client).await;
    assert!(lv_notices.iter().any(|f| {
        f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
            && f.decode_message::<pb::ActivityBattlePassInfoNotice>()
                .unwrap()
                .info
                .iter()
                .any(|i| {
                    i.has_buy
                        && i.free_lv_reward_lst == [1, 2, 3]
                        && i.payment_lv_reward_lst == [1, 2, 3]
                })
    }));

    // Retry 一键领取 -> replays identical OK without re-granting or notices.
    client
        .socket
        .send(Frame::message(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            lv_pkt,
            lv_seq,
            &lv_req,
        ))
        .await
        .unwrap();
    let lv_replay: pb::GetActivityBattlePassLevelRewardRsp =
        client.next().await.decode_message().unwrap();
    assert_eq!((lv_replay.status, lv_replay.rewards.len()), (OK, 6));
    assert!(drain_bp(&mut client).await.is_empty());

    // Reconnect preserves paid unlock, rewards, and 680 x 108 balance.
    drop(client);
    let (mut relog_client, _, _, _, _) = boot_client(addr).await;
    let relog_boot = drain_bp(&mut relog_client).await;
    let relog_bp = relog_boot
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
        .unwrap()
        .decode_message::<pb::ActivityBattlePassInfoNotice>()
        .unwrap();
    assert!(relog_bp.info[0].has_buy);
    assert_eq!(relog_bp.info[0].payment_lv_reward_lst, [1, 2, 3]);
    assert_eq!(
        store
            .inventory(PlayerId(42))
            .await
            .unwrap()
            .stackables
            .iter()
            .find(|s| s.item_id == 108)
            .map_or(0, |s| s.count),
        680
    );

    drop(relog_client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn w4_5_1_pinned_cn_catalog_20_bp_seasons_active_10190_and_out_of_season_rejection() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let raw_catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    let bp_rows = raw_catalog.rows("BattlePass", "battle_pass");
    assert_eq!(bp_rows.len(), 20, "expected 20 shipped BattlePass seasons");
    let mut bp_shops = Vec::with_capacity(bp_rows.len());
    for bp in bp_rows {
        let bp_id = bp["i_d"].as_u64().unwrap() as u32;
        let shop_id = bp["shop_i_d"].as_u64().unwrap() as u32;
        assert!(
            raw_catalog.shop_info(shop_id).is_some(),
            "missing shop {shop_id}"
        );
        assert!(
            raw_catalog
                .shop_grid_rows(shop_id)
                .is_some_and(|g| !g.is_empty()),
            "missing shop grid {shop_id}"
        );
        bp_shops.push((bp_id, shop_id));
    }

    let dec18 = parse_cn_datetime("2026-12-18 10:30:00").unwrap();
    let dec18_open = parse_cn_datetime("2026-12-01 00:00:00").unwrap();
    let dec18_close = parse_cn_datetime("2026-12-31 23:59:59").unwrap();
    assert_eq!(
        raw_catalog.active_battle_pass_shop(dec18).unwrap(),
        (260_815_070, 10190, 100190, dec18_open, dec18_close)
    );

    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("cn_bp.sqlite3"), 4)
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
            name: "PinnedBP".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let clock = Arc::new(FixedClock(AtomicI64::new(dec18 * 1_000)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(VerifiedCatalog(raw_catalog)),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    let mut client = boot_bp(addr, "canonical-42", "synthetic-fixture-token").await;

    // All 19 older BP shops (100000..=100180) MUST be rejected by 2101.
    for (bp_id, shop_id) in bp_shops {
        if shop_id == 100190 {
            continue;
        }
        let neg: pb::CreatePayOrderRsp = client
            .rpc(
                cmd::CREATE_PAY_ORDER_REQ,
                cmd::CREATE_PAY_ORDER_RSP,
                pb::CreatePayOrderReq {
                    shop_id,
                    grid_id: 1,
                    ..Default::default()
                },
            )
            .await;
        assert_ne!(
            neg.status, OK,
            "expired season bp={bp_id} shop={shop_id} must be rejected"
        );
    }

    // Active BP shop 100190 grid 1 MUST succeed atomically and persist to SQLite.
    let ok_pay: pb::CreatePayOrderRsp = client
        .rpc(
            cmd::CREATE_PAY_ORDER_REQ,
            cmd::CREATE_PAY_ORDER_RSP,
            pb::CreatePayOrderReq {
                shop_id: 100190,
                grid_id: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(ok_pay.status, OK);
    assert!(!ok_pay.order_id.is_empty());
    let _ = drain_bp(&mut client).await;

    let saved = store.list_battle_pass_rows(PlayerId(42)).await.unwrap();
    assert!(saved.iter().any(|r| r.bp_id == 10190 && r.is_paid));
    assert!(saved.iter().all(|r| r.bp_id == 10190 || !r.is_paid));

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}
