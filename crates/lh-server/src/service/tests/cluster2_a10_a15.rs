use super::{
    batch4_5::setup_batch4_5, w4_3::build_w4_3_test_catalog, w4_multiplayer::join_local, *,
};
use crate::service::world9999_channels::{
    FURNITURE_BUDGET_BYTES, World9999ChannelRegistry, is_valid_recommend_preview,
};
use lh_application::{
    handlers::item_ops::grant_items,
    ports::{Repository, UnitOfWork},
};
use lh_domain::scene::{
    HomeStageTheme, home_item_subchair_seat_count, home_stage_static_seat_for_theme,
};
use prost::Message;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn drain_c2(client: &mut Client) -> Vec<Frame> {
    let mut out = Vec::new();
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(60), client.socket.next()).await
    {
        client.response_sequence += 1;
        assert_eq!(frame.head.seq_id, client.response_sequence);
        out.push(frame);
    }
    out
}

async fn rpc_collect_c2<R: Message + Default>(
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

async fn jump_channel_c2(
    client: &mut Client,
    scene_id: u32,
    channel_label: u32,
) -> (pb::ChangeSceneChannelRsp, pb::SceneData, Vec<Frame>) {
    let (rsp, mut notices): (pb::ChangeSceneChannelRsp, _) = rpc_collect_c2(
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
    assert_eq!(
        rsp.status, OK,
        "ChangeSceneChannelReq({scene_id}, {channel_label}) failed with status={}",
        rsp.status
    );
    let mut scene = None;
    loop {
        let frame = client.next().await;
        let id = frame.msg_id();
        if id == cmd::SCENE_DATA_NOTICE {
            let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
            assert_eq!(notice.status, OK);
            scene = notice.data;
            if scene_id != 9999 {
                notices.extend(drain_c2(client).await);
                break;
            }
        } else if id == cmd::SCENE_WEATHER_CHANGE_NOTICE {
            notices.push(frame);
            notices.extend(drain_c2(client).await);
            break;
        } else {
            notices.push(frame);
        }
    }
    (rsp, scene.expect("missing SCENE_DATA_NOTICE"), notices)
}

#[tokio::test]
async fn cluster2_a11_recommend_channel_0_1_5_9_filtering_reopen_and_20_reentries() {
    // 1. URL/image_id validation + strict isolation from A15 PhotoWall CDN routes.
    assert!(is_valid_recommend_preview(
        "https://cdn.example.invalid/rec/1581112.png",
        "rec_1581112"
    ));
    for (url, id) in [
        ("", ""),
        ("", "rec_1"),
        ("https://cdn.example.invalid/rec/1.png", ""),
        ("not-a-url", "rec_1"),
        ("http://127.0.0.1/", "rec_1"),
        ("http://127.0.0.1:62503/photos/42", "rec_42"),
        ("http://127.0.0.1:62503/photos/thumb/42.webp", "rec_42"),
        ("http://127.0.0.1:62503/thumb/42", "rec_42"),
        ("https://cdn.example.invalid/rec/1.png ", "rec_1"),
    ] {
        assert!(
            !is_valid_recommend_preview(url, id),
            "invalid preview ({url:?}, {id:?}) must be rejected"
        );
    }

    // 2. Filter tests for 0 / 1 / 5 / 9 valid rows.
    let base = World9999ChannelRegistry::default_presets();
    assert!(base.recommend_channels().channel_list.is_empty());
    assert!(base.recommend_channels_if_non_empty().is_none());

    let featured = [
        1_581_112_u32,
        1_538_147,
        7_545_691,
        1_168_688,
        514,
        8888,
        1000,
        2000,
        3000,
    ];
    let make_registry = |valid_count: usize| {
        let mut reg = World9999ChannelRegistry::default_presets();
        for (i, &ch) in featured.iter().enumerate() {
            let mut preset = reg.preset(ch).unwrap().clone();
            if i < valid_count {
                preset.recommend_image_url =
                    Some(format!("https://cdn.example.invalid/rec/{ch}.png"));
                preset.recommend_image_id = Some(format!("rec_{ch}"));
            } else if i == valid_count {
                // Inject malformed & PhotoWall URLs to confirm filter drops them.
                preset.recommend_image_url = Some(format!("http://127.0.0.1:62503/photos/{ch}"));
                preset.recommend_image_id = Some(format!("photo_{ch}"));
            }
            reg.register(preset);
        }
        reg
    };
    for target_count in [1_usize, 5, 9] {
        let reg = make_registry(target_count);
        let rec = reg
            .recommend_channels_if_non_empty()
            .expect("non-empty 2630");
        assert_eq!(rec.channel_list.len(), target_count);
        for (idx, row) in rec.channel_list.iter().enumerate() {
            assert_eq!(row.index, (idx + 1) as u32);
            assert!(is_valid_recommend_preview(&row.image_url, &row.image_id));
        }
    }

    // 3. Live server test with 0 valid previews (default): 0x 2630 at boot, reconnect, and 20 re-entries;
    //    stock CN channels 39/2333/1314/404/1225 still work cleanly.
    {
        let (dir, store) = setup_batch4_5().await;
        let catalog = build_w4_3_test_catalog(dir.path(), "c2_a11_zero");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn({
            let store = store.shared();
            let shutdown = shutdown.clone();
            async move {
                run(
                    listener,
                    &store,
                    Mode {
                        credential: Some(credential()),
                        catalog: Some(catalog),
                        push_recommend_channels: true,
                        ..Default::default()
                    },
                    shutdown,
                )
                .await
                .unwrap();
            }
        });
        let (mut client, ..) = boot_client(address).await;
        assert!(
            !drain_c2(&mut client)
                .await
                .iter()
                .any(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
        );
        for stock in [39, 2333, 1314, 404, 1225] {
            let (rsp, _, _) = jump_channel_c2(&mut client, 9999, stock).await;
            assert_eq!(rsp.status, OK);
        }
        for _ in 0..20 {
            let (_, _, away_notices) = jump_channel_c2(&mut client, 101, 0).await;
            assert!(
                !away_notices
                    .iter()
                    .any(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
            );
            let (_, _, home_notices) = jump_channel_c2(&mut client, 9999, 8_150_155).await;
            assert!(
                !home_notices
                    .iter()
                    .any(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
            );
        }
        drop(client);
        shutdown.cancel();
        task.await.unwrap();
        store.close().await;
    }

    // 4. Live server test with 5 valid-preview channels: pushed on boot, reconnect, and every Scene 9999 re-entry.
    {
        let (dir, store) = setup_batch4_5().await;
        let catalog = build_w4_3_test_catalog(dir.path(), "c2_a11_five");
        let reg5 = make_registry(5);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn({
            let store = store.shared();
            let shutdown = shutdown.clone();
            async move {
                run(
                    listener,
                    &store,
                    Mode {
                        credential: Some(credential()),
                        catalog: Some(catalog),
                        world9999_channels: reg5,
                        push_recommend_channels: true,
                        ..Default::default()
                    },
                    shutdown,
                )
                .await
                .unwrap();
            }
        });
        let (mut client, ..) = boot_client(address).await;
        let boot_frames = drain_c2(&mut client).await;
        let boot_rec: pb::GmRecommendChannelNotice = boot_frames
            .iter()
            .find(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
            .expect("valid 5-row 2630 must arrive at boot")
            .decode_message()
            .unwrap();
        assert_eq!(boot_rec.channel_list.len(), 5);

        for _ in 0..20 {
            let _ = jump_channel_c2(&mut client, 101, 0).await;
            let (_, _, home_notices) = jump_channel_c2(&mut client, 9999, 8_150_155).await;
            let rec: pb::GmRecommendChannelNotice = home_notices
                .iter()
                .find(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
                .expect("valid 2630 must arrive on returning to 9999")
                .decode_message()
                .unwrap();
            assert_eq!(rec.channel_list.len(), 5);
        }

        // Reconnect session (is_reconnect: true) preserves 5-row 2630 cleanly.
        let (resume_pkt, _) = client.counters.next(cmd::GM_RECOMMEND_CHANNEL_NOTICE);
        let _ = client.socket.get_mut().shutdown().await;
        drop(client);
        tokio::time::sleep(Duration::from_millis(25)).await;
        let mut client2 = Client {
            socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
            counters: fixture::RequestCounters::default(),
            response_sequence: 0,
        };
        let v: pb::VerifyLoginTokenRsp = client2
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
        assert_eq!(v.status, OK);
        client2
            .socket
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
        let login_frame = tokio::time::timeout(Duration::from_secs(5), client2.socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(login_frame.msg_id(), cmd::PLAYER_LOGIN_RSP);
        client2.response_sequence = login_frame.head.seq_id;
        let l: pb::PlayerLoginRsp = login_frame.decode_message().unwrap();
        assert_eq!((l.status, l.reconnect_success), (OK, true));
        let recon_rec: pb::GmRecommendChannelNotice = drain_c2(&mut client2)
            .await
            .iter()
            .find(|f| f.msg_id() == cmd::GM_RECOMMEND_CHANNEL_NOTICE)
            .expect("2630 on reconnect")
            .decode_message()
            .unwrap();
        assert_eq!(recon_rec.channel_list.len(), 5);

        drop(client2);
        shutdown.cancel();
        task.await.unwrap();
        store.close().await;
    }
}

#[tokio::test]
async fn cluster2_a12_all_17_presets_1016_size_poses_and_showcase_isolation() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_3_test_catalog(dir.path(), "c2_a12");
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(5_044_128, 1)])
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
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });

    let (mut client, .., initial_scene) = boot_client(address).await;
    let own_label = initial_scene.channel_label;
    let initial_count = initial_scene
        .scene_garden_data
        .as_ref()
        .map_or(0, |g| g.garden_furniture_info_map.len());
    let registry = World9999ChannelRegistry::default_presets();

    let all_17 = [
        39_u32, 2333, 1314, 404, 1225, 514, 8888, 1000, 2000, 3000, 9001, 9002, 9003, 1_581_112,
        1_538_147, 7_545_691, 1_168_688,
    ];
    for ch in all_17 {
        let preset = registry.preset(ch).unwrap();
        let (rsp, scene, _) = jump_channel_c2(&mut client, 9999, ch).await;
        assert_eq!(rsp.status, OK);
        assert_eq!(scene.channel_label, ch);
        let notice_bytes = pb::SceneDataNotice {
            status: OK,
            data: Some(scene.clone()),
        }
        .encoded_len();
        assert!(
            notice_bytes < lh_net::BODY_CAP,
            "preset {ch} 1016 bytes={notice_bytes}"
        );
        if let Some(garden) = &scene.scene_garden_data {
            assert!(garden.encoded_len() <= FURNITURE_BUDGET_BYTES);
            assert_eq!(
                garden.garden_furniture_info_map.len(),
                preset.furniture.len()
            );
            for info in garden.garden_furniture_info_map.values() {
                assert!(info.pos.is_some());
                assert!(info.rotation.is_some());
            }
        } else {
            assert!(preset.furniture.is_empty());
        }
        if preset.is_showcase {
            let save_rsp: pb::SetArchiveInfoRsp = client
                .rpc(
                    cmd::SET_ARCHIVE_INFO_REQ,
                    cmd::SET_ARCHIVE_INFO_RSP,
                    pb::SetArchiveInfoReq {
                        key: "showcase_leak_check".into(),
                        ..Default::default()
                    },
                )
                .await;
            // Archive keys work without touching garden ownership; furniture write is strictly denied.
            let _ = save_rsp;
            let place: pb::HandingFurnitureRsp = client
                .rpc(
                    cmd::HANDING_FURNITURE_REQ,
                    cmd::HANDING_FURNITURE_RSP,
                    pb::HandingFurnitureReq { item_id: 5_044_128 },
                )
                .await;
            assert_ne!(place.status, OK, "showcase {ch} must block furniture hand");
        }
    }

    let (_, back_scene, _) = jump_channel_c2(&mut client, 9999, own_label).await;
    assert_eq!(
        back_scene
            .scene_garden_data
            .as_ref()
            .map_or(0, |g| g.garden_furniture_info_map.len()),
        initial_count
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster2_a13_chair_catalog_130004_12_stages_overlap_and_preset_sitting() {
    // 1. Verify all 12 HomeStageTheme variants + 130004 = 1 seat vs 30004 = 2 seats + Ferris/Cake overlap + 5043910.
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        130_004,
        0
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        130_004,
        1
    ));
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30_004,
        0
    ));
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30_004,
        1
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Christmas),
        30_004,
        2
    ));

    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::FerrisWheel),
        10_084,
        3
    ));
    assert!(home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Cake),
        10_084,
        0
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Cake),
        10_084,
        1
    ));

    for (theme, id) in [
        (HomeStageTheme::Halloween, 10_016_i64),
        (HomeStageTheme::Hotpot, 10_075),
        (HomeStageTheme::BandRecruit, 210_001),
        (HomeStageTheme::HalfAnniversary, 220_001),
        (HomeStageTheme::SpringFestival, 230_001),
        (HomeStageTheme::Anniversary, 240_001),
        (HomeStageTheme::ClubRecruit, 20_025),
    ] {
        assert!(home_stage_static_seat_for_theme(Some(theme), id, 0));
    }
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Default),
        10_015,
        0
    ));
    assert!(!home_stage_static_seat_for_theme(
        Some(HomeStageTheme::Sakura),
        10_015,
        0
    ));
    assert_eq!(home_item_subchair_seat_count(5_043_910, 20_010), Some(2));

    // 2. Live TCP: showcase 1168688 positive preset chair (5043916) can be sat on (1801)
    //    WITHOUT granting GARDEN_PLACE_CHARACTER_REQ (2625) or furniture edit rights!
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_3_test_catalog(dir.path(), "c2_a13_sit");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });

    let (mut client, ..) = boot_client(address).await;
    let (rsp, scene, _) = jump_channel_c2(&mut client, 9999, 1_168_688).await;
    assert_eq!(rsp.status, OK);
    let chair_5043916_fid = scene
        .scene_garden_data
        .unwrap()
        .garden_furniture_info_map
        .values()
        .find(|f| f.furniture_item_id == 5_043_916)
        .expect("1168688 preset must contain 5043916")
        .furniture_id;

    let sit_ok: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: chair_5043916_fid,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(
        sit_ok.status, OK,
        "must be able to sit on showcase preset chair"
    );
    let _ = drain_c2(&mut client).await;

    let stand_ok: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: chair_5043916_fid,
                seat_id: 0,
                is_sit: false,
            },
        )
        .await;
    assert_eq!(stand_ok.status, OK);
    let _ = drain_c2(&mut client).await;

    let sit_bad: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: chair_5043916_fid,
                seat_id: 17,
                is_sit: true,
            },
        )
        .await;
    assert_ne!(sit_bad.status, OK);

    // Negative control: 2625 GardenPlaceCharacterReq remains strictly forbidden on showcase!
    let edit_denied: pb::GardenPlaceCharacterRsp = client
        .rpc(
            cmd::GARDEN_PLACE_CHARACTER_REQ,
            cmd::GARDEN_PLACE_CHARACTER_RSP,
            pb::GardenPlaceCharacterReq {
                character_id: 101,
                furniture_id: chair_5043916_fid,
                seat_id: 0,
                is_remove: false,
            },
        )
        .await;
    assert_ne!(edit_denied.status, OK);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster2_a14_beacon_cycle_quit_vs_dismiss_and_room_switch_clears_party() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_3_test_catalog(dir.path(), "c2_a14");
    for (uid, id) in [("alice_a14", 501_u32), ("bob_a14", 502_u32)] {
        lh_application::canonical::seed_profile(
            &store,
            &catalog.0,
            &mut fixture::FixtureRandom(id as u64),
            ProvisionPlayer {
                account_type: 0,
                sdk_uid: uid.into(),
                player: PlayerId(id),
                name: uid.into(),
                tier: UidTier::Standard,
                world_level: 0.try_into().unwrap(),
                scene: lh_domain::GardenChannel::SCENE,
                utc: store.utc_now().await.unwrap(),
            },
        )
        .await
        .unwrap();
    }
    let creds = vec![
        Credential::new(0, "alice_a14".into(), "test-alice_a14").unwrap(),
        Credential::new(0, "bob_a14".into(), "test-bob_a14").unwrap(),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    local_accounts: creds,
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });

    let mut alice = join_local(address, "alice_a14").await;
    let mut bob = join_local(address, "bob_a14").await;
    let _ = jump_channel_c2(&mut alice, 9999, 64).await;
    let _ = jump_channel_c2(&mut bob, 9999, 64).await;
    let _ = drain_c2(&mut alice).await;
    let _ = drain_c2(&mut bob).await;

    // 1. Create party -> Place -> Move(no pos) -> Re-Place -> Retrive.
    let created: pb::MpTeamCreateRsp = alice
        .rpc(
            cmd::MP_TEAM_CREATE_REQ,
            cmd::MP_TEAM_CREATE_RSP,
            pb::MpTeamCreateReq {
                team_name: "a14-team".into(),
                mode_id: 1001,
                sub_mode_id: 100101,
                character_id: 101,
            },
        )
        .await;
    assert_eq!(created.status, OK);
    let tid = created.team_detail.unwrap().base.unwrap().team_id;
    let _ = drain_c2(&mut alice).await;

    let (p1, _): (pb::MpBeaconActionRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 1,
            position: Some(pb::Vector3 {
                x: 150,
                decimal_places: 2,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(p1.status, OK);
    let bob_seen = drain_c2(&mut bob).await;
    let scene_notice: pb::SceneMpBeaconNotice = bob_seen
        .iter()
        .find(|f| f.msg_id() == cmd::SCENE_MP_BEACON_NOTICE)
        .unwrap()
        .decode_message()
        .unwrap();
    assert!(scene_notice.beacons.contains_key(&501));

    let (moved, _): (pb::MpBeaconActionRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 2,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(moved.beacon.as_ref().unwrap().status, 2);
    assert_eq!(
        moved.beacon.as_ref().unwrap().position.as_ref().unwrap().x,
        150
    );

    let (p2, _): (pb::MpBeaconActionRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 1,
            position: Some(pb::Vector3 {
                x: 320,
                decimal_places: 2,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        p2.beacon.as_ref().unwrap().position.as_ref().unwrap().x,
        320
    );

    let (ret, _): (pb::MpBeaconActionRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_BEACON_ACTION_REQ,
        cmd::MP_BEACON_ACTION_RSP,
        pb::MpBeaconActionReq {
            action: 3,
            ..Default::default()
        },
    )
    .await;
    assert!(ret.beacon.is_none());
    let _ = drain_c2(&mut alice).await;
    let _ = drain_c2(&mut bob).await;

    // 2. Invite & Join -> non-leader Dismiss rejected -> Quit vs Leader Dismiss separated cleanly.
    let (inv, _): (pb::MpTeamInviteRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_TEAM_INVITE_REQ,
        cmd::MP_TEAM_INVITE_RSP,
        pb::MpTeamInviteReq { target_id: 502 },
    )
    .await;
    assert_eq!(inv.status, OK);
    let _ = drain_c2(&mut bob).await;

    let (j, _): (pb::MpTeamJoinRsp, _) = rpc_collect_c2(
        &mut bob,
        cmd::MP_TEAM_JOIN_REQ,
        cmd::MP_TEAM_JOIN_RSP,
        pb::MpTeamJoinReq {
            team_id: tid,
            character_id: 101,
        },
    )
    .await;
    assert_eq!(j.status, OK);
    let _ = drain_c2(&mut alice).await;
    let _ = drain_c2(&mut bob).await;

    let (bad_dismiss, _): (pb::MpTeamDismissRsp, _) = rpc_collect_c2(
        &mut bob,
        cmd::MP_TEAM_DISMISS_REQ,
        cmd::MP_TEAM_DISMISS_RSP,
        pb::MpTeamDismissReq {},
    )
    .await;
    assert_ne!(bad_dismiss.status, OK, "non-leader cannot dismiss team");

    let (bob_quit, bob_quit_notices): (pb::MpTeamQuitRsp, _) = rpc_collect_c2(
        &mut bob,
        cmd::MP_TEAM_QUIT_REQ,
        cmd::MP_TEAM_QUIT_RSP,
        pb::MpTeamQuitReq {},
    )
    .await;
    assert_eq!(bob_quit.status, OK);
    let bob_more = drain_c2(&mut bob).await;
    assert!(
        bob_quit_notices
            .iter()
            .chain(bob_more.iter())
            .any(|f| f.msg_id() == cmd::MP_TEAM_DISMISS_NOTICE)
    );
    let _ = drain_c2(&mut alice).await;
    let (info_after_quit, _): (pb::MpTeamInfoRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_TEAM_INFO_REQ,
        cmd::MP_TEAM_INFO_RSP,
        pb::MpTeamInfoReq { team_id: tid },
    )
    .await;
    assert_eq!(info_after_quit.status, OK);

    let (dis_ok, _): (pb::MpTeamDismissRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_TEAM_DISMISS_REQ,
        cmd::MP_TEAM_DISMISS_RSP,
        pb::MpTeamDismissReq {},
    )
    .await;
    assert_eq!(dis_ok.status, OK);
    let _ = drain_c2(&mut alice).await;

    // 3. Changing world away from Scene 9999 cleanly dissolves active party & sends 2453 so yellow name never sticks!
    let (c2, _): (pb::MpTeamCreateRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_TEAM_CREATE_REQ,
        cmd::MP_TEAM_CREATE_RSP,
        pb::MpTeamCreateReq {
            team_name: "room-switch".into(),
            mode_id: 1001,
            sub_mode_id: 100101,
            character_id: 101,
        },
    )
    .await;
    let tid2 = c2.team_detail.unwrap().base.unwrap().team_id;
    let _ = rpc_collect_c2::<pb::MpBeaconActionRsp>(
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
    let _ = rpc_collect_c2::<pb::MpTeamInviteRsp>(
        &mut alice,
        cmd::MP_TEAM_INVITE_REQ,
        cmd::MP_TEAM_INVITE_RSP,
        pb::MpTeamInviteReq { target_id: 502 },
    )
    .await;
    let _ = drain_c2(&mut bob).await;
    let _ = rpc_collect_c2::<pb::MpTeamJoinRsp>(
        &mut bob,
        cmd::MP_TEAM_JOIN_REQ,
        cmd::MP_TEAM_JOIN_RSP,
        pb::MpTeamJoinReq {
            team_id: tid2,
            character_id: 101,
        },
    )
    .await;
    let _ = drain_c2(&mut alice).await;
    let _ = drain_c2(&mut bob).await;

    let (sw_rsp, _, sw_notices) = jump_channel_c2(&mut alice, 101, 0).await;
    assert_eq!(sw_rsp.status, OK);
    assert!(
        sw_notices
            .iter()
            .any(|f| f.msg_id() == cmd::MP_TEAM_DISMISS_NOTICE),
        "leaving Scene 9999 must emit MP_TEAM_DISMISS_NOTICE to clear yellow name"
    );
    assert!(
        drain_c2(&mut bob)
            .await
            .iter()
            .any(|f| f.msg_id() == cmd::MP_TEAM_DISMISS_NOTICE)
    );
    let (gone, _): (pb::MpTeamInfoRsp, _) = rpc_collect_c2(
        &mut alice,
        cmd::MP_TEAM_INFO_REQ,
        cmd::MP_TEAM_INFO_RSP,
        pb::MpTeamInfoReq { team_id: tid2 },
    )
    .await;
    assert_ne!(gone.status, OK);

    drop((alice, bob));
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn cluster2_a15_photowall_get_head_webp_metadata_and_2630_separation() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = build_w4_3_test_catalog(dir.path(), "c2_a15");
    let store = SqliteStore::open(&dir.path().join("c2_a15.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    lh_application::canonical::seed_profile(
        &store,
        &catalog.0,
        &mut fixture::FixtureRandom(31),
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "photo_owner_c2".into(),
            player: PlayerId(701),
            name: "AlphaTester".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let cred = Credential::new(0, "photo_owner_c2".into(), "test-photo_owner_c2").unwrap();
    let game_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let game_addr = game_listener.local_addr().unwrap();
    let ctrl_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ctrl_addr = ctrl_listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let game_task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                game_listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    local_accounts: vec![cred],
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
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

    let mut client = join_local(game_addr, "photo_owner_c2").await;
    let webp = b"RIFF\x1c\x00\x00\x00WEBPVP8 \x10\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
    let up: pb::UploadPhotoShareRsp = client
        .rpc(
            cmd::UPLOAD_PHOTO_SHARE_REQ,
            cmd::UPLOAD_PHOTO_SHARE_RSP,
            pb::UploadPhotoShareReq {
                file: webp.clone(),
                title: "Spring Courtyard".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(up.status, OK);
    let info = up.info.unwrap();
    assert_eq!(info.player_name, "AlphaTester");
    assert_eq!(info.title, "Spring Courtyard");
    let code = info.code;

    let search: pb::PhotoShareSearchRsp = client
        .rpc(
            cmd::PHOTO_SHARE_SEARCH_REQ,
            cmd::PHOTO_SHARE_SEARCH_RSP,
            pb::PhotoShareSearchReq {
                search_type: 3,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(search.photos.len(), 1);
    assert_eq!(search.photos[0].player_name, "AlphaTester");
    assert_eq!(search.photos[0].title, "Spring Courtyard");

    let detail: pb::PhotoShareDetailRsp = client
        .rpc(
            cmd::PHOTO_SHARE_DETAIL_REQ,
            cmd::PHOTO_SHARE_DETAIL_RSP,
            pb::PhotoShareDetailReq {
                code,
                ..Default::default()
            },
        )
        .await;
    let detail_info = detail.info.unwrap();
    assert_eq!(detail_info.player_name, "AlphaTester");
    assert_eq!(detail_info.title, "Spring Courtyard");

    for (method, path, want_ok, want_body) in [
        ("GET", format!("/photos/thumb/{code}"), true, true),
        ("HEAD", format!("/photos/thumb/{code}"), true, false),
        ("GET", format!("/photos/{code}"), true, true),
        ("HEAD", format!("/photos/{code}"), true, false),
        ("GET", format!("/thumb/{code}?v=2"), true, true),
        ("HEAD", format!("/{code}.webp"), true, false),
        ("GET", format!("/photos/{code}.webp"), true, true),
        ("HEAD", "/photos/9999999".to_owned(), false, false),
    ] {
        let mut s = TcpStream::connect(ctrl_addr).await.unwrap();
        let req = format!("{method} {path} HTTP/1.1\r\nHost: {ctrl_addr}\r\n\r\n");
        s.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let hdr = std::str::from_utf8(&buf[..split]).unwrap();
        let body = &buf[split + 4..];
        if want_ok {
            assert!(hdr.starts_with("HTTP/1.1 200 OK"), "{method} {path}: {hdr}");
            assert!(
                hdr.contains("Content-Type: image/webp"),
                "{method} {path}: {hdr}"
            );
            if want_body {
                assert_eq!(body, webp.as_slice());
            } else {
                assert!(body.is_empty());
            }
        } else {
            assert!(
                hdr.starts_with("HTTP/1.1 404 Not Found"),
                "{method} {path}: {hdr}"
            );
            assert!(body.is_empty());
        }
    }

    // PhotoWall CDN URLs are strictly rejected from 2630 RecommendChannel.
    assert!(!is_valid_recommend_preview(
        &format!("http://{ctrl_addr}/photos/thumb/{code}"),
        "photo_1"
    ));
    assert!(!is_valid_recommend_preview(
        &format!("http://{ctrl_addr}/photos/{code}"),
        "photo_2"
    ));

    drop(client);
    shutdown.cancel();
    game_task.await.unwrap();
    ctrl_task.await.unwrap();
    store.close().await;
}
