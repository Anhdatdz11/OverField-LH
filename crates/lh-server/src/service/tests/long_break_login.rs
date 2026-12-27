//! `ReturnLastSceneDuration`: a login after a long break starts on the Rota plaza.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::reward_and_progress_fixes::load_cn_catalog;
use super::*;
use lh_application::{
    handlers::progression::{ProgressionRepository, QuestRow},
    newcomer::starts_at_plaza_tx,
    ports::{Clock, Repository, UnitOfWork},
};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

const PLAYER: PlayerId = PlayerId(42);
const CHANNEL_QUEST: u32 = 100_025;
const START: i64 = 1_798_000_000_000;
const LIMIT: i64 = 600_000;
const PLAZA: (u32, u32, u32) = (9999, 1, 1);
const FIELD: (u32, u32, u32) = (1, 1, 1);

struct TestClock(AtomicI64);

impl Clock for TestClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

fn catalog(dir: &std::path::Path) -> VerifiedCatalog {
    let born =
        |x: f64| json!([{"Position": {"x": x, "y": 1.0, "z": 2.0}, "Rotation": {"y": 90.0}}]);
    build_exploration_test_catalog(
        dir,
        "long_break",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "ReturnLastSceneDuration", "values": ["600"]},
                    {"key": "ChannelQuestUnlock", "values": [CHANNEL_QUEST.to_string()]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Home", "new_scene_type": 2},
                    {"i_d": 1, "scene_name": "Field", "new_scene_type": 1}
                ]}}),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [{"ID": 9999, "Born": born(24.0)}, {"ID": 1, "Born": born(6.0)}]}),
            ),
        ],
    )
}

fn place(scene: &pb::SceneData) -> (u32, u32, u32) {
    (scene.scene_id, scene.channel_id, scene.channel_label)
}

fn position(scene: &pb::SceneData) -> i32 {
    let team = scene.players[0].team.as_ref().unwrap();
    team.char1.as_ref().unwrap().pos.as_ref().unwrap().x
}

async fn go(client: &mut Client, scene_id: u32) -> pb::SceneData {
    let moved: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(moved.status, OK);
    loop {
        let frame = client.next().await;
        if frame.msg_id() == cmd::SCENE_DATA_NOTICE {
            let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
            client.drain().await;
            return notice.data.unwrap();
        }
    }
}

/// Closes the game and waits until the server has saved the end of the session. The clock moves
/// first, because the login itself may already have written the current time.
async fn leave(client: Client, store: &SqliteStore, clock: &TestClock) -> i64 {
    let now = clock.0.fetch_add(1, Ordering::SeqCst) + 1;
    drop(client);
    for _ in 0..200 {
        if store.last_seen_ms(PLAYER).await.unwrap() == Some(now) {
            return now;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the end of the session was not saved");
}

#[tokio::test]
async fn a_login_after_ten_minutes_starts_on_the_plaza() {
    let (dir, store) = setup_batch4_5().await;
    let clock = Arc::new(TestClock(AtomicI64::new(START)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            catalog: Some(catalog(dir.path())),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    // The first login ever has no break before it.
    let (mut client, _, _, _, scene) = boot_client(address).await;
    assert_ne!(place(&scene), PLAZA);
    client.drain().await;
    assert_eq!(place(&go(&mut client, 1).await), FIELD);

    // Pings alone never write the timeline, so the break counts from the end of the session.
    clock.0.store(START + 3 * LIMIT, Ordering::SeqCst);
    let left = leave(client, &store, &clock).await;

    // Exactly ten minutes still returns to the last place.
    clock.0.store(left + LIMIT, Ordering::SeqCst);
    let (client, login, main, _, scene) = boot_client(address).await;
    assert_eq!((login.scene_id, main.scene_id), (1, 1));
    assert_eq!(place(&scene), FIELD);
    let left = leave(client, &store, &clock).await;

    clock.0.store(left + LIMIT + 1, Ordering::SeqCst);
    let (mut client, login, main, _, scene) = boot_client(address).await;
    assert_eq!((login.scene_id, login.channel_id), (9999, 1));
    assert_eq!((main.scene_id, main.channel_id, main.channel_label), PLAZA);
    assert_eq!(place(&scene), PLAZA);
    assert_eq!(position(&scene), 2400);
    client.drain().await;

    // The plaza is a normal place to leave from, and the own channel is still there.
    let home = go(&mut client, 9999).await;
    assert!(home.channel_id >= lh_domain::GardenChannel::GARDEN_MIN);
    let left = leave(client, &store, &clock).await;

    // The own garden is a last place like any other.
    clock.0.store(left + LIMIT + 1, Ordering::SeqCst);
    let (client, _, _, _, scene) = boot_client(address).await;
    assert_eq!(place(&scene), PLAZA);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn a_new_account_stays_until_it_can_switch_channels() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = catalog(dir.path());
    let mut tx = store.begin().await.unwrap();
    let check = async |tx: &mut _, away, is_new| {
        starts_at_plaza_tx(tx, &catalog.0, PLAYER, away, is_new)
            .await
            .unwrap()
    };
    assert!(!check(&mut tx, LIMIT + 1, true).await);
    assert!(check(&mut tx, LIMIT + 1, false).await);
    // A clock that went backwards is no break.
    assert!(!check(&mut tx, -LIMIT, false).await);
    let quest = QuestRow {
        quest_id: CHANNEL_QUEST,
        quest_type: 1,
        status: 3,
        complete_count: 1,
        bonus_times: 0,
        activity_id: 0,
        conditions: Vec::new(),
    };
    tx.upsert_quest(PLAYER, &quest).await.unwrap();
    assert!(check(&mut tx, LIMIT + 1, true).await);
    assert!(!check(&mut tx, LIMIT, true).await);
    tx.rollback().await.unwrap();
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn the_game_data_sets_ten_minutes_and_the_plaza_point() {
    let catalog = load_cn_catalog();
    let value = |key| catalog.0.global_config_u32(key);
    assert_eq!(value("ReturnLastSceneDuration"), Some(600));
    assert_eq!(value("ChannelQuestUnlock"), Some(CHANNEL_QUEST));
    let ([x, _, z], _) = catalog.0.public_scene_spawn(9999).unwrap();
    assert!((x - 24.15).abs() < 0.01 && (z - 9.6).abs() < 0.01);
}
