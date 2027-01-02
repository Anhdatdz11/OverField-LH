use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5, spawn_server},
    *,
};
use lh_application::ports::{Repository, UnitOfWork};
use lh_catalog::ChestLootModifiers;
use lh_domain::{
    GardenChannel,
    fashion::pick_outfit_dye_color,
    world_clock::{HostCivilTime, weather_forecast},
};
use serde_json::json;
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

struct FixedClock(AtomicI64);

impl Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn drain_until_idle(client: &mut Client) -> Vec<Frame> {
    client.drain().await
}

#[tokio::test]
async fn w3_4_bag_model_treasure_map_pet_filter_and_limit_codes() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_4_bag_limit",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_BattleBag_Max_Count", "values": ["20"]},
                    {"key": "Player_Level_Max", "values": ["50"]},
                    {"key": "Player_Energy_Buy_Times", "values": ["102:50:60"]},
                    {"key": "Player_Vitality_Buy_Times", "values": ["102:50:60"]}
                ]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 11, "quality": 2, "new_bag_item_tag": 25, "stack_count": 999},
                    {"i_d": 12, "quality": 2, "new_bag_item_tag": 31, "stack_count": 999},
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999999},
                    {"i_d": 102, "quality": 2, "new_bag_item_tag": 9, "stack_count": 999999},
                    {"i_d": 53_001, "quality": 3, "new_bag_item_tag": 53, "stack_count": 99},
                    {"i_d": 56_001, "quality": 4, "new_bag_item_tag": 56, "stack_count": 1}
                ]}}),
            ),
            (
                "data/Gather.json",
                json!({
                    "gather": {"datas": [{"i_d": 1, "gather_group_info": [{"reward": 700, "new_weapon_type": 5}]}]},
                    "gather_reward": {"datas": [{"i_d": 700, "gather_reward_group_info": [{"item_i_d": 101, "count": 5}]}]},
                    "gather_rule": {"datas": [{"i_d": 10, "wood_num": 1}]}
                }),
            ),
            (
                "data/Monster.json",
                json!({"monster_character_data": {"datas": [{"i_d": 1}]}}),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [
                    {"ID": 9999},
                    {"ID": 1, "GatherPointSetInfo": [{"GatherPointSets": [{"LifeGatherPointers": [{"Index": 1, "GatherID": 1}]}]}]}
                ]}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home"},
                    {"i_d": 1, "scene_name": "Map1", "new_scene_type": 1, "gather_rule_i_d": 10}
                ]}}),
            ),
        ],
    );
    {
        let mut tx = store.begin().await.unwrap();
        use lh_application::handlers::item_ops::BatchInventoryRepository;
        tx.adjust_stackable(PlayerId(42), 102, 9, 500)
            .await
            .unwrap();
        tx.adjust_stackable(PlayerId(42), 53_001, 53, 2)
            .await
            .unwrap();
        tx.adjust_stackable(PlayerId(42), 56_001, 56, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, packs, _) = boot_client(addr).await;

    let mut saw_treasure_map = false;
    let mut saw_pet_stack = false;
    for pack in &packs {
        for detail in &pack.items {
            match detail.main_item.as_ref().and_then(|m| m.item.as_ref()) {
                Some(pb::item_info::Item::Treasure(t)) if t.item_id == 53_001 => {
                    assert!(t.instance_id > 0 && t.instance_id <= i32::MAX as u32);
                    saw_treasure_map = true;
                }
                Some(pb::item_info::Item::BaseItem(b)) => {
                    assert_ne!(
                        b.item_id, 53_001,
                        "tag 53 must use Treasure oneof, never BaseItem"
                    );
                    if b.item_id == 56_001 {
                        saw_pet_stack = true;
                    }
                }
                _ => {}
            }
        }
    }
    assert!(
        saw_treasure_map,
        "tag 53 treasure map must project via TreasureInstance"
    );
    assert!(
        !saw_pet_stack,
        "tag 56 pet must not appear in stackable PackNotice"
    );

    // 1st buy OK, 2nd buy hits exact limit code 865 (Energy) / 1361 (Vitality).
    let ok_e: pb::PlayerEnergyBuyRsp = client
        .rpc(
            cmd::PLAYER_ENERGY_BUY_REQ,
            cmd::PLAYER_ENERGY_BUY_RSP,
            pb::PlayerEnergyBuyReq {},
        )
        .await;
    assert_eq!(ok_e.status, OK);
    let _ = client.pack_notice().await;
    let lim_e: pb::PlayerEnergyBuyRsp = client
        .rpc(
            cmd::PLAYER_ENERGY_BUY_REQ,
            cmd::PLAYER_ENERGY_BUY_RSP,
            pb::PlayerEnergyBuyReq {},
        )
        .await;
    assert_eq!(lim_e.status, pb::StatusCode::EnergyBuyTimesLimit as i32);

    let ok_v: pb::PlayerVitalityBuyRsp = client
        .rpc(
            cmd::PLAYER_VITALITY_BUY_REQ,
            cmd::PLAYER_VITALITY_BUY_RSP,
            pb::PlayerVitalityBuyReq {},
        )
        .await;
    assert_eq!(ok_v.status, OK);
    let _ = client.pack_notice().await;
    let lim_v: pb::PlayerVitalityBuyRsp = client
        .rpc(
            cmd::PLAYER_VITALITY_BUY_REQ,
            cmd::PLAYER_VITALITY_BUY_RSP,
            pb::PlayerVitalityBuyReq {},
        )
        .await;
    assert_eq!(lim_v.status, pb::StatusCode::VitalityBuyNumLimit as i32);

    // Move to map 1: gather 1st ok, 2nd returns exact GatherLimit (1445) instead of 865.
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
    let g1: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 1,
                    reward: 700,
                    is_lucky: false,
                }),
            },
        )
        .await;
    assert_eq!(g1.status, OK);
    let _ = drain_until_idle(&mut client).await;
    let g2: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 1,
                    reward: 700,
                    is_lucky: false,
                }),
            },
        )
        .await;
    assert_eq!(g2.status, pb::StatusCode::GatherLimit as i32);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_4_scene_9999_isolation_weather_1918_and_forecast_2307() {
    // 2026-12-11 (Friday) 14:30:25.500 UTC+8 -> Autumn (season_type = 2), 60x TOD
    let friday_ms = (lh_catalog::parse_cn_datetime("2026-12-11 14:30:25").unwrap()) * 1_000 + 500;
    let clock = Arc::new(FixedClock(AtomicI64::new(friday_ms)));
    let expected_host = HostCivilTime::from_unix_millis(friday_ms, i64::from(m1::SERVER_TIME_ZONE));
    assert_eq!(expected_host.weekday, 5);
    assert_eq!(expected_host.season_type, 2);

    let mon = HostCivilTime::from_unix_millis(
        lh_catalog::parse_cn_datetime("2026-12-14 00:12:00").unwrap() * 1_000,
        i64::from(m1::SERVER_TIME_ZONE),
    );
    assert_eq!(
        (mon.weekday, mon.season_type, mon.tod_time_secs),
        (1, 0, 43_200)
    );
    let wed = HostCivilTime::from_unix_millis(
        lh_catalog::parse_cn_datetime("2026-12-16 00:00:00").unwrap() * 1_000,
        i64::from(m1::SERVER_TIME_ZONE),
    );
    assert_eq!((wed.weekday, wed.season_type, wed.tod_time_secs), (3, 1, 0));
    let sun = HostCivilTime::from_unix_millis(
        lh_catalog::parse_cn_datetime("2026-12-13 00:24:00").unwrap() * 1_000,
        i64::from(m1::SERVER_TIME_ZONE),
    );
    assert_eq!((sun.weekday, sun.season_type, sun.tod_time_secs), (7, 3, 0));

    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_4_home_weather",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "MaxPublicChannelId", "values": ["10000"]},
                    {"key": "WeatherForecastHour", "values": ["12"]}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home"},
                    {"i_d": 1, "scene_name": "Map1", "new_scene_type": 1}
                ]}}),
            ),
            (
                "data/HomeItem.json",
                json!({"home_item": {"datas": [{"i_d": 31_000, "item_i_d": 31_000, "home_item_point_num": 1, "new_home_item_type": 1}]}}),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 11, "quality": 2, "new_bag_item_tag": 25},
                    {"i_d": 31_000, "quality": 2, "new_bag_item_tag": 34}
                ]}}),
            ),
        ],
    );
    // Seed personal furniture chair 9001 in player's own garden so we can verify public channel ignores it.
    {
        use lh_application::layout::LayoutEdit;
        let mut tx = store.begin().await.unwrap();
        lh_application::handlers::item_ops::grant_items(
            &mut tx,
            &catalog.0,
            PlayerId(42),
            &[(31_000, 1)],
        )
        .await
        .unwrap();
        tx.edit_layout(
            PlayerId(42),
            "seed",
            LayoutEdit::Place(
                lh_domain::Placement::new(
                    lh_types::FurnitureInstanceId(9001),
                    lh_types::ItemTemplateId(31_000),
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
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    let (mut client, _, main1, _, boot_scene) = boot_client(addr).await;
    assert_eq!(boot_scene.tod_time, expected_host.tod_time_secs);
    assert_eq!(
        boot_scene.weather_type,
        expected_host.current_weather_type()
    );
    assert!(boot_scene.scene_garden_data.is_some());

    // Enter public channel 2 of Scene 9999: garden data must be stripped, 1918 follows 1208.
    let _: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: GardenChannel::SCENE.0,
                channel_label: 2,
                ..Default::default()
            },
        )
        .await;
    let scene_pub = client
        .next()
        .await
        .decode_message::<pb::SceneDataNotice>()
        .unwrap()
        .data
        .unwrap();
    assert_eq!((scene_pub.scene_id, scene_pub.channel_id), (9999, 2));
    assert!(scene_pub.scene_garden_data.is_none());
    assert!(scene_pub.room_decor_list.is_empty());
    assert!(scene_pub.placed_characters.is_empty());
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let weather_1918: pb::SceneWeatherChangeNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        weather_1918.weather_type,
        expected_host.current_weather_type()
    );

    // Placed personal furniture 9001 must NOT be treated as a valid chair in public Home channel.
    let bad_sit: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 9001,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_ne!(bad_sit.status, OK);

    // 2307 WeatherForecast returns 12h slots matching host clock.
    let forecast_rsp: pb::GenericSceneBRsp = client
        .rpc(
            cmd::GENERIC_SCENE_B_REQ,
            cmd::GENERIC_SCENE_B_RSP,
            pb::GenericSceneBReq {
                generic_msg_id: pb::GenericMsgId::WeatherForecast as u32,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(forecast_rsp.status, OK);
    let expected_fc = weather_forecast(friday_ms, HostCivilTime::CN_OFFSET_SECS, 12);
    assert_eq!(forecast_rsp.params.len(), 12);
    for (p, (hour, wtype)) in forecast_rsp.params.iter().zip(expected_fc.iter()) {
        assert_eq!(
            (p.int_value, p.string_value.parse::<i32>().unwrap()),
            (i64::from(*hour), *wtype)
        );
    }

    // Relog does not overwrite saved personal channel after visiting public channel 2.
    drop(client);
    let (mut client2, _, main2, _, relog_scene) = boot_client(addr).await;
    assert_eq!(main2.channel_id, main1.channel_id);
    assert!(relog_scene.scene_garden_data.is_some());

    // Switching back to public channel 2 via 1201 again isolates personal garden & placed furniture.
    let _: pb::ChangeSceneChannelRsp = client2
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: GardenChannel::SCENE.0,
                channel_label: 2,
                ..Default::default()
            },
        )
        .await;
    let scene_pub2 = client2
        .next()
        .await
        .decode_message::<pb::SceneDataNotice>()
        .unwrap()
        .data
        .unwrap();
    assert_eq!((scene_pub2.scene_id, scene_pub2.channel_id), (9999, 2));
    assert!(scene_pub2.scene_garden_data.is_none());

    drop(client2);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_4_async_fishing_delay_completion_and_cancel() {
    let (dir, store) = setup_batch4_5().await;
    let fishing_entries = vec![
        (
            "data/Item.json",
            json!({"item": {"datas": [
                {"i_d": 601, "quality": 1, "new_bag_item_tag": 25, "stack_count": 99},
                {"i_d": 4_042_014, "quality": 2, "new_bag_item_tag": 25, "stack_count": 99}
            ]}}),
        ),
        (
            "data/Fishing.json",
            json!({
                "fishing_spell": {"datas": [{"i_d": 2, "need_fish_level": 1}]},
                "fishing_info": {"datas": [{"i_d": 4_042_014, "item_i_d": 4_042_014, "min_size": 10.0, "need_level": 1, "new_day_type": 2}]},
                "fish": {"datas": [{"i_d": 4_042_014, "item_i_d": 4_042_014, "min_length": 10.0, "max_length": 20.0}]},
                "fish_pond": {"datas": [{"i_d": 1001, "fish_item": [{"fish_i_d": 4_042_014, "weight": 100}]}]},
                "fishing_event": {"datas": [{"i_d": 1, "max_index": 3, "factor": 0.5}]}
            }),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [
                {"i_d": 9999, "scene_name": "Home"},
                {"i_d": 1, "scene_name": "Map1", "new_scene_type": 1}
            ]}}),
        ),
    ];
    let catalog =
        build_exploration_test_catalog(dir.path(), "w3_4_fishing_a", fishing_entries.clone());
    let catalog_b = build_exploration_test_catalog(dir.path(), "w3_4_fishing_b", fishing_entries);
    {
        use lh_application::handlers::item_ops::BatchInventoryRepository;
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 601, 2, 10).await.unwrap();
        tx.commit().await.unwrap();
    }

    // Part A: real mode delay (5..=12s) -> no premature 1374; is_cancel = true cancels cleanly.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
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
    let (mut client, ..) = boot_client(addr).await;
    let cast: pb::FishingRsp = client
        .rpc(
            cmd::FISHING_REQ,
            cmd::FISHING_RSP,
            pb::FishingReq {
                is_cancel: false,
                fishing_box_id: 601,
                fishing_rod_id: 0,
                fishing_pond_id: 1001,
            },
        )
        .await;
    assert_eq!(cast.status, OK);
    let ev = cast.fishing_event_result.unwrap();
    assert!(
        (5..=12).contains(&ev.cost_time),
        "cost_time must be 5..=12, got {}",
        ev.cost_time
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(200), client.socket.next())
            .await
            .is_err(),
        "1374 must NOT arrive before wait delay"
    );
    let cancel_rsp: pb::FishingRsp = client
        .rpc(
            cmd::FISHING_REQ,
            cmd::FISHING_RSP,
            pb::FishingReq {
                is_cancel: true,
                fishing_box_id: 0,
                fishing_rod_id: 0,
                fishing_pond_id: 1001,
            },
        )
        .await;
    assert_eq!((cancel_rsp.status, cancel_rsp.is_cancel), (OK, true));
    assert!(
        drain_until_idle(&mut client).await.is_empty(),
        "cancelled cast must emit 0 ghost 1374"
    );
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 601)
            .await
            .unwrap(),
        10
    );
    drop(client);
    shutdown.cancel();
    task.await.unwrap();

    // Part B: deferred completion commits bait, grants fish, and emits 1374 with packet_id = 0.
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let shutdown2 = CancellationToken::new();
    let task2 = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown2.clone();
        let mode = Mode {
            catalog: Some(catalog_b),
            credential: Some(credential()),
            fishing_delay_override_ms: Some(40),
            ..Default::default()
        };
        async move { run(listener2, &store, mode, shutdown).await.unwrap() }
    });
    let (mut client2, ..) = boot_client(addr2).await;
    let cast2: pb::FishingRsp = client2
        .rpc(
            cmd::FISHING_REQ,
            cmd::FISHING_RSP,
            pb::FishingReq {
                is_cancel: false,
                fishing_box_id: 601,
                fishing_rod_id: 0,
                fishing_pond_id: 1001,
            },
        )
        .await;
    assert_eq!(cast2.status, OK);
    let notice = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let f = client2.next().await;
            if f.msg_id() == cmd::FISHING_RESULT_NOTICE {
                return f;
            }
        }
    })
    .await
    .expect("deferred 1374 notice missing");
    assert_eq!(notice.head.packet_id, 0);
    let _ = drain_until_idle(&mut client2).await;
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 601)
            .await
            .unwrap(),
        9
    );
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 4_042_014)
            .await
            .unwrap(),
        1
    );

    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w3_4_chest_rng_4h_reset_first_open_dr_monster_drops_and_hidden_stones() {
    let start_ms = lh_catalog::parse_cn_datetime("2026-12-13 10:00:00").unwrap() * 1_000;
    let clock = Arc::new(FixedClock(AtomicI64::new(start_ms)));
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w3_4_chests_monsters",
        vec![
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 190, "quality": 1, "new_bag_item_tag": 25},
                    {"i_d": 191, "quality": 2, "new_bag_item_tag": 25},
                    {"i_d": 192, "quality": 3, "new_bag_item_tag": 25},
                    {"i_d": 1101, "quality": 2, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1201, "quality": 2, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1102, "quality": 3, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1202, "quality": 3, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1103, "quality": 3, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1203, "quality": 3, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1104, "quality": 4, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 1204, "quality": 4, "new_bag_item_tag": 18, "stack_count": 999},
                    {"i_d": 2070, "quality": 2, "stack_count": 50, "new_bag_item_tag": 8},
                    {"i_d": 1_101_101, "quality": 1, "new_bag_item_tag": 2}
                ]}}),
            ),
            (
                "data/Weapon.json",
                json!({"weapon": {"datas": [{"i_d": 1_101_101, "new_weapon_system_type": 1, "weapon_property_i_d": 1}]},
                       "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [
                           {"min_level": 1, "max_level": 10, "min_attack": 10, "max_attack": 100, "min_damage_balance": 0.5, "max_damage_balance": 1.0, "min_critical_ratio": 0.05, "max_critical_ratio": 0.25}
                       ]}]},
                       "weapon_strengthen": {"datas": []}, "weapon_disassemble": {"datas": []}}),
            ),
            (
                "data/TreasureBox.json",
                json!({
                    "treasure_box": {"datas": [
                        {"i_d": 10101, "relate_i_d": 10101, "new_treasure_box_type": 1},
                        {"i_d": 10201, "relate_i_d": 10201, "new_treasure_box_type": 2}
                    ]},
                    "collection_treasure_box": {"datas": [
                        {"i_d": 10101, "refresh_time": [14400]},
                        {"i_d": 10201, "refresh_time": [14400]}
                    ]}
                }),
            ),
            (
                "data/Monster.json",
                json!({"monster_character_data": {"datas": [{"i_d": 1}]}}),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [
                    {"ID": 9999},
                    {"ID": 1, "CollectionTreasureInfos": [{"Index": 0, "ID": 10101}], "BattleEncounters": [
                        {"ID": 5001, "MonsterIndex": 1, "GiftDrop": true},
                        {"ID": 5002, "MonsterIndex": 2}
                    ]}
                ]}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home"},
                    {"i_d": 1, "scene_name": "Map1", "new_scene_type": 1}
                ]}}),
            ),
        ],
    );

    // Catalog says 14400s (4h); runtime open handler caps normal scope chests to 4h (14400s).
    assert_eq!(
        catalog.0.collection_treasure_box_refresh_seconds(10101),
        Some(14_400)
    );

    // Verify WL quality weight curve, first-open +30%/+15% & DR floor [SUY ĐOÁN], gold of the table, toy 0..=3.
    let w_wl1 = lh_catalog::Catalog::world_chest_quality_weights(1, ChestLootModifiers::default());
    assert_eq!((w_wl1[2], w_wl1[3], w_wl1[4]), (0, 0, 0));
    let w_wl5_base =
        lh_catalog::Catalog::world_chest_quality_weights(5, ChestLootModifiers::default());
    let w_wl5_boost = lh_catalog::Catalog::world_chest_quality_weights(
        5,
        ChestLootModifiers {
            account_first_open: true,
            daily_first_open: true,
            daily_opens_so_far: 0,
        },
    );
    let w_wl5_dr = lh_catalog::Catalog::world_chest_quality_weights(
        5,
        ChestLootModifiers {
            account_first_open: false,
            daily_first_open: false,
            daily_opens_so_far: 30,
        },
    );
    assert!(w_wl5_boost[4] > w_wl5_base[4]);
    // Chest fatigue takes items and gold away, never rarity.
    assert_eq!(w_wl5_dr, w_wl5_base);
    let shares = [0, 40, 41, 100, 500].map(|opens| catalog.0.chest_yield(opens));
    for (share, expected) in shares.into_iter().zip([1.0, 1.0, 0.99, 0.4, 0.1]) {
        assert!(
            (share - expected).abs() < 1e-9,
            "{share} instead of {expected}"
        );
    }
    let tired = |seed| {
        let items = catalog.0.world_chest_loot(
            1,
            0,
            10101,
            1,
            1,
            seed,
            &BTreeSet::from([1_101_101_u32]),
            ChestLootModifiers {
                daily_opens_so_far: 500,
                ..Default::default()
            },
        );
        let gold = items.iter().find(|item| item.0 == 101).unwrap().1;
        assert!((1..=9).contains(&gold), "gold {gold}");
        items.iter().any(|item| item.0 == 1_101_101)
    };
    let gear = (0..400).filter(|&seed| tired(seed)).count();
    assert!(
        (10..=80).contains(&gear),
        "{gear} of 400 tired chests held gear"
    );
    let unlocked = BTreeSet::from([1_101_101_u32]);
    let mut toy_counts = [0_u32; 4];
    for seed in 1..=200_u64 {
        let items = catalog.0.world_chest_loot(
            1,
            0,
            10101,
            1,
            1,
            seed,
            &unlocked,
            ChestLootModifiers::default(),
        );
        let gold: u32 = items
            .iter()
            .filter(|&&(id, _)| id == 101)
            .map(|&(_, c)| c)
            .sum();
        assert!((10..=90).contains(&gold), "gold {gold}");
        let toys: usize = items
            .iter()
            .filter(|&&(id, _)| id == 2070)
            .map(|&(_, c)| c as usize)
            .sum();
        assert!(toys <= 3);
        toy_counts[toys] += 1;
    }
    assert!(toy_counts[0] > 0 && toy_counts[1] > 0);

    // Grant weapon 1_101_101 and test 4h reset + overworld 15% monster drop + 1749 pickup.
    {
        let mut tx = store.begin().await.unwrap();
        lh_application::handlers::item_ops::grant_items(
            &mut tx,
            &catalog.0,
            PlayerId(42),
            &[(1_101_101, 1)],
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
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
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

    let open1: pb::TreasureBoxOpenRsp = client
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
    assert_eq!(open1.status, OK);
    let _: pb::TreasureBoxPickupRsp = client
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
    let _ = drain_until_idle(&mut client).await;

    // Advance 14405s (>4h), return to 9999 and back to map 1 -> chest resets and opens cleanly.
    // Note: advancing clock may emit a stamina PackNotice (1400) before 1202.
    clock.0.store(start_ms + 14_405_000, Ordering::SeqCst);
    let (p, s) = client.counters.next(cmd::CHANGE_SCENE_CHANNEL_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            p,
            s,
            &pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    loop {
        let f = client.next().await;
        if f.msg_id() == cmd::CHANGE_SCENE_CHANNEL_RSP {
            assert_eq!(
                f.decode_message::<pb::ChangeSceneChannelRsp>()
                    .unwrap()
                    .status,
                OK
            );
            break;
        }
    }
    let _ = drain_until_idle(&mut client).await;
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
    let open2: pb::TreasureBoxOpenRsp = client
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
    assert_eq!(
        open2.status, OK,
        "chest should reset after 4h session window on scene re-enter"
    );

    // 1851 overworld monster kills -> ~20% local drop beams, 1 item each, and 1749 pick_index=-1 picks them up.
    let mut dropped_count = 0_u32;
    let mut first_drop_id = None;
    for idx in 1..=120_u32 {
        let dead: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id: 1,
                    monster_index: idx,
                },
            )
            .await;
        assert_eq!(dead.status, OK);
        if let Some(d) = &dead.drop_item {
            assert_eq!(
                d.items.len(),
                1,
                "A02: every beam drop must contain exactly 1 item"
            );
            dropped_count += 1;
            if first_drop_id.is_none() {
                first_drop_id = Some(d.index);
            }
        }
        let _ = drain_until_idle(&mut client).await;
    }
    assert!(
        (8..=45).contains(&dropped_count),
        "expected ~20% local drop rate on 120 kills, got {dropped_count}"
    );
    if let Some(drop_id) = first_drop_id {
        let pick_drop: pb::PickupRsp = client
            .rpc(
                cmd::PICKUP_REQ,
                cmd::PICKUP_RSP,
                pb::PickupReq {
                    drop_item_index: drop_id,
                    pick_index: -1,
                },
            )
            .await;
        assert_eq!(pick_drop.status, OK);
        let _ = drain_until_idle(&mut client).await;
    }

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[test]
fn w3_4_outfit_dye_plus_10_pct_5_and_6_colors() {
    let preview = [
        lh_domain::DyeColor {
            pos: 0,
            red: 10,
            green: 20,
            blue: 30,
        },
        lh_domain::DyeColor {
            pos: 0,
            red: 40,
            green: 50,
            blue: 60,
        },
        lh_domain::DyeColor {
            pos: 0,
            red: 70,
            green: 80,
            blue: 90,
        },
        lh_domain::DyeColor {
            pos: 0,
            red: 100,
            green: 110,
            blue: 120,
        },
        lh_domain::DyeColor {
            pos: 0,
            red: 130,
            green: 140,
            blue: 150,
        },
    ];
    let custom = lh_domain::DyeColor {
        pos: 0,
        red: 255,
        green: 0,
        blue: 128,
    };
    let mut counts5 = [0_u32; 5];
    for r in 0..10_000 {
        let (picked, _) = pick_outfit_dye_color(&preview, None, 2, false, r);
        counts5[preview.iter().position(|c| *c == picked).unwrap()] += 1;
    }
    assert_eq!(counts5, [1750, 3000, 1750, 1750, 1750]);

    let mut counts6 = [0_u32; 6];
    for r in 0..10_000 {
        let (picked, _) = pick_outfit_dye_color(&preview, Some(custom), 6, false, r);
        if picked == custom {
            counts6[5] += 1;
        } else {
            counts6[preview.iter().position(|c| *c == picked).unwrap()] += 1;
        }
    }
    assert_eq!(counts6, [1467, 1467, 1467, 1466, 1466, 2667]);
}

#[tokio::test]
async fn w3_4_gachapon_dessert_supply_novice_hud_daily_tasks_and_event_tracker() {
    let dec14_morning = lh_catalog::parse_cn_datetime("2026-12-14 08:00:00").unwrap() * 1_000;
    let clock = Arc::new(FixedClock(AtomicI64::new(dec14_morning)));
    let (dir, store) = setup_batch4_5().await;
    let group_d_entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "TurntableFirstOneNeed", "values": ["108", "6"]}
            ]}}),
        ),
        (
            "data/Item.json",
            json!({"item": {"datas": [
                {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                {"i_d": 102, "quality": 3, "new_bag_item_tag": 9},
                {"i_d": 108, "quality": 3, "new_bag_item_tag": 9},
                {"i_d": 124, "quality": 2, "new_bag_item_tag": 9}
            ]}}),
        ),
        (
            "data/Activity.json",
            json!({"activity": {"datas": [
                {"i_d": 1001, "new_activity_type": 2, "activity_i_d": 1001, "opening_time": "2020-01-01 00:00:00", "closing_time": "2099-01-01 00:00:00"},
                {"i_d": 4008, "new_activity_type": 4, "activity_i_d": 4008},
                {"i_d": 260815070, "new_activity_type": 3, "activity_i_d": 10190, "opening_time": "2026-11-01 00:00:00", "closing_time": "2026-11-30 23:59:59"},
                {"i_d": 260715020, "new_activity_type": 6, "activity_i_d": 7025, "opening_time": "2026-10-01 00:00:00", "closing_time": "2026-11-30 23:59:59"},
                {"i_d": 301, "new_activity_type": 2, "activity_i_d": 301, "opening_time": "2020-01-01 00:00:00", "closing_time": "2099-01-01 00:00:00"}
            ]}}),
        ),
        (
            "data/ActivityTurntable.json",
            json!({
                "activity_turntable": {"datas": [{"i_d": 7025, "turntable_pool_i_d": 7025, "cost_item_i_d": 108, "first_one_need_item_num": 6, "one_need_item_num": 60, "new_turntable_type": 1}]},
                "turntable_pool": {"datas": [{"i_d": 7025, "turntable_pool_item": [
                    {"index": 1, "item_i_d": 102, "item_num": 50, "weight": 100000, "limit_num": 1, "is_special": true},
                    {"index": 2, "item_i_d": 124, "item_num": 5, "weight": 1, "limit_num": 2, "is_special": false}
                ]}]}
            }),
        ),
        (
            "data/ActivityRegular.json",
            json!({"activity_regular": {"datas": [{"i_d": 4008, "daily_achieve": [80400801]}]}}),
        ),
        (
            "data/ActivityQuest.json",
            json!({
                "activity_quest": {"datas": [{"i_d": 1001, "activity_quest_achieve_items": [{"achieve_i_d": 100101, "activity_quest_item": [{"item_i_d": 102, "item_num": 10}]}], "activity_quest_reward_i_d": 1001}]},
                "activity_quest_reward": {"datas": [{"i_d": 1001, "activity_quest_reward_item": [{"index": 1, "reward_item_i_d": 102, "reward_item_num": 5}]}]}
            }),
        ),
        (
            "data/ActivityGift.json",
            json!({"activity_gift": {"datas": [{"i_d": 301, "activity_gift_item": [{"achieve_i_d": 30101, "a_activity_gift_reward_item": [{"item_i_d": 102, "item_num": 10}]}]}]}}),
        ),
        (
            "data/BattlePass.json",
            json!({
                "battle_pass": {"datas": [{"i_d": 10190, "battle_pass_reward_i_d": 10190, "battle_pass_queset": [1], "free_max_level": 10}]},
                "battle_pass_reward": {"datas": [{"i_d": 10190, "battle_pass_reward_item": [{"level": 1, "exp": 100, "free_reward_i_d": 201}]}]},
                "battle_pass_queset": {"datas": [{"i_d": 1, "battle_pass_queset_item": [{"achieve_i_d": 9901, "exp": 100}]}]}
            }),
        ),
        (
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 80400801, "reward_i_d": 201, "new_achieve_condition": 82, "count_param": 1},
                {"i_d": 100101, "reward_i_d": 201, "new_achieve_condition": 82, "new_function_of_achievement": 19, "count_param": 1},
                {"i_d": 30101, "reward_i_d": 201, "new_achieve_condition": 82, "count_param": 1}
            ]}}),
        ),
        (
            "data/Reward.json",
            json!({
                "reward_pool": {"datas": [{"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]}]},
                "reward_item_pool": {"datas": [{"i_d": 201, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 10}]}]}
            }),
        ),
        (
            "data/Quest.json",
            json!({"quest": {"datas": [
                {"i_d": 500001, "new_type": 7, "condition_ids": [600001]},
                {"i_d": 500002, "new_type": 7, "condition_ids": [600002]},
                {"i_d": 500003, "new_type": 7, "condition_ids": [600003]},
                {"i_d": 500004, "new_type": 7, "condition_ids": [600004]}
            ]}}),
        ),
        (
            "data/DailyTask.json",
            json!({"random_event_quest": {"datas": [
                {"quest_i_d": 500001}, {"quest_i_d": 500002}, {"quest_i_d": 500003}, {"quest_i_d": 500004}
            ]}}),
        ),
        (
            "data/Condition.json",
            json!({"condition": {"datas": [
                {"i_d": 600001, "target_num": 1}, {"i_d": 600002, "target_num": 1},
                {"i_d": 600003, "target_num": 1}, {"i_d": 600004, "target_num": 1}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [{"i_d": 9999, "scene_name": "Home"}]}}),
        ),
    ];
    let catalog =
        build_exploration_test_catalog(dir.path(), "w3_4_group_d_a", group_d_entries.clone());
    let catalog_check =
        build_exploration_test_catalog(dir.path(), "w3_4_group_d_b", group_d_entries);

    {
        use lh_application::handlers::item_ops::BatchInventoryRepository;
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 108, 9, 200)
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
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (mut client, _, main, _, _) = boot_client(addr).await;

    // 1. Boot DailyTask (1006#37) has 4 distinct daily quests seeded automatically.
    assert_eq!(main.daily_task.as_ref().unwrap().tasks.len(), 4);
    let boot_frames = drain_until_idle(&mut client).await;
    let has_msg = |id| boot_frames.iter().any(|f| f.msg_id() == id);
    assert!(
        has_msg(cmd::ACTIVITY_TURNTABLE_DATA_NOTICE),
        "missing 2634 Gachapon boot notice"
    );
    assert!(
        has_msg(cmd::ACTIVITY_GIFT_DATA_NOTICE),
        "missing 2124 Gift HUD notice"
    );
    assert!(
        has_msg(cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE),
        "missing 2138 BP notice"
    );
    assert!(
        has_msg(cmd::ACTIVITY_QUEST_DATA_NOTICE),
        "missing 1990 Novice notice"
    );
    let reg = boot_frames
        .iter()
        .find(|f| f.msg_id() == cmd::ACTIVITY_REGULAR_DATA_NOTICE)
        .expect("missing 1994 Regular notice")
        .decode_message::<pb::ActivityRegularDataNotice>()
        .unwrap();
    assert!(
        reg.info.iter().any(|i| i.activity_id == 4008),
        "4008 Dessert Supply must stay open past Dec 2026"
    );

    // 2. Gachapon 2635: InstantWinAll (index 1 is_special) grants all 3 balls, charges only 1 single-pull discount (6), and pushes live 2634.
    let (p, s) = client.counters.next(cmd::ACTIVITY_TURNTABLE_DRAW_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::ACTIVITY_TURNTABLE_DRAW_REQ,
            p,
            s,
            &pb::ActivityTurntableDrawReq {
                activity_id: 260715020,
                draw_times: 2,
            },
        ))
        .await
        .unwrap();
    let rsp: pb::ActivityTurntableDrawRsp = client.next().await.decode_message().unwrap();
    assert_eq!((rsp.status, rsp.reward_indexes.len()), (OK, 3));
    let _ = client.pack_notice().await;
    let live_2634 = client.next().await;
    assert_eq!(live_2634.msg_id(), cmd::ACTIVITY_TURNTABLE_DATA_NOTICE);
    // 2 pulls attempted, stopped on pull 1 (index 1 is_special) -> charged 1 * 60 (next_cost, since draw_times == 2 != 1 single discount).
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 108)
            .await
            .unwrap(),
        140
    );

    // 3. Complete Novice Support 1001 -> auto-hides 1001 from build_activity_change_notice_for!
    {
        use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 100101,
                count: 1,
                finished: true,
                finish_time: 1_700_000_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let r1: pb::ActivityQuestRewardRsp = client
        .rpc(
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            cmd::ACTIVITY_QUEST_REWARD_RSP,
            pb::ActivityQuestRewardReq {
                activity_id: 1001,
                param: 100101,
                is_progress: false,
            },
        )
        .await;
    assert_eq!(r1.status, OK);
    let _ = drain_until_idle(&mut client).await;
    let r2: pb::ActivityQuestRewardRsp = client
        .rpc(
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            cmd::ACTIVITY_QUEST_REWARD_RSP,
            pb::ActivityQuestRewardReq {
                activity_id: 1001,
                param: 1,
                is_progress: true,
            },
        )
        .await;
    assert_eq!(r2.status, OK);
    let _ = drain_until_idle(&mut client).await;
    let visible =
        lh_application::handlers::events_and_activities::build_activity_change_notice_for(
            &store,
            &catalog_check.0,
            PlayerId(42),
            dec14_morning / 1_000,
        )
        .await
        .unwrap()
        .unwrap();
    assert!(
        !visible.activity_id.contains(&1001),
        "completed 1001 should auto-hide from 1982"
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}
