use super::*;
use lh_application::{
    handlers::fashion_and_appearance::FashionAppearanceRepository,
    ports::{Repository, UnitOfWork},
};
use lh_domain::scene::SceneRoom;

#[test]
fn beacon_scope_includes_owner() {
    let home = SceneRoom {
        scene_id: 9999,
        channel_id: 64,
        channel_label: 64,
        garden_owner: None,
    };
    assert_ne!(
        home,
        SceneRoom {
            garden_owner: Some(PlayerId(42)),
            ..home
        }
    );
}

#[tokio::test]
async fn disconnect_releases_seat_and_directory_entry() {
    let (directory, worker) = directory::Directory::start();
    let room = SceneRoom {
        scene_id: 9999,
        channel_id: 64,
        channel_label: 64,
        garden_owner: None,
    };
    for id in [1, 2] {
        directory
            .enter(
                id,
                directory::Member {
                    room,
                    player: PlayerId(id as u32),
                    avatar: None,
                    seat: None,
                },
            )
            .await
            .unwrap();
    }
    assert_eq!(directory.peers(1, room).await.unwrap().len(), 1);
    let seat = lh_domain::scene::SceneSeat {
        furniture_id: 58,
        seat_id: 0,
    };
    assert!(matches!(
        directory.sit(2, seat, true).await.unwrap(),
        directory::SeatResult::Applied
    ));
    directory.leave(2, None).await.unwrap();
    assert!(directory.peers(1, room).await.unwrap().is_empty());
    assert!(matches!(
        directory.sit(1, seat, true).await.unwrap(),
        directory::SeatResult::Applied
    ));
    drop(directory);
    worker.await.unwrap();
}

pub(super) async fn join_local(address: std::net::SocketAddr, uid: &str) -> Client {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
    };
    let verify: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: uid.into(),
                login_token: format!("test-{uid}"),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verify.status, OK);
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(login.status, OK);
    let main: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!(main.status, OK);
    client.boot_notices().await;
    client
}

#[tokio::test]
async fn two_local_accounts_share_photos_and_friendship_over_tcp() {
    let tmp = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(tmp.path(), &[]);
    let store = SqliteStore::open(&tmp.path().join("social.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let mut local_accounts = vec![];
    let mut rng = fixture::FixtureRandom(5);
    for (id, uid) in [(91, "alice"), (92, "bob")] {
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
    let mut alice = join_local(address, "alice").await;
    let mut bob = join_local(address, "bob").await;
    let photo: pb::UploadPhotoShareRsp = alice
        .rpc(
            cmd::UPLOAD_PHOTO_SHARE_REQ,
            cmd::UPLOAD_PHOTO_SHARE_RSP,
            pb::UploadPhotoShareReq {
                file: vec![1, 2, 3],
                title: "sample".into(),
                ..Default::default()
            },
        )
        .await;
    let code = photo.info.unwrap().code;
    let liked: pb::OperatePhotoShareRsp = bob
        .rpc(
            cmd::OPERATE_PHOTO_SHARE_REQ,
            cmd::OPERATE_PHOTO_SHARE_RSP,
            pb::OperatePhotoShareReq {
                code,
                operate_type: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(liked.status, OK);
    let add: pb::FriendAddRsp = alice
        .rpc(
            cmd::FRIEND_ADD_REQ,
            cmd::FRIEND_ADD_RSP,
            pb::FriendAddReq { player_id: 92 },
        )
        .await;
    assert_eq!(add.status, OK);
    assert_eq!(bob.next().await.msg_id(), cmd::FRIEND_HANDLE_NOTICE);
    let accepted: pb::FriendHandleRsp = bob
        .rpc(
            cmd::FRIEND_HANDLE_REQ,
            cmd::FRIEND_HANDLE_RSP,
            pb::FriendHandleReq {
                player_id: 91,
                is_agree: true,
            },
        )
        .await;
    assert_eq!(accepted.status, OK);
    assert_eq!(store.links(91, 2).await.unwrap(), [92]);
    assert_eq!(store.links(92, 2).await.unwrap(), [91]);
    alice.drain().await;
    bob.drain().await;
    // Nearby, channel and private. The sender's game draws its own message, so only the other player
    // is sent one, with the badge and the frame the sender wears.
    let mut tx = store.begin().await.unwrap();
    tx.update_player_appearance(PlayerId(91), 9002, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let character = store.snapshot(PlayerId(91)).await.unwrap().characters[0].character_id;
    lh_application::state::mutate_state(
        &store,
        PlayerId(91),
        lh_application::state::StateChange::Appearance {
            character_id: character,
            appearance: lh_domain::Appearance {
                badge: 11,
                ..Default::default()
            },
            ownership: vec![],
        },
    )
    .await
    .unwrap();
    for (kind, player_id) in [(0, 0), (1, 0), (2, 92)] {
        let text = format!("hello {kind}");
        let sent: pb::SendChatMsgRsp = alice
            .rpc(
                cmd::SEND_CHAT_MSG_REQ,
                cmd::SEND_CHAT_MSG_RSP,
                pb::SendChatMsgReq {
                    r#type: kind,
                    player_id,
                    text: text.clone(),
                    ..Default::default()
                },
            )
            .await;
        assert_eq!((sent.status, &sent.text), (OK, &text));
        let mut messages = Vec::new();
        for client in [&mut alice, &mut bob] {
            let frames = client.drain().await;
            messages.push(
                frames
                    .iter()
                    .filter(|f| f.msg_id() == cmd::CHAT_MSG_NOTICE)
                    .map(|f| f.decode_message::<pb::ChatMsgNotice>().unwrap())
                    .collect::<Vec<_>>(),
            );
        }
        assert!(
            messages[0].is_empty(),
            "type {kind} came back to its sender"
        );
        if kind == 0 {
            // Each stands in their own garden, out of earshot.
            assert!(messages[1].is_empty());
            continue;
        }
        let [notice] = messages[1].as_slice() else {
            panic!("type {kind}: {:?}", messages[1]);
        };
        let msg = notice.msg.as_ref().unwrap();
        assert_eq!((notice.r#type, msg.player_id, &msg.text), (kind, 91, &text));
        assert_eq!((msg.badge, msg.avatar_frame), (11, 9002), "type {kind}");
    }
    drop((alice, bob));
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
    let reopened = SqliteStore::open(&tmp.path().join("social.sqlite3"), 1)
        .await
        .unwrap();
    assert_eq!(reopened.links(91, 2).await.unwrap(), [92]);
    assert_eq!(
        reopened.photo_payload(code).await.unwrap(),
        Some(vec![1, 2, 3])
    );
    assert_eq!(reopened.photos(91, 7, code, 0).await.unwrap()[0].likes, 1);
}

#[tokio::test]
async fn n02_broadcast_lag_recovers_room_and_social_state() {
    use tokio::net::TcpListener;

    let tmp = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(tmp.path(), &[]);
    let store = SqliteStore::open(&tmp.path().join("n02-lag.sqlite3"), 4)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let mut rng = fixture::FixtureRandom(9);
    let player_id = PlayerId(91);
    lh_application::canonical::seed_profile(
        &store,
        &catalog.0,
        &mut rng,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "alice".into(),
            player: player_id,
            name: "alice".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    let (directory, directory_task) = super::super::directory::Directory::start();
    let hub = super::super::multiplayer::ChannelHub::with_capacity(2);
    let (events_tx, mut events_rx) = tokio::sync::broadcast::channel(2);
    let mut social_rx = hub.subscribe();
    let world = super::super::world::World {
        hub: hub.clone(),
        directory,
        events: events_tx.clone(),
        dice: Default::default(),
    };
    let room = lh_domain::scene::SceneRoom {
        scene_id: GardenChannel::SCENE.0,
        channel_id: 1,
        channel_label: 0,
        garden_owner: Some(player_id),
    };
    let mode = Mode {
        catalog: Some(catalog),
        ..Mode::default()
    };

    // Force genuine RecvError::Lagged on BOTH peer_events AND social channels.
    for i in 0..8_u32 {
        let _ = events_tx.send(super::super::world::SceneEvent {
            origin: 999,
            room,
            message: cmd::PLAYER_SCENE_SYNC_DATA_NOTICE,
            body: vec![i as u8],
            exclude_player: None,
        });
        hub.emit_for_test(1, Some(room), cmd::MP_TEAM_MEMBER_NOTICE);
    }
    assert!(matches!(
        events_rx.recv().await,
        Err(tokio::sync::broadcast::error::RecvError::Lagged(_))
    ));
    assert!(matches!(
        social_rx.recv().await,
        Err(tokio::sync::broadcast::error::RecvError::Lagged(_))
    ));
    hub.seed_party_for_test(player_id.0, 77, player_id.0);

    // Confirm lag recovery pushes BOTH room snapshot AND active party state.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client_stream = TcpStream::connect(addr).await.unwrap();
    let (server_stream, _) = listener.accept().await.unwrap();
    let mut server_framed = framed(server_stream).unwrap();
    let mut client_framed = framed(client_stream).unwrap();

    let mut seq = 10_u32;
    super::super::resync_after_lag(
        &mut server_framed,
        &store,
        &mode,
        &world,
        player_id,
        room,
        1,
        &mut seq,
        true,
    )
    .await
    .unwrap();
    drop(social_rx);

    let mut seen_scene = false;
    let mut seen_sync = false;
    let mut seen_party = false;
    for _ in 0..3 {
        let frame = tokio::time::timeout(std::time::Duration::from_secs(2), client_framed.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(frame.head.packet_id, 0);
        match frame.msg_id() {
            cmd::SCENE_DATA_NOTICE => {
                let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
                assert_eq!(notice.status, OK);
                assert_eq!(notice.data.unwrap().scene_id, GardenChannel::SCENE.0);
                seen_scene = true;
            }
            cmd::SERVER_SCENE_SYNC_DATA_NOTICE => {
                let notice: pb::ServerSceneSyncDataNotice = frame.decode_message().unwrap();
                assert_eq!(notice.status, OK);
                seen_sync = true;
            }
            cmd::MP_TEAM_MEMBER_NOTICE => {
                let notice: pb::MpTeamMemberNotice = frame.decode_message().unwrap();
                assert_eq!(notice.status, OK);
                assert_eq!(notice.team_id, 77);
                assert_eq!(notice.members.unwrap().leader, player_id.0);
                seen_party = true;
            }
            other => panic!("unexpected resync frame {other:?}"),
        }
    }
    assert!(seen_scene && seen_sync && seen_party);
    assert!(seq >= 13);

    // Confirm party_resync_frames safely returns empty when no party is active (and never panics).
    let mut reply = super::super::Replies {
        packet: 0,
        seq: &mut seq,
    };
    assert!(
        hub.party_resync_frames(PlayerId(999), &mut reply)
            .is_empty()
    );

    drop(world);
    directory_task.abort();
    store.close().await;
}
