use super::*;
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
