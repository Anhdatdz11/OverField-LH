//! Protocol oracle transcribed from the accepted CN 1.1.12.0 binary evidence.
//! Tuples below are explicit and independent of the synthetic boot client and server guards.

use super::{boot, credential, verified_catalog};
use crate::service::{Mode, run};
use lh_proto::pb;
use lh_store_sqlite::SqliteStore;
use prost::Message;
use std::{io, net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use tracing::instrument::WithSubscriber;

struct WarningWriter {
    output: mpsc::UnboundedSender<String>,
    bytes: Vec<u8>,
}

impl io::Write for WarningWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for WarningWriter {
    fn drop(&mut self) {
        let _ = self
            .output
            .send(String::from_utf8_lossy(&self.bytes).into_owned());
    }
}

struct Server {
    address: SocketAddr,
    stop: CancellationToken,
    task: JoinHandle<anyhow::Result<()>>,
    store: SqliteStore,
    warnings: mpsc::UnboundedReceiver<String>,
    _directory: tempfile::TempDir,
}

/// The garden's weather can change every minute, and a notice about it would shift the packet
/// numbers these tests expect.
struct StoppedClock;

impl lh_application::ports::Clock for StoppedClock {
    fn unix_millis(&self) -> i64 {
        1_798_430_400_000
    }
}

impl Server {
    async fn start() -> Self {
        Self::start_with_visitor(false).await
    }

    async fn start_with_visitor(visitor: bool) -> Self {
        // `tracing` caches per call site whether anyone listens. With only short-lived
        // subscribers, parallel tests can cache "nobody" and drop the warnings checked below.
        static KEEP_WARNINGS_ENABLED: std::sync::Once = std::sync::Once::new();
        KEEP_WARNINGS_ENABLED.call_once(|| {
            let _ = tracing::subscriber::set_global_default(
                tracing_subscriber::fmt()
                    .with_max_level(tracing::Level::WARN)
                    .with_writer(io::sink)
                    .finish(),
            );
        });
        let directory = tempfile::tempdir().unwrap();
        let catalog = verified_catalog(directory.path(), &[100_000_032]);
        let mut projections = boot::projections(false);
        projections.insert(
            "full_play_v1.scene_chairs".into(),
            serde_json::json!({
                "catalog_manifest_sha256":catalog.0.manifest_sha256(),
                "static_chairs":{},
                "furniture_chairs":{"31000":[0,2]}
            }),
        );
        let store = boot::seed(
            &directory.path().join("native-sequence.sqlite3"),
            &catalog,
            projections,
            false,
            false,
        )
        .await;
        let local_accounts = if visitor {
            vec![super::seed_visitor(&store, &catalog).await]
        } else {
            Vec::new()
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let stop = CancellationToken::new();
        let shared = store.shared();
        let shutdown = stop.clone();
        let (output, warnings) = mpsc::unbounded_channel();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_target(false)
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(move || WarningWriter {
                output: output.clone(),
                bytes: Vec::new(),
            })
            .finish();
        let task = tokio::spawn(
            async move {
                run(
                    listener,
                    &shared,
                    Mode {
                        catalog: Some(catalog),
                        credential: Some(credential()),
                        local_accounts,
                        host_clock: Some(std::sync::Arc::new(StoppedClock)),
                        ..Mode::default()
                    },
                    shutdown,
                )
                .await
            }
            .with_subscriber(subscriber),
        );
        Self {
            address,
            stop,
            task,
            store,
            warnings,
            _directory: directory,
        }
    }

    async fn connect(&self) -> TcpStream {
        TcpStream::connect(self.address).await.unwrap()
    }

    async fn closed(
        &mut self,
        socket: &mut TcpStream,
        stage: &str,
        (msg_id, packet, cs): (u32, u32, u32),
        reason: &str,
    ) {
        let mut byte = [0];
        match timeout(Duration::from_secs(5), socket.read(&mut byte))
            .await
            .unwrap()
        {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            _ => panic!("invalid request did not close the connection"),
        }
        let warning = timeout(Duration::from_secs(5), async {
            loop {
                let line = self
                    .warnings
                    .recv()
                    .await
                    .expect("session warning stream closed");
                if line.contains("session closed") {
                    break line;
                }
            }
        })
        .await
        .expect("missing session close warning");
        for field in [
            format!("stage=\"{stage}\""),
            format!("msg_id={msg_id}"),
            format!("packet_id={packet}"),
            format!("cs_seq_id={cs}"),
        ] {
            assert!(
                warning.split_whitespace().any(|entry| entry == field),
                "missing session close field {field}"
            );
        }
        assert!(
            warning.contains("peer=") && warning.contains(reason),
            "missing sanitized close reason or peer"
        );
        for secret in [
            "player_id",
            "PlayerId",
            "canonical-42",
            "synthetic-fixture-token",
            "synthetic-rejected-token",
            "sdk_uid",
            "login_token",
            "LH_LOGIN_TOKEN",
        ] {
            assert!(
                !warning.contains(secret),
                "session close diagnostic exposed a sensitive field"
            );
        }
    }

    async fn stop(self) {
        drop(self.finish().await);
    }

    async fn finish(self) -> tempfile::TempDir {
        self.stop.cancel();
        timeout(Duration::from_secs(5), self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        self.store.close().await;
        self._directory
    }
}

fn verification() -> pb::VerifyLoginTokenReq {
    pb::VerifyLoginTokenReq {
        sdk_uid: "canonical-42".into(),
        login_token: "synthetic-fixture-token".into(),
        ..Default::default()
    }
}

async fn write(
    socket: &mut TcpStream,
    (msg_id, packet_id, seq_id): (u32, u32, u32),
    body: impl Message,
) {
    let body = body.encode_to_vec();
    let head = pb::PacketHead {
        msg_id,
        packet_id,
        seq_id,
        body_len: body.len().try_into().unwrap(),
        ..Default::default()
    }
    .encode_to_vec();
    let size: u16 = head.len().try_into().unwrap();
    let mut bytes = Vec::from(size.to_be_bytes());
    bytes.extend(head);
    bytes.extend(body);
    socket.write_all(&bytes).await.unwrap();
}

async fn read(socket: &mut TcpStream) -> io::Result<(pb::PacketHead, Vec<u8>)> {
    timeout(Duration::from_secs(5), async {
        let mut prefix = [0; 2];
        socket.read_exact(&mut prefix).await?;
        let mut head = vec![0; usize::from(u16::from_be_bytes(prefix))];
        socket.read_exact(&mut head).await?;
        let head = pb::PacketHead::decode(head.as_slice())?;
        assert_eq!((head.flag, head.total_pack_count), (0, 0));
        assert!(head.body_len <= 49_152);
        let mut body = vec![0; head.body_len as usize];
        socket.read_exact(&mut body).await?;
        Ok((head, body))
    })
    .await
    .expect("timed out awaiting native-sequence reply")
}

async fn expect<M: Message + Default>(socket: &mut TcpStream, expected: (u32, u32, u32)) -> M {
    let (head, body) = read(socket)
        .await
        .unwrap_or_else(|error| panic!("reply {expected:?} missing: {error}"));
    assert_eq!((head.msg_id, head.packet_id, head.seq_id), expected);
    M::decode(body.as_slice()).unwrap()
}

async fn verify(socket: &mut TcpStream) {
    write(socket, (1001, 0, 0), verification()).await;
    let reply: pb::VerifyLoginTokenRsp = expect(socket, (1002, 0, 1)).await;
    assert_eq!((reply.status, reply.user_id), (1, 42));
}

async fn login(socket: &mut TcpStream) {
    verify(socket).await;
    write(socket, (1003, 2, 0), pb::PlayerLoginReq::default()).await;
    let reply: pb::PlayerLoginRsp = expect(socket, (1004, 2, 2)).await;
    assert_eq!((reply.status, reply.is_reconnect), (1, false));
}

async fn main_data(socket: &mut TcpStream, packet: u32) {
    write(socket, (1005, packet, 0), pb::PlayerMainDataReq {}).await;
    let data: pb::PlayerMainDataRsp = expect(socket, (1006, packet, 3)).await;
    assert_eq!(data.status, 1);
    let pack: pb::PackNotice = expect(socket, (1400, packet, 4)).await;
    assert_eq!(pack.status, 1);
    assert!(!pack.items.is_empty());
    let scene: pb::SceneDataNotice = expect(socket, (1016, packet, 5)).await;
    assert_eq!(scene.status, 1);
    assert_eq!(scene.data.unwrap().scene_id, 9999);
    let sync: pb::ServerSceneSyncDataNotice = expect(socket, (1208, packet, 6)).await;
    assert_eq!(sync.status, 1);
    let weather: pb::SceneWeatherChangeNotice = expect(socket, (1918, 0, 7)).await;
    assert_eq!(weather.status, 1);
    let pets: pb::PetWarehouseLimitNotice = expect(socket, (4538, packet, 8)).await;
    assert_eq!(pets.status, 1);
}

#[tokio::test]
async fn seeded_standard_profile_projects_identity_and_playable_avatar_on_first_login() {
    use lh_application::{
        ProvisionPlayer,
        canonical::seed_profile,
        handlers::character_and_equipment::CharacterEquipmentRepository,
        ports::{Repository, UnitOfWork},
    };
    use lh_types::{PlayerId, UidTier};

    let directory = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(directory.path(), &[]);
    let path = directory.path().join("fresh.sqlite3");
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let profile = seed_profile(
        &store,
        &catalog.0,
        &mut crate::fixture::FixtureRandom(5),
        ProvisionPlayer {
            account_type: 30114,
            sdk_uid: "fresh-playable".into(),
            player: PlayerId(91),
            name: "Fresh Explorer".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    store.close().await;
    crate::runtime::check_boot_with_catalog(&path, &catalog.0, profile.label(), directory.path())
        .await
        .unwrap();
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let shutdown = stop.clone();
    let shared = store.shared();
    let task = tokio::spawn(async move {
        run(
            listener,
            &shared,
            Mode {
                catalog: Some(catalog),
                credential: Some(
                    crate::service::Credential::new(
                        30114,
                        "fresh-playable".into(),
                        "synthetic-fixture-token",
                    )
                    .unwrap(),
                ),
                ..Mode::default()
            },
            shutdown,
        )
        .await
        .unwrap();
    });
    let mut client = TcpStream::connect(address).await.unwrap();
    write(
        &mut client,
        (1001, 0, 0),
        pb::VerifyLoginTokenReq {
            account_type: 30114,
            sdk_uid: "fresh-playable".into(),
            ..verification()
        },
    )
    .await;
    let verified: pb::VerifyLoginTokenRsp = expect(&mut client, (1002, 0, 1)).await;
    assert_eq!((verified.status, verified.user_id), (1, profile.id().0));
    write(&mut client, (1003, 2, 0), pb::PlayerLoginReq::default()).await;
    let login: pb::PlayerLoginRsp = expect(&mut client, (1004, 2, 2)).await;
    assert_eq!(login.player_name, profile.name());
    write(&mut client, (1005, 2, 0), pb::PlayerMainDataReq {}).await;
    let main: pb::PlayerMainDataRsp = expect(&mut client, (1006, 2, 3)).await;
    assert_eq!(main.status, 1);
    assert_eq!(main.player_name, profile.name());
    assert_eq!(main.player_id, profile.id().0);
    assert_eq!(main.player_label, profile.label().0);
    assert_ne!(main.player_label, 0);
    let lead = main.team.unwrap().char1;
    assert_eq!(lead, 101_001);
    let explorer = main
        .characters
        .iter()
        .find(|entry| entry.character_id == lead)
        .unwrap();
    assert_eq!(explorer.level, 1);
    assert_eq!(explorer.outfit_presets[0].hair, 4_011_012);
    assert_eq!(explorer.outfit_presets[0].clothes, 4_011_013);
    assert!(!explorer.character_skill_list.is_empty());
    assert_ne!(explorer.equipment_presets[0].weapon, 0);
    let _: pb::PackNotice = expect(&mut client, (1400, 2, 4)).await;
    let scene: pb::SceneDataNotice = expect(&mut client, (1016, 2, 5)).await;
    let scene = scene.data.unwrap();
    assert_eq!(scene.channel_label, profile.label().0);
    assert_eq!(scene.scene_garden_data.unwrap().garden_name, profile.name());
    let avatar = &scene.players[0];
    assert_eq!(
        (avatar.player_id, avatar.player_name.as_str()),
        (profile.id().0, profile.name())
    );
    assert_eq!(
        avatar
            .team
            .as_ref()
            .unwrap()
            .char1
            .as_ref()
            .unwrap()
            .char_id,
        lead
    );
    let sync: pb::ServerSceneSyncDataNotice = expect(&mut client, (1208, 2, 6)).await;
    assert_eq!(sync.data[0].player_id, profile.id().0);
    drop(client);
    stop.cancel();
    task.await.unwrap();

    let catalog = lh_catalog::Catalog::load(
        &directory.path().join("catalog"),
        store.catalog_pin().await.unwrap().as_str(),
        "m0_synthetic",
    )
    .unwrap();
    for bad_team in [&[][..], &[777_777][..]] {
        let mut tx = store.begin().await.unwrap();
        tx.save_active_team(profile.id(), bad_team).await.unwrap();
        tx.commit().await.unwrap();
        store.checkpoint_for_publication().await.unwrap();
        assert!(
            crate::runtime::check_boot_with_catalog(
                &path,
                &catalog,
                profile.label(),
                directory.path()
            )
            .await
            .is_err(),
            "invalid active team passed check-boot: {bad_team:?}"
        );
    }
    store.close().await;
}

#[tokio::test]
async fn native_fresh_login_reuses_packet_two_and_ping_keeps_packet_two() {
    let server = Server::start().await;
    let mut socket = server.connect().await;
    login(&mut socket).await;
    main_data(&mut socket, 2).await;

    write(
        &mut socket,
        (1007, 2, 0),
        pb::PlayerPingReq { client_time_ms: 1 },
    )
    .await;
    let ping: pb::PlayerPingRsp = expect(&mut socket, (1008, 2, 9)).await;
    assert_eq!((ping.status, ping.client_time_ms), (1, 1));

    write(
        &mut socket,
        (1201, 3, 2),
        pb::ChangeSceneChannelReq {
            scene_id: 9999,
            ..Default::default()
        },
    )
    .await;
    let enter: pb::ChangeSceneChannelRsp = expect(&mut socket, (1202, 3, 10)).await;
    assert_eq!(enter.status, 1);
    let scene: pb::SceneDataNotice = expect(&mut socket, (1016, 3, 11)).await;
    assert_eq!(scene.status, 1);
    let _: pb::ServerSceneSyncDataNotice = expect(&mut socket, (1208, 3, 12)).await;
    let _: pb::SceneWeatherChangeNotice = expect(&mut socket, (1918, 0, 13)).await;

    write(
        &mut socket,
        (2303, 4, 3),
        pb::GenericGameBReq {
            generic_msg_id: 6,
            ..Default::default()
        },
    )
    .await;
    let query: pb::GenericGameBRsp = expect(&mut socket, (2304, 4, 14)).await;
    assert_eq!((query.status, query.generic_msg_id), (1, 6));
    write(&mut socket, (1443, 5, 0), pb::GachaListReq {}).await;
    let gacha: pb::GachaListRsp = expect(&mut socket, (1444, 5, 15)).await;
    assert_eq!(gacha.status, 1);
    server.stop().await;
}

#[tokio::test]
async fn native_main_data_accepts_packet_three_after_second_reset() {
    let server = Server::start().await;
    let mut socket = server.connect().await;
    login(&mut socket).await;
    // Packet three is the conditional boundary case. The fixture leaves out
    // the intervening send rather than inventing an additional boot message.
    main_data(&mut socket, 3).await;
    server.stop().await;
}

#[tokio::test]
async fn scene_9999_archive_read_and_write_use_verified_wire_pairs() {
    use lh_application::handlers::world_and_scene::SceneReader;
    let server = Server::start().await;
    let mut socket = server.connect().await;
    login(&mut socket).await;
    main_data(&mut socket, 2).await;
    let key = "fixture.settings.camera";
    write(
        &mut socket,
        (1213, 3, 2),
        pb::GetArchiveInfoReq { key: key.into() },
    )
    .await;
    let empty: pb::GetArchiveInfoRsp = expect(&mut socket, (1214, 3, 9)).await;
    assert_eq!(
        (empty.status, empty.key.as_str(), empty.value.as_str()),
        (1, key, "")
    );
    write(
        &mut socket,
        (1211, 4, 3),
        pb::SetArchiveInfoReq {
            key: key.into(),
            value: "follow".into(),
        },
    )
    .await;
    let saved: pb::SetArchiveInfoRsp = expect(&mut socket, (1212, 4, 10)).await;
    assert_eq!(
        (saved.status, saved.key.as_str(), saved.value.as_str()),
        (1, key, "follow")
    );
    // A replay using the old packet ID cannot replace the committed value.
    write(
        &mut socket,
        (1211, 4, 3),
        pb::SetArchiveInfoReq {
            key: key.into(),
            value: "not-applied".into(),
        },
    )
    .await;
    let conflict: pb::SetArchiveInfoRsp = expect(&mut socket, (1212, 4, 11)).await;
    assert_eq!(conflict.status, pb::StatusCode::BadReq as i32);
    // The boundary is UTF-8 bytes and the frame is below the transport cap.
    write(
        &mut socket,
        (1211, 5, 4),
        pb::SetArchiveInfoReq {
            key: key.into(),
            value: "Ã©".repeat(8193),
        },
    )
    .await;
    let oversized: pb::SetArchiveInfoRsp = expect(&mut socket, (1212, 5, 12)).await;
    assert_eq!(oversized.status, pb::StatusCode::BadReq as i32);
    assert!(oversized.key.is_empty() && oversized.value.is_empty());
    write(
        &mut socket,
        (1211, 6, 5),
        pb::SetArchiveInfoReq {
            key: String::new(),
            value: "rejected".into(),
        },
    )
    .await;
    let empty_key: pb::SetArchiveInfoRsp = expect(&mut socket, (1212, 6, 13)).await;
    assert_eq!(empty_key.status, pb::StatusCode::BadReq as i32);
    write(
        &mut socket,
        (1213, 7, 6),
        pb::GetArchiveInfoReq {
            key: "Ã©".repeat(65),
        },
    )
    .await;
    let oversized: pb::GetArchiveInfoRsp = expect(&mut socket, (1214, 7, 14)).await;
    assert_eq!(oversized.status, pb::StatusCode::BadReq as i32);
    let directory = server.finish().await;
    let reopened = SqliteStore::open(&directory.path().join("native-sequence.sqlite3"), 1)
        .await
        .unwrap();
    assert_eq!(
        reopened
            .archive_value(lh_types::PlayerId(42), key)
            .await
            .unwrap()
            .as_deref(),
        Some("follow")
    );
    assert!(
        reopened
            .archive_value(lh_types::PlayerId(43), key)
            .await
            .unwrap()
            .is_none()
    );
    reopened.close().await;
}

#[tokio::test]
async fn native_verify_rejects_nonzero_counters_and_keeps_bad_credentials_unauthenticated() {
    let mut server = Server::start().await;
    for (packet, cs) in [(1, 0), (0, 1)] {
        let mut socket = server.connect().await;
        write(&mut socket, (1001, packet, cs), verification()).await;
        server
            .closed(
                &mut socket,
                "Connected",
                (1001, packet, cs),
                "invalid VerifyLoginTokenReq counters",
            )
            .await;
    }

    let mut socket = server.connect().await;
    let mut credential = verification();
    credential.login_token = "synthetic-rejected-token".into();
    write(&mut socket, (1001, 0, 0), credential).await;
    let reply: pb::VerifyLoginTokenRsp = expect(&mut socket, (1002, 0, 1)).await;
    assert_eq!(
        (reply.status, reply.user_id),
        (pb::StatusCode::InvalidToken as i32, 0)
    );
    write(&mut socket, (1003, 2, 0), pb::PlayerLoginReq::default()).await;
    server
        .closed(
            &mut socket,
            "Connected",
            (1003, 2, 0),
            "verify must precede login",
        )
        .await;
    server.stop().await;
}

#[tokio::test]
async fn native_login_rejects_wrong_counters_and_reconnect_with_sanitized_diagnostics() {
    let mut server = Server::start().await;
    for (packet, cs) in [(1, 1), (2, 1), (1, 2), (3, 0), (0, 0)] {
        let mut socket = server.connect().await;
        verify(&mut socket).await;
        write(
            &mut socket,
            (1003, packet, cs),
            pb::PlayerLoginReq::default(),
        )
        .await;
        server
            .closed(
                &mut socket,
                "Verified",
                (1003, packet, cs),
                "invalid fresh PlayerLoginReq counters",
            )
            .await;
    }
    for packet in [2, 38] {
        let mut socket = server.connect().await;
        verify(&mut socket).await;
        write(
            &mut socket,
            (1003, packet, 0),
            pb::PlayerLoginReq {
                is_reconnect: true,
                ..Default::default()
            },
        )
        .await;
        let reply: pb::PlayerLoginRsp = expect(&mut socket, (1004, packet, 2)).await;
        assert_eq!(reply.status, pb::StatusCode::Fail as i32);
        assert!(reply.is_reconnect && !reply.reconnect_success);
    }

    let mut socket = server.connect().await;
    write(&mut socket, (1003, 2, 0), pb::PlayerLoginReq::default()).await;
    server
        .closed(
            &mut socket,
            "Connected",
            (1003, 2, 0),
            "verify must precede login",
        )
        .await;
    server.stop().await;
}

#[tokio::test]
async fn native_stage_guards_reject_duplicate_verify_login_and_main_data() {
    let mut server = Server::start().await;

    let mut socket = server.connect().await;
    verify(&mut socket).await;
    write(&mut socket, (1001, 0, 0), verification()).await;
    server
        .closed(
            &mut socket,
            "Verified",
            (1001, 0, 0),
            "verify is only valid on a fresh session",
        )
        .await;

    for active in [false, true] {
        let mut socket = server.connect().await;
        login(&mut socket).await;
        if active {
            main_data(&mut socket, 2).await;
        }
        write(&mut socket, (1003, 2, 0), pb::PlayerLoginReq::default()).await;
        server
            .closed(
                &mut socket,
                if active { "Active" } else { "LoggedIn" },
                (1003, 2, 0),
                "verify must precede login",
            )
            .await;
    }

    let mut socket = server.connect().await;
    login(&mut socket).await;
    main_data(&mut socket, 2).await;
    write(&mut socket, (1005, 2, 0), pb::PlayerMainDataReq {}).await;
    server
        .closed(
            &mut socket,
            "Active",
            (1005, 2, 0),
            "login must precede main data",
        )
        .await;
    server.stop().await;
}

#[tokio::test]
async fn native_main_data_rejects_stale_packet_id_and_nonzero_cs_sequence() {
    let mut server = Server::start().await;
    for (packet, cs) in [(0, 0), (1, 0), (2, 1), (3, 2)] {
        let mut socket = server.connect().await;
        login(&mut socket).await;
        write(&mut socket, (1005, packet, cs), pb::PlayerMainDataReq {}).await;
        server
            .closed(
                &mut socket,
                "LoggedIn",
                (1005, packet, cs),
                "invalid PlayerMainDataReq counters",
            )
            .await;
    }
    server.stop().await;
}

async fn recorder(socket: &mut TcpStream, packet: u32, cs: u32) {
    write(
        socket,
        (1203, packet, cs),
        pb::PlayerSceneRecordReq {
            data: Some(pb::PlayerRecorderData {
                char_recorder_data_lst: vec![pb::CharacterRecorderData {
                    char_id: 101,
                    pos: Some(pb::Vector3 {
                        x: 125,
                        y: 250,
                        z: -375,
                        decimal_places: 2,
                    }),
                    rot: Some(pb::Vector3 {
                        y: 900,
                        decimal_places: 1,
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ping: 23,
                ..Default::default()
            }),
        },
    )
    .await;
}

#[tokio::test]
async fn batch1_scene_recorder_is_peer_only_and_position_survives_reopen() {
    use lh_application::handlers::world_and_scene::SceneReader;
    let mut server = Server::start_with_visitor(true).await;
    let mut sender = server.connect().await;
    login(&mut sender).await;
    main_data(&mut sender, 2).await;
    // The scene is sent before the player is listed in the room. The ping is answered only after
    // that, so the visitor's first snapshot must already show the owner.
    write(
        &mut sender,
        (1007, 2, 0),
        pb::PlayerPingReq { client_time_ms: 33 },
    )
    .await;
    let ready: pb::PlayerPingRsp = expect(&mut sender, (1008, 2, 9)).await;
    assert_eq!(ready.client_time_ms, 33);
    let visitor = super::visit_owner(server.address).await;
    let mut peer = visitor.socket.into_inner();
    let entered: pb::ServerSceneSyncDataNotice = expect(&mut sender, (1208, 0, 10)).await;
    assert_eq!(entered.data[0].player_id, 91);

    recorder(&mut sender, 3, 0).await;
    let ack: pb::PlayerSceneRecordRsp = expect(&mut sender, (1204, 3, 11)).await;
    assert_eq!(ack.status, 1);
    let notice: pb::PlayerSceneSyncDataNotice = expect(&mut peer, (1206, 0, 13)).await;
    assert_eq!(
        (
            notice.status,
            notice.data[0].player_id,
            notice.data[0].data[0].ping
        ),
        (1, 42, 23)
    );
    assert_eq!(
        notice.data[0].data[0].char_recorder_data_lst[0]
            .pos
            .unwrap()
            .x,
        125
    );
    for (packet, cs, sc) in [(3, 0, 12), (4, 1, 13)] {
        recorder(&mut sender, packet, cs).await;
        let rejected: pb::PlayerSceneRecordRsp = expect(&mut sender, (1204, packet, sc)).await;
        assert_eq!(rejected.status, pb::StatusCode::BadReq as i32);
    }
    write(
        &mut sender,
        (1007, 4, 0),
        pb::PlayerPingReq { client_time_ms: 34 },
    )
    .await;
    let ping: pb::PlayerPingRsp = expect(&mut sender, (1008, 4, 14)).await;
    assert_eq!(ping.client_time_ms, 34);
    write(
        &mut peer,
        (1206, 4, 0),
        pb::PlayerSceneSyncDataNotice::default(),
    )
    .await;
    server
        .closed(
            &mut peer,
            "Active",
            (1206, 4, 0),
            "1206 is a server-to-client scene notice",
        )
        .await;

    let directory = server.finish().await;
    let reopened = SqliteStore::open(&directory.path().join("native-sequence.sqlite3"), 1)
        .await
        .unwrap();
    let pose = reopened
        .scene_pose(lh_types::PlayerId(42), 9999)
        .await
        .unwrap();
    assert_eq!(pose.position(), Some([1.25, 2.50, -3.75]));
    assert_eq!(pose.yaw(), Some(90.));
    reopened.check_integrity().await.unwrap();
    reopened.close().await;
}

async fn resume(
    socket: &mut TcpStream,
    packet: u32,
    cs: u32,
) -> (pb::PacketHead, pb::PlayerLoginRsp) {
    write(
        socket,
        (1003, packet, cs),
        pb::PlayerLoginReq {
            is_reconnect: true,
            ..Default::default()
        },
    )
    .await;
    let (head, body) = read(socket).await.unwrap();
    assert_eq!((head.msg_id, head.packet_id), (1004, packet));
    (head, pb::PlayerLoginRsp::decode(body.as_slice()).unwrap())
}

#[tokio::test]
async fn batch1_resume_uses_authenticated_prior_counters_and_offline_revokes_the_ticket() {
    let server = Server::start().await;
    let mut original = server.connect().await;
    login(&mut original).await;
    main_data(&mut original, 2).await;
    write(
        &mut original,
        (1213, 3, 2),
        pb::GetArchiveInfoReq {
            key: "camera".into(),
        },
    )
    .await;
    let _: pb::GetArchiveInfoRsp = expect(&mut original, (1214, 3, 9)).await;
    original.shutdown().await.unwrap();
    let mut byte = [0];
    assert_eq!(
        timeout(Duration::from_secs(5), original.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    drop(original);

    let mut unauthorized = server.connect().await;
    let (_, denied) = resume(&mut unauthorized, 4, 0).await;
    assert_eq!(denied.status, pb::StatusCode::AccountUnauth as i32);
    assert!(!denied.reconnect_success);

    let mut resumed = server.connect().await;
    verify(&mut resumed).await;
    let (_, wrong) = resume(&mut resumed, 5, 0).await;
    assert_eq!(wrong.status, pb::StatusCode::Fail as i32);
    let (_, wrong) = resume(&mut resumed, 4, 2).await;
    assert_eq!(wrong.status, pb::StatusCode::BadReq as i32);
    let (head, restored) = resume(&mut resumed, 4, 0).await;
    assert_eq!(restored.status, 1);
    assert!(restored.is_reconnect && restored.reconnect_success);
    assert_eq!(
        (head.seq_id, restored.client_seq_id, restored.server_seq_id),
        (10, 2, 9)
    );
    assert_eq!(restored.scene_id, 9999);

    let mut duplicate = server.connect().await;
    verify(&mut duplicate).await;
    let (_, denied) = resume(&mut duplicate, 4, 0).await;
    assert!(!denied.reconnect_success);

    write(&mut resumed, (1009, 5, 0), pb::PlayerOfflineReq {}).await;
    let reply: pb::PlayerOfflineRsp = expect(&mut resumed, (1010, 5, 11)).await;
    assert_eq!(
        (reply.status, reply.reason),
        (1, pb::PlayerOfflineReason::Logout as i32)
    );
    assert_eq!(
        timeout(Duration::from_secs(5), resumed.read(&mut byte))
            .await
            .unwrap()
            .unwrap(),
        0
    );
    let mut after_logout = server.connect().await;
    verify(&mut after_logout).await;
    let (_, denied) = resume(&mut after_logout, 6, 0).await;
    assert!(!denied.reconnect_success);
    server.stop().await;
}

#[tokio::test]
async fn batch1_validates_seat_indexes_and_rehydrates_scene_entity_on_local_travel() {
    let server = Server::start().await;
    let mut socket = server.connect().await;
    login(&mut socket).await;
    main_data(&mut socket, 2).await;
    for (index, seat, sit, code) in [(3, 1, true, 12), (4, 2, true, 1), (5, 2, false, 1)] {
        write(
            &mut socket,
            (1801, index, 0),
            pb::SceneSitChairReq {
                chair_id: 1,
                seat_id: seat,
                is_sit: sit,
            },
        )
        .await;
        let answer: pb::SceneSitChairRsp = expect(&mut socket, (1802, index, index + 6)).await;
        assert_eq!((answer.status, answer.seat_id), (code, seat));
    }
    write(
        &mut socket,
        (2625, 6, 2),
        pb::GardenPlaceCharacterReq {
            character_id: 101,
            furniture_id: 1,
            seat_id: 2,
            is_remove: false,
        },
    )
    .await;
    let place: pb::GardenPlaceCharacterRsp = expect(&mut socket, (2626, 6, 12)).await;
    assert_eq!(place.status, 1);
    let placement: pb::GardenPlaceCharacterNotice = expect(&mut socket, (2628, 6, 13)).await;
    assert_eq!(placement.character.unwrap().seat_id, 2);

    write(
        &mut socket,
        (1201, 7, 3),
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    let moved: pb::ChangeSceneChannelRsp = expect(&mut socket, (1202, 7, 14)).await;
    assert_eq!((moved.status, moved.scene_id, moved.channel_id), (1, 1, 1));
    let data: pb::SceneDataNotice = expect(&mut socket, (1016, 7, 15)).await;
    let scene = data.data.unwrap();
    assert_eq!(
        scene.players[0]
            .team
            .as_ref()
            .unwrap()
            .char1
            .as_ref()
            .unwrap()
            .char_id,
        101
    );
    let _: pb::ServerSceneSyncDataNotice = expect(&mut socket, (1208, 7, 16)).await;
    write(
        &mut socket,
        (2315, 8, 4),
        pb::TransmitSceneReq { friend_id: 42 },
    )
    .await;
    let teleported: pb::TransmitSceneRsp = expect(&mut socket, (2316, 8, 17)).await;
    assert_eq!((teleported.status, teleported.scene_id), (1, 1));
    let _: pb::SceneDataNotice = expect(&mut socket, (1016, 8, 18)).await;
    let _: pb::ServerSceneSyncDataNotice = expect(&mut socket, (1208, 8, 19)).await;
    write(
        &mut socket,
        (2511, 9, 5),
        pb::SceneTransmitReq { player_id: 42 },
    )
    .await;
    let teleported: pb::SceneTransmitRsp = expect(&mut socket, (2512, 9, 20)).await;
    assert_eq!((teleported.status, teleported.scene_id), (1, 1));
    let _: pb::SceneDataNotice = expect(&mut socket, (1016, 9, 21)).await;
    let _: pb::ServerSceneSyncDataNotice = expect(&mut socket, (1208, 9, 22)).await;
    write(
        &mut socket,
        (1977, 10, 0),
        pb::MultipleActionAcceptReq::default(),
    )
    .await;
    let rejected: pb::MultipleActionAcceptRsp = expect(&mut socket, (1978, 10, 23)).await;
    assert_eq!(rejected.status, pb::StatusCode::Fail as i32);
    write(
        &mut socket,
        (1007, 10, 0),
        pb::PlayerPingReq {
            client_time_ms: 111,
        },
    )
    .await;
    let ping: pb::PlayerPingRsp = expect(&mut socket, (1008, 10, 24)).await;
    assert_eq!(ping.client_time_ms, 111);
    server.stop().await;
}
