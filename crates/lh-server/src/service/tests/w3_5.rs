use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5},
    *,
};
use lh_application::{
    handlers::{
        gacha::is_banner_visible,
        item_ops::{BatchInventoryRepository, grant_items, push_grant_notices},
        progression::{AchieveRow, ProgressionRepository},
    },
    layout::LayoutEdit,
    ports::{HandlerOutput, Repository, UnitOfWork},
};
use lh_domain::{
    Placement,
    gacha::{GachaDrawInput, GachaMechanism, draw_step_with_hard_up},
    progress_fact::ProgressEvent,
};
use lh_types::{FurnitureInstanceId, ItemTemplateId};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn drain_until_idle(client: &mut Client) -> Vec<Frame> {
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

async fn setup_with_player_id(player: PlayerId) -> (tempfile::TempDir, SqliteStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("w3_5.sqlite3"), 4)
        .await
        .unwrap();
    let save = crate::fixture::synthetic_canonical(1, 3, 2, 1, 1);
    let mut val: serde_json::Value = serde_json::from_slice(&save).unwrap();
    val["profile"]["player_id"] = json!({"redacted": false, "value": player.0});
    let from_json =
        lh_application::canonical::CanonicalImport::parse(&serde_json::to_vec(&val).unwrap())
            .unwrap();
    lh_application::canonical::import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-14T00:00:00Z",
    )
    .await
    .unwrap();
    (dir, store)
}

#[test]
fn w3_5_gacha_six_mechanisms_and_5050_up_unit() {
    assert_eq!(
        GachaMechanism::from_ui_type(1),
        GachaMechanism::NoviceDiscount
    );
    assert_eq!(
        GachaMechanism::from_ui_type(2),
        GachaMechanism::StandardCharacter
    );
    assert_eq!(
        GachaMechanism::from_ui_type(3),
        GachaMechanism::LimitedCharacter
    );
    assert_eq!(GachaMechanism::from_ui_type(4), GachaMechanism::PosterGacha);
    assert_eq!(GachaMechanism::from_ui_type(5), GachaMechanism::SpecialPool);
    assert_eq!(
        GachaMechanism::from_ui_type(6),
        GachaMechanism::NoviceSelector
    );

    // 50/50 lost on natural SSR sets big_guarantee_active; next SSR (or 70 hard pity) guarantees UP.
    let lost = draw_step_with_hard_up(
        GachaDrawInput {
            cur_ssr_pity: 10,
            cur_sr_pity: 0,
            big_guarantee_active: false,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 0,
            ssr_bps: 180,
            sr_bps: 600,
            featured_roll_bps: 9000,
        },
        true,
    );
    assert!(!lost.won_featured);
    assert!(lost.next_big_guarantee);

    let hard_up = draw_step_with_hard_up(
        GachaDrawInput {
            cur_ssr_pity: 69,
            cur_sr_pity: 0,
            big_guarantee_active: false,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9999,
            ssr_bps: 180,
            sr_bps: 600,
            featured_roll_bps: 9000,
        },
        true,
    );
    assert!(hard_up.won_featured);
    assert!(!hard_up.next_big_guarantee);

    let guaranteed = draw_step_with_hard_up(
        GachaDrawInput {
            cur_ssr_pity: 69,
            cur_sr_pity: 0,
            big_guarantee_active: true,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9999,
            ssr_bps: 180,
            sr_bps: 600,
            featured_roll_bps: 9000,
        },
        true,
    );
    assert!(guaranteed.won_featured);
    assert!(!guaranteed.next_big_guarantee);
}

#[tokio::test]
async fn w3_5_gacha_1444_filtering_and_unlimited_limited_draws() {
    let now_secs = lh_catalog::parse_cn_datetime("2026-12-14 10:00:00").unwrap();
    let clock = Arc::new(FixedClock(AtomicI64::new(now_secs * 1_000)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_5_gacha",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [{"key": "Init_Character_IDs", "values": ["101"]}]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 108, "new_bag_item_tag": 9},
                    {"i_d": 110, "new_bag_item_tag": 9},
                    {"i_d": 202002, "quality": 4, "new_bag_item_tag": 7},
                    {"i_d": 102001, "quality": 3, "new_bag_item_tag": 7},
                    {"i_d": 10030, "quality": 3, "new_bag_item_tag": 5},
                    {"i_d": 8001, "quality": 4, "new_bag_item_tag": 21, "relate_i_d": 8001},
                    {"i_d": 31000, "quality": 3, "new_bag_item_tag": 34}
                ]}}),
            ),
            (
                "data/Character.json",
                json!({"character": {"datas": [
                    {"i_d": 101, "star": 3, "max_level": 50},
                    {"i_d": 202002, "star": 4, "max_level": 50},
                    {"i_d": 102001, "star": 3, "max_level": 50}
                ]}}),
            ),
            (
                "data/Gacha.json",
                json!({
                    "info": {"datas": [
                        {"i_d": 1000, "new_u_i_gacha_type": 1, "max_times": 50, "method1_i_d": 1, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 110, "consume_item1_num": 1, "consume_item2_i_d": 110, "consume_item2_num": 8},
                        {"i_d": 2000, "new_u_i_gacha_type": 2, "max_times": 0, "method1_i_d": 1, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 110, "consume_item1_num": 1, "consume_item2_i_d": 110, "consume_item2_num": 10},
                        {"i_d": 203015, "new_u_i_gacha_type": 3, "max_times": 0, "opening_time": "2026-11-19 00:00:00", "closing_time": "2026-12-16 23:59:59", "method1_i_d": 1, "big_guarantee_pool_i_d": 900, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 110, "consume_item1_num": 1, "consume_item2_i_d": 110, "consume_item2_num": 10},
                        {"i_d": 3000, "new_u_i_gacha_type": 3, "max_times": 0, "opening_time": "2026-04-01 00:00:00", "closing_time": "2026-05-01 00:00:00", "method1_i_d": 1, "big_guarantee_pool_i_d": 900, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 110, "consume_item1_num": 1, "consume_item2_i_d": 110, "consume_item2_num": 10},
                        {"i_d": 5000, "new_u_i_gacha_type": 4, "max_times": 0, "method1_i_d": 1, "big_guarantee_pool_i_d": 901, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 110, "consume_item1_num": 1, "consume_item2_i_d": 110, "consume_item2_num": 10},
                        {"i_d": 4000, "new_u_i_gacha_type": 5, "max_times": 0, "method1_i_d": 1, "method1_count": 1, "method2_count": 10, "consume_item1_i_d": 108, "consume_item1_num": 1, "consume_item2_i_d": 108, "consume_item2_num": 10}
                    ]},
                    "pool": {"datas": [
                        {"i_d": 1, "items": [{"high_free_gacha_pool_i_d": 900, "mid_free_gacha_pool_i_d": 200, "low_free_gacha_pool_i_d": 100}]}
                    ]},
                    "reward_pool": {"datas": [
                        {"i_d": 100, "items": [{"item_i_d": 10030}]},
                        {"i_d": 200, "items": [{"item_i_d": 102001}]},
                        {"i_d": 300, "items": [{"item_i_d": 102001}]},
                        {"i_d": 900, "items": [{"item_i_d": 202002}]},
                        {"i_d": 901, "items": [{"item_i_d": 10030}]},
                        {"i_d": 40004, "items": [{"item_i_d": 8001}]}
                    ]}
                }),
            ),
        ],
    );
    assert!(is_banner_visible(&catalog.0, 203015, 0, now_secs));
    assert!(
        !is_banner_visible(&catalog.0, 3000, 0, now_secs),
        "expired limited banner 3000 must stay hidden"
    );
    assert!(
        !is_banner_visible(&catalog.0, 5000, 0, now_secs),
        "undated poster template 5000 must stay hidden"
    );
    assert!(
        !is_banner_visible(&catalog.0, 1000, 50, now_secs),
        "completed novice 1000 must hide at 50/50"
    );
    assert!(is_banner_visible(&catalog.0, 4000, 0, now_secs));

    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 110, 9, 200)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            host_clock: Some(clock),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let _ = drain_until_idle(&mut client).await;

    let list: pb::GachaListRsp = client
        .rpc(
            cmd::GACHA_LIST_REQ,
            cmd::GACHA_LIST_RSP,
            pb::GachaListReq {},
        )
        .await;
    assert!(list.gachas.iter().any(|g| g.gacha_id == 203015));
    assert!(
        !list
            .gachas
            .iter()
            .any(|g| g.gacha_id == 3000 || g.gacha_id == 5000)
    );

    // Limited banner with max_times == 0 never returns GachaNumMax across 10-pulls.
    for _ in 0..8 {
        let draw: pb::GachaRsp = client
            .rpc(
                cmd::GACHA_REQ,
                cmd::GACHA_RSP,
                pb::GachaReq {
                    gacha_id: 203015,
                    is_single: false,
                },
            )
            .await;
        assert_eq!((draw.status, draw.items.len()), (OK, 10));
        let _ = drain_until_idle(&mut client).await;
    }

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_5_ferris_seat_dungeon_side_chest_and_seed_8150155_isolation() {
    let owner_id = PlayerId(8_150_155);
    let (dir, store) = setup_with_player_id(owner_id).await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_5_world",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_BattleBag_Max_Count", "values": ["20"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 11, "quality": 2, "new_bag_item_tag": 25},
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 5042601, "quality": 3, "new_bag_item_tag": 34},
                    {"i_d": 31000, "quality": 2, "new_bag_item_tag": 34}
                ]}}),
            ),
            (
                "data/HomeItem.json",
                json!({"home_item": {"datas": [
                    {"i_d": 5042601, "item_i_d": 5042601, "home_item_point_num": 5, "new_home_item_type": 1, "path": "Prefabs/WSJ_Pumpkin"},
                    {"i_d": 31000, "item_i_d": 31000, "home_item_point_num": 5, "new_home_item_type": 1, "path": "Prefabs/NormalChair"}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home"},
                    {"i_d": 110, "scene_name": "Windmill", "new_scene_type": 2}
                ]}}),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({
                    "Scenes": [{"ID": 9999}, {"ID": 110}],
                    "Dungeons": [{
                        "ID": 10,
                        "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}],
                        "CollectionTreasureInfos": [{"Index": 0, "ID": 11115}, {"Index": 1, "ID": 11116}]
                    }]
                }),
            ),
            (
                "data/Dungeon.json",
                json!({
                    "dungeon": {"datas": [
                        {"i_d": 10, "scene_i_d": 110, "treasure_box_id_list": [11115, 11116], "new_consumption_type": 2, "need_energy": 20, "specfied_treasure_box": 1}
                    ]}
                }),
            ),
            (
                "data/TreasureBox.json",
                json!({
                    "treasure_box": {"datas": [
                        {"i_d": 11115, "relate_i_d": 701, "new_treasure_box_reward_type": 1},
                        {"i_d": 11116, "relate_i_d": 701, "new_treasure_box_reward_type": 2}
                    ]}
                }),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": [{"i_d": 701, "reward_pool_group": [{"reward_pool_group_i_d": 701}]}]},
                    "reward_item_pool": {"datas": [{"i_d": 701, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 50}]}]}
                }),
            ),
        ],
    );
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, owner_id, &[(5042601, 1), (31000, 1)])
            .await
            .unwrap();
        tx.edit_layout(
            owner_id,
            "seed-pumpkin",
            LayoutEdit::Place(
                Placement::new(
                    FurnitureInstanceId(9501),
                    ItemTemplateId(5042601),
                    [1.0, 0.0, 1.0],
                    [0.0, 0.0, 0.0],
                    1,
                )
                .unwrap(),
            ),
            &catalog.0,
        )
        .await
        .unwrap();
        tx.edit_layout(
            owner_id,
            "seed-chair",
            LayoutEdit::Place(
                Placement::new(
                    FurnitureInstanceId(9502),
                    ItemTemplateId(31000),
                    [2.0, 0.0, 1.0],
                    [0.0, 0.0, 0.0],
                    1,
                )
                .unwrap(),
            ),
            &catalog.0,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(
                Credential::new(
                    0,
                    format!("canonical-{}", owner_id.0),
                    "synthetic-fixture-token",
                )
                .unwrap(),
            ),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let mut client = Client {
        socket: framed(TcpStream::connect(addr).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: format!("canonical-{}", owner_id.0),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verified.status, OK);
    let _: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    let _: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    let (_, boot_scene) = client.boot_notices().await;
    let garden = boot_scene
        .scene_garden_data
        .expect("Scene 9999 garden projected");
    // W4.2: No UID-based hardcode filtering; personal gardens preserve owner-placed furniture.
    assert!(
        garden
            .garden_furniture_info_map
            .values()
            .any(|f| f.furniture_item_id == 5042601),
        "Owner-placed furniture must remain in personal garden without UID hardcode filtering"
    );
    assert!(
        garden
            .garden_furniture_info_map
            .values()
            .any(|f| f.furniture_item_id == 31000),
        "Normal furniture must remain in personal garden 8150155"
    );
    let _ = drain_until_idle(&mut client).await;

    // Ferris wheel static seat 10137 seat 2 on Scene 9999 -> OK!
    let sit: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 10137,
                seat_id: 2,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(sit.status, OK);
    let _ = drain_until_idle(&mut client).await;

    // Enter dungeon 10 (un-cleared): non-boss side chest index 0 (11115) opens cleanly, while boss chest index 1 rejects!
    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 10,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let _ = drain_until_idle(&mut client).await;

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
    assert_eq!(
        side_open.status, OK,
        "non-boss dungeon side chest 11115 must open before clear"
    );
    let side_pick: pb::TreasureBoxPickupRsp = client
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
    assert_eq!(side_pick.status, OK);
    let _ = drain_until_idle(&mut client).await;

    let boss_open: pb::TreasureBoxOpenRsp = client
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
    assert_ne!(
        boss_open.status, OK,
        "boss chest 11116 still requires dungeon clear"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_5_battle_pass_batch_claim_create_pay_order_and_dessert_supply_notices() {
    let dec14 = lh_catalog::parse_cn_datetime("2026-12-14 08:00:00").unwrap() * 1_000;
    let clock = Arc::new(FixedClock(AtomicI64::new(dec14)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_5_bp",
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
                    {"i_d": 4008, "new_activity_type": 4, "activity_i_d": 4008},
                    {"i_d": 260815070, "new_activity_type": 3, "activity_i_d": 10190, "opening_time": "2026-11-01 00:00:00", "closing_time": "2026-11-30 23:59:59"}
                ]}}),
            ),
            (
                "data/ActivityRegular.json",
                json!({
                    "activity_regular": {"datas": [{"i_d": 4008, "daily_pool_i_d": 40081}]},
                    "activity_regular_pool": {"datas": [{"i_d": 40081, "activity_regular_pool_item": [{"achieve_i_d": 80400801, "activity_regular_pool_reward_item": [{"item_i_d": 102, "item_num": 10}]}]}]}
                }),
            ),
            (
                "data/BattlePass.json",
                json!({
                    "battle_pass": {"datas": [{
                        "i_d": 10190, "shop_i_d": 100190, "max_exp": 15000,
                        "day_quest_i_d": 10001, "week_quest_i_d": 10002, "season_quest_i_d": 10023,
                        "battle_pass_level_ups": [
                            {"level": 1, "battle_pass_reward": [{"item_i_d": 101, "item_num": 100}, {"item_i_d": 102, "item_num": 10}]},
                            {"level": 2, "battle_pass_reward": [{"item_i_d": 101, "item_num": 200}, {"item_i_d": 102, "item_num": 20}]},
                            {"level": 3, "battle_pass_reward": [{"item_i_d": 101, "item_num": 300}, {"item_i_d": 102, "item_num": 30}]}
                        ]
                    }]},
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
                    {"i_d": 80400801, "new_achieve_condition": 82, "count_param": 1},
                    {"i_d": 9901, "new_achieve_condition": 82, "new_function_of_achievement": 19, "count_param": 1}
                ]}}),
            ),
            (
                "data/Shop.json",
                json!({
                    "info": {"datas": [{"i_d": 100190, "grid_i_d": 100190, "new_shop_type": 5}]},
                    "grid": {"datas": [{"i_d": 100190, "items": [{"grid_i_d": 1, "index": 1, "shop_pool_i_d": 100190, "buy_max_count": 1, "goods_i_d": "com.Nekootan.kfkj.68.1"}]}]},
                    "pool": {"datas": [{"i_d": 100190, "items": [{"item_i_d": 108, "item_num": 680, "index": 1, "min_level": 1, "max_level": 100}]}]}
                }),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [{"i_d": 9999, "scene_name": "Home"}]}}),
            ),
        ],
    );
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
    let boot = drain_until_idle(&mut client).await;
    assert!(
        boot.iter().any(|f| {
            f.msg_id() == cmd::SHOP_INIT_NOTICE
                && f.decode_message::<pb::ShopInitNotice>()
                    .unwrap()
                    .player_shop
                    .iter()
                    .any(|s| s.shop_id == 100190)
        }),
        "SHOP_INIT_NOTICE must seed active BP shop 100190"
    );

    // 2101 shop_id == 0 -> Fail; 2101 shop_id == 100190 -> OK + unlocks paid + grants 108 x 680 + pushes 2130/2138/2103.
    let bad_pay: pb::CreatePayOrderRsp = client
        .rpc(
            cmd::CREATE_PAY_ORDER_REQ,
            cmd::CREATE_PAY_ORDER_RSP,
            pb::CreatePayOrderReq::default(),
        )
        .await;
    assert_eq!(bad_pay.status, pb::StatusCode::Fail as i32);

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
    let pay_notices = drain_until_idle(&mut client).await;
    assert!(
        pay_notices
            .iter()
            .any(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_BUY_NOTICE)
    );
    assert!(
        pay_notices
            .iter()
            .any(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
    );
    assert!(
        pay_notices
            .iter()
            .any(|f| f.msg_id() == cmd::PAY_SEND_GOODS_NOTICE)
    );

    // 2135 batch quest claim (achieve_id = 0) + 2133 batch level claim (level = 0).
    let q_batch: pb::GetActivityBattlePassQuestRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
            pb::GetActivityBattlePassQuestRewardReq {
                activity_battle_pass_id: 260815070,
                achieve_id: 0,
            },
        )
        .await;
    assert_eq!(
        (q_batch.status, q_batch.add_exp, q_batch.current_lv),
        (OK, 200, 3)
    );
    let _ = drain_until_idle(&mut client).await;

    let lv_batch: pb::GetActivityBattlePassLevelRewardRsp = client
        .rpc(
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
            pb::GetActivityBattlePassLevelRewardReq {
                activity_battle_pass_id: 260815070,
                level: 0,
                is_get_free_reward: true,
            },
        )
        .await;
    assert_eq!((lv_batch.status, lv_batch.rewards.len()), (OK, 6));
    let batch_notices = drain_until_idle(&mut client).await;
    assert!(
        batch_notices
            .iter()
            .any(|f| f.msg_id() == cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE)
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_5_dessert_4008_achieve_notice_anniversary_moonstone_emotes_life_and_photo() {
    let dec14 = lh_catalog::parse_cn_datetime("2026-12-14 08:00:00").unwrap() * 1_000;
    let clock = Arc::new(FixedClock(AtomicI64::new(dec14)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_5_group4",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "MoonStone_ChangeReward", "values": ["201"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 102, "quality": 3, "new_bag_item_tag": 9},
                    {"i_d": 611011, "quality": 1, "new_bag_item_tag": 40},
                    {"i_d": 713060, "quality": 1, "new_bag_item_tag": 12},
                    {"i_d": 713061, "quality": 1, "new_bag_item_tag": 12},
                    {"i_d": 611012, "quality": 1, "new_bag_item_tag": 40},
                    {"i_d": 5043114, "quality": 3, "new_bag_item_tag": 34}
                ]}}),
            ),
            (
                "data/Activity.json",
                json!({"activity": {"datas": [{"i_d": 4008, "new_activity_type": 4, "activity_i_d": 4008}]}}),
            ),
            (
                "data/ActivityRegular.json",
                json!({
                    "activity_regular": {"datas": [{"i_d": 4008, "daily_pool_i_d": 40081}]},
                    "activity_regular_pool": {"datas": [{"i_d": 40081, "activity_regular_pool_item": [{"achieve_i_d": 80400801, "activity_regular_pool_reward_item": [{"item_i_d": 102, "item_num": 10}]}]}]}
                }),
            ),
            (
                "data/Expression.json",
                json!({"expression": {"datas": [
                    {"i_d": 3060, "expression_group_info": [{"index": 1, "action_i_d": 3060, "achieve_condition_i_d": 9003060}]},
                    {"i_d": 3061, "expression_group_info": [{"index": 1, "action_i_d": 3061, "achieve_condition_i_d": 9003061}]}
                ]}}),
            ),
            (
                "data/Character.json",
                json!({
                    "character": {"datas": [{"i_d": 101, "character_achieve_i_d": 101}]},
                    "character_achieve": {"datas": [{"i_d": 101, "achieve_info": [{"achieve_i_d": 9101, "item_i_d": 102, "item_count": 5}]}]}
                }),
            ),
            (
                "data/MoonStone.json",
                json!({"stone_reward_quest_data": {"datas": [{"i_d": 1, "stone_reward_quest_data_group_info": [
                    {"achieve_condition_i_d": 9201}, {"achieve_condition_i_d": 9202}
                ]}]}}),
            ),
            (
                "data/Furniture.json",
                json!({"furniture": {"datas": [{"i_d": 1, "item_i_d": 5043114, "collection_i_d": 201}]}}),
            ),
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 80400801, "new_achieve_condition": 82, "count_param": 1},
                    {"i_d": 9003060, "new_achieve_condition": 2, "new_function_of_achievement": 22, "param": [713060], "count_param": 1},
                    {"i_d": 9003061, "new_achieve_condition": 2, "new_function_of_achievement": 22, "param": [713061], "count_param": 1},
                    {"i_d": 9101, "new_achieve_condition": 67, "new_function_of_achievement": 2, "count_param": 3},
                    {"i_d": 9201, "new_achieve_condition": 67, "new_function_of_achievement": 2, "count_param": 3},
                    {"i_d": 9202, "new_achieve_condition": 67, "new_function_of_achievement": 2, "count_param": 3}
                ]}}),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": [{"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]}]},
                    "reward_item_pool": {"datas": [{"i_d": 201, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 5}]}]}
                }),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [{"i_d": 9999, "scene_name": "Home"}]}}),
            ),
        ],
    );
    {
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 713060, 12, 1)
            .await
            .unwrap();
        tx.adjust_stackable(PlayerId(42), 611011, 40, 1)
            .await
            .unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 9101,
                count: 3,
                finished: true,
                finish_time: dec14 / 1_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 9201,
                count: 3,
                finished: false,
                finish_time: 0,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 9202,
                count: 3,
                finished: true,
                finish_time: dec14 / 1_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(5043114, 1)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    // Live grant emits 2010 + 1940 notices via push_grant_notices!
    {
        let mut tx = store.begin().await.unwrap();
        let grant = grant_items(
            &mut tx,
            &catalog.0,
            PlayerId(42),
            &[(713061, 1), (611012, 1)],
        )
        .await
        .unwrap();
        assert_eq!(grant.unlocked_actions, vec![3061]);
        assert_eq!(grant.unlocked_chat_emotions, vec![611012]);
        let mut out = HandlerOutput::reply(lh_application::ports::OutboundCommand {
            msg_id: cmd::PLAYER_PING_RSP,
            status: OK,
            payload: Vec::new(),
        });
        push_grant_notices(&mut out, &grant);
        assert!(
            out.notices
                .iter()
                .any(|n| n.msg_id == cmd::ACHIEVE_ACTION_UN_LOCK_NOTICE)
        );
        assert!(
            out.notices
                .iter()
                .any(|n| n.msg_id == cmd::CHAT_UN_LOCK_EXPRESSION_NOTICE)
        );
        tx.rollback().await.unwrap();
    }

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
    let boot = drain_until_idle(&mut client).await;

    // Boot emits 1720 for 80400801 + 2010 (3060) + 1940 (611011).
    assert!(
        boot.iter().any(|f| {
            f.msg_id() == cmd::ACHIEVE_NOTICE
                && f.decode_message::<pb::AchieveNotice>()
                    .unwrap()
                    .achieves
                    .iter()
                    .any(|a| a.achieve_id == 80400801 && a.count == 1)
        }),
        "Dessert Supply 4008 must emit 1720 at boot when unclaimed"
    );
    assert!(
        boot.iter().any(|f| {
            f.msg_id() == cmd::ACHIEVE_ACTION_UN_LOCK_NOTICE
                && f.decode_message::<pb::AchieveActionUnLockNotice>()
                    .unwrap()
                    .action_id_lst
                    .contains(&3060)
        }),
        "Boot must emit 2010 for owned emote item 713060"
    );
    assert!(
        boot.iter().any(|f| {
            f.msg_id() == cmd::CHAT_UN_LOCK_EXPRESSION_NOTICE
                && f.decode_message::<pb::ChatUnLockExpressionNotice>()
                    .unwrap()
                    .expression_id
                    .contains(&611011)
        }),
        "Boot must emit 1940 for owned chat emotion 611011"
    );

    // 1485 + 1480 + 1637 (mixed batch & count >= goal).
    let ann: pb::GetCharacterAchievementBadgeAwardRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_RSP,
            pb::GetCharacterAchievementBadgeAwardReq {
                character_id: 101,
                achievement_id: 9101,
            },
        )
        .await;
    assert_eq!(ann.status, OK);
    let _ = drain_until_idle(&mut client).await;
    let ann_list: pb::GetCharacterAchievementListRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_RSP,
            pb::GetCharacterAchievementListReq { character_id: 101 },
        )
        .await;
    assert!(ann_list.rewarded_id_lst.contains(&9101));

    let moon1: pb::AbilityBadgeAchieveRewardRsp = client
        .rpc(
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
            pb::AbilityBadgeAchieveRewardReq {
                achieve_ids: vec![9201],
            },
        )
        .await;
    assert_eq!(
        (moon1.status, moon1.achieve_ids.as_slice()),
        (OK, [9201].as_slice())
    );
    let _ = drain_until_idle(&mut client).await;

    let moon_mix: pb::AbilityBadgeAchieveRewardRsp = client
        .rpc(
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
            pb::AbilityBadgeAchieveRewardReq {
                achieve_ids: vec![9201, 9202],
            },
        )
        .await;
    assert_eq!(
        (moon_mix.status, moon_mix.achieve_ids.as_slice()),
        (OK, [9202].as_slice())
    );
    let _ = drain_until_idle(&mut client).await;

    // 4525 Furniture (archaeology_type = 3) -> OK; 1387 missing config -> framed CfgNotFound; 2555 Photo Plaza -> OK empty.
    let arch_furn: pb::TreasureIllustrationRewardRsp = client
        .rpc(
            cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
            cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
            pb::TreasureIllustrationRewardReq {
                archaeology_type: 3,
                id: 1,
            },
        )
        .await;
    assert_eq!(arch_furn.status, OK);
    let _ = drain_until_idle(&mut client).await;

    let life_miss: pb::GetLifeAchievementRewardRsp = client
        .rpc(
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
            pb::GetLifeAchievementRewardReq {
                achieve_id: 999_999,
                life_type: 4,
            },
        )
        .await;
    assert_eq!(life_miss.status, pb::StatusCode::CfgNotFound as i32);

    let photo: pb::PhotoShareSearchRsp = client
        .rpc(
            cmd::PHOTO_SHARE_SEARCH_REQ,
            cmd::PHOTO_SHARE_SEARCH_RSP,
            pb::PhotoShareSearchReq::default(),
        )
        .await;
    assert_eq!(
        (photo.status, photo.photos.len(), photo.total_num),
        (OK, 0, 0)
    );

    // Claim 4008 Dessert Supply -> advance across 05:00 UTC+8 rollover -> Ping emits new day's 1720 AchieveNotice!
    let claim4008: pb::ActivityRegularRewardRsp = client
        .rpc(
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            cmd::ACTIVITY_REGULAR_REWARD_RSP,
            pb::ActivityRegularRewardReq {
                activity_id: 4008,
                pool_type: 1,
                param: 80400801,
            },
        )
        .await;
    assert_eq!(claim4008.status, OK);
    let _ = drain_until_idle(&mut client).await;

    let next_day_ms = lh_catalog::parse_cn_datetime("2026-12-15 06:00:00").unwrap() * 1_000;
    clock.0.store(next_day_ms, Ordering::SeqCst);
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
    let mut saw_rollover_1720 = false;
    loop {
        let f = client.next().await;
        if f.msg_id() == cmd::PLAYER_PING_RSP {
            break;
        }
        if f.msg_id() == cmd::ACHIEVE_NOTICE
            && f.decode_message::<pb::AchieveNotice>()
                .unwrap()
                .achieves
                .iter()
                .any(|a| a.achieve_id == 80400801 && a.count == 1)
        {
            saw_rollover_1720 = true;
        }
    }
    assert!(
        saw_rollover_1720,
        "05:00 UTC+8 rollover must re-emit 1720 AchieveNotice for reset 80400801"
    );

    // Confirm progress_engine does NOT emit 1720 for claimed 9101/9201/9202.
    let pe_catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_5_pe_check",
        vec![(
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 9101, "new_achieve_condition": 1, "new_function_of_achievement": 2, "count_param": 3}
            ]}}),
        )],
    );
    let mut tx = store.begin().await.unwrap();
    let p_ctx = CommandContext {
        store: &store,
        catalog: &pe_catalog.0,
        clock: &FixedClock(AtomicI64::new(next_day_ms)),
        player: PlayerId(42),
        room: lh_domain::scene::SceneRoom {
            scene_id: lh_domain::GardenChannel::SCENE.0,
            channel_id: 42,
            channel_label: 0,
            garden_owner: Some(PlayerId(42)),
        },
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        dungeon_return: None,
        scene_entered_at: None,
        request_key: "w3_5_no_downgrade",
    };
    let delta = lh_application::progress_engine::consume(
        &mut tx,
        &p_ctx,
        "w3_5_no_downgrade",
        vec![ProgressEvent::GachaDrawn {
            banner_id: 1,
            quantity: 1,
        }],
    )
    .await
    .unwrap();
    assert!(delta.achieves.is_empty());
    assert!(
        tx.is_achieve_claimed_anywhere(PlayerId(42), 9101)
            .await
            .unwrap()
    );
    assert!(
        tx.is_achieve_claimed_anywhere(PlayerId(42), 9201)
            .await
            .unwrap()
    );
    tx.rollback().await.unwrap();

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn w3_5_pinned_cn_catalog_gacha_moonstone_and_expression() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let dec14 = lh_catalog::parse_cn_datetime("2026-12-14 12:00:00").unwrap();

    // Item #1: Gacha banner windows & types.
    assert!(is_banner_visible(&catalog, 203015, 0, dec14));
    assert!(is_banner_visible(&catalog, 203017, 0, dec14));
    assert!(is_banner_visible(&catalog, 903000, 0, dec14));
    assert!(!is_banner_visible(&catalog, 3000, 0, dec14));
    assert!(!is_banner_visible(&catalog, 5000, 0, dec14));

    // Item #4: Gift box monster encounters drop dramatically from 426/428 to ~13/428.
    let mut special_count = 0usize;
    for id in 1..=100_000_u32 {
        if catalog.encounter_has_gift_box(id).is_some() {
            special_count += 1;
        }
    }
    assert!(
        (10..=25).contains(&special_count),
        "expected ~13 special encounters, got {special_count}"
    );

    // Item #7: active rolling BP shop 100190 resolves cleanly.
    let bp_shop = catalog.active_battle_pass_shop(dec14).unwrap();
    assert_eq!(
        (bp_shop.0, bp_shop.1, bp_shop.2),
        (260815070, 10190, 100190)
    );

    // Item #11: 713060 (`送巧克力`) maps to action 3060.
    assert!(catalog.action_ids_for_item(713060).contains(&3060));

    // Item #12: Furniture archaeology collection resolves.
    assert_eq!(catalog.archaeology_collection_reward(3, 1), Some(7000140));
}
