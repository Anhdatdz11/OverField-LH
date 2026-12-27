use super::*;
use lh_application::ports::{Repository, UnitOfWork};
use lh_domain::world_clock::HostCivilTime;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

const START: i64 = 1_900_000_000_000;

struct WallClock(AtomicI64);

impl Clock for WallClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

struct Server {
    _dir: tempfile::TempDir,
    store: SqliteStore,
    address: std::net::SocketAddr,
    clock: Arc<WallClock>,
    shutdown: CancellationToken,
    task: tokio::task::JoinHandle<Result<()>>,
}

impl Server {
    async fn start() -> Self {
        let (dir, store) = setup().await;
        let clock = Arc::new(WallClock(AtomicI64::new(START)));
        let mode = Mode {
            catalog: Some(verified_catalog(dir.path(), &[])),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        let pool = store.shared();
        let task = tokio::spawn(async move { run(listener, &pool, mode, token).await });
        Self {
            _dir: dir,
            store,
            address,
            clock,
            shutdown,
            task,
        }
    }

    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap().unwrap();
        self.store.close().await;
    }
}

async fn ping(client: &mut Client) -> pb::PlayerPingRsp {
    client
        .rpc(
            cmd::PLAYER_PING_REQ,
            cmd::PLAYER_PING_RSP,
            pb::PlayerPingReq::default(),
        )
        .await
}

#[tokio::test]
async fn traffic_does_not_postpone_weather() {
    let server = Server::start().await;
    let (mut client, _, _, _, scene) = boot_client(server.address).await;
    let next = (1..=60)
        .map(|i| START + i * 60_000)
        .find(|&ms| {
            HostCivilTime::from_unix_millis(ms, HostCivilTime::CN_OFFSET_SECS)
                .current_weather_type()
                != scene.weather_type
        })
        .unwrap();
    server.clock.0.store(next, Ordering::SeqCst);
    let weather = timeout(Duration::from_millis(1800), async {
        loop {
            let (packet, seq) = client.counters.next(cmd::PLAYER_PING_REQ);
            client
                .socket
                .send(Frame::message(
                    cmd::PLAYER_PING_REQ,
                    packet,
                    seq,
                    &pb::PlayerPingReq::default(),
                ))
                .await
                .unwrap();
            let frame = client.next().await;
            if frame.msg_id() == cmd::SCENE_WEATHER_CHANGE_NOTICE {
                break frame
                    .decode_message::<pb::SceneWeatherChangeNotice>()
                    .unwrap();
            }
            assert_eq!(frame.msg_id(), cmd::PLAYER_PING_RSP);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("weather starved by pings");
    assert_ne!(weather.weather_type, scene.weather_type);
    server.stop().await;
}

#[tokio::test]
async fn second_login_kicks_old_socket_before_publishing_one_actor() {
    let server = Server::start().await;
    let (mut old, ..) = boot_client(server.address).await;
    let (mut new, _, _, _, scene) = boot_client(server.address).await;
    let kick = timeout(Duration::from_secs(1), old.next())
        .await
        .expect("old session still live");
    assert_eq!(kick.msg_id(), cmd::PLAYER_OFFLINE_RSP);
    assert_eq!(
        kick.decode_message::<pb::PlayerOfflineRsp>()
            .unwrap()
            .reason,
        pb::PlayerOfflineReason::AnotherLogin as i32
    );
    assert!(
        timeout(Duration::from_secs(1), old.socket.next())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        scene.players.iter().filter(|p| p.player_id == 42).count(),
        1
    );
    assert_eq!(ping(&mut new).await.status, OK);
    server.stop().await;
}

#[tokio::test]
async fn pings_do_not_wait_for_a_writer_or_advance_the_checkpoint() {
    let server = Server::start().await;
    let (mut client, ..) = boot_client(server.address).await;
    let mut writer = server.store.begin().await.unwrap();
    timeout(Duration::from_secs(1), async {
        for offset in 1..=8 {
            server
                .clock
                .0
                .store(START + offset * 1000, Ordering::SeqCst);
            assert_eq!(
                ping(&mut client).await.server_time_ms,
                START + offset * 1000
            );
        }
    })
    .await
    .expect("a heartbeat tried to acquire the SQLite write lock");
    assert_eq!(
        writer
            .timeline_checkpoint(PlayerId(42), START, false)
            .await
            .unwrap()
            .0,
        START
    );
    writer.rollback().await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn idle_watchdog_resets_on_ping_then_closes() {
    let server = Server::start().await;
    let (mut client, ..) = boot_client(server.address).await;
    // Login still touches the database after its last frame. Wait for it, or the clock jump
    // below would expire those database waits instead of testing the idle timer.
    assert_eq!(ping(&mut client).await.status, OK);
    for _ in 0..2 {
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(50)).await;
        tokio::time::resume();
        assert_eq!(ping(&mut client).await.status, OK);
    }
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(91)).await;
    tokio::time::resume();
    timeout(Duration::from_secs(5), async {
        while let Some(frame) = client.socket.next().await {
            assert_eq!(frame.unwrap().msg_id(), cmd::PLAYER_OFFLINE_RSP);
        }
    })
    .await
    .expect("idle connection still open");
    server.stop().await;
}

#[tokio::test]
async fn ordinary_account_cannot_broadcast_to_all_sessions() {
    let server = Server::start().await;
    let (mut client, ..) = boot_client(server.address).await;
    let response: pb::SendChatMsgRsp = client
        .rpc(
            cmd::SEND_CHAT_MSG_REQ,
            cmd::SEND_CHAT_MSG_RSP,
            pb::SendChatMsgReq {
                r#type: 7,
                text: "broadcast".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(response.status, pb::StatusCode::Fail as i32);
    assert_eq!(ping(&mut client).await.status, OK);
    server.stop().await;
}
