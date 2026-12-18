use super::{batch4_5::build_exploration_test_catalog, *};
use crate::m1::pack_measurement::UNLOCK_IDS;
use lh_application::{
    handlers::{gacha::GachaReader, progression::ProgressionRepository},
    onboarding::{
        BlankSlotSpec, EFFECT_OPEN_SPACE, EFFECT_TUTORIAL_GACHA_SHI, ORIGIN_NEW_DAY0,
        ORIGIN_V2_RECOVERED, PHASE_COMPLETED, PHASE_GUIDE_SPACE, provision_blank_slot,
    },
    ports::{OsUidRandom, Repository, UnitOfWork},
};
use lh_domain::progression::QUEST_STATUS_FINISH;
use prost::Message;
use serde_json::json;
use tokio::time::Duration;

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

async fn drain_notices(client: &mut Client) -> Vec<Frame> {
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

async fn boot_account(
    address: std::net::SocketAddr,
    account_type: u32,
    sdk_uid: &str,
    login_token: &str,
) -> (
    Client,
    u32,
    pb::PlayerLoginRsp,
    pb::PlayerMainDataRsp,
    Vec<pb::PackNotice>,
    pb::SceneData,
) {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                account_type,
                sdk_uid: sdk_uid.to_owned(),
                login_token: login_token.to_owned(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verified.status, OK);
    assert!(verified.user_id > 0);
    assert!(verified.is_server_open);
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(login.status, OK);
    let data: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!(data.status, OK);
    let (packs, scene) = client.boot_notices().await;
    let _ = drain_notices(&mut client).await;
    (client, verified.user_id, login, data, packs, scene)
}

async fn send_collecting<R: Message + Default>(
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
            notices.extend(drain_notices(client).await);
            return (frame.decode_message().unwrap(), notices);
        }
        notices.push(frame);
    }
}

fn synthetic_onboarding_catalog(dir: &std::path::Path, name: &str) -> VerifiedCatalog {
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101001"]},
                {"key": "Player_Initial_Scenario_ID", "values": ["100"]},
                {"key": "InitialReward", "values": ["600"]},
                {"key": "InitialQuest", "values": ["100011"]},
                {"key": "Player_Energy_Max_Count", "values": ["240"]},
                {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                {"key": "Player_BattleBag_Max_Count", "values": ["30"]},
                {"key": "Player_Level_Max", "values": ["50"]},
                {"key": "Gacha_Newbie_Banner", "values": ["2000"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [
                {"i_d": 100, "scene_name": "SceneGuide", "new_scene_type": 1},
                {"i_d": 9999, "scene_name": "World9999", "new_scene_type": 2}
            ]}}),
        ),
        (
            "data/Character.json",
            json!({
                "character": {"datas": [
                    {"i_d": 101001, "hair_i_d": 0, "cloth_i_d": 0, "default_weapon_i_d": 0, "max_star": 5, "quality": 3},
                    {"i_d": 102001, "hair_i_d": 0, "cloth_i_d": 0, "default_weapon_i_d": 0, "max_star": 5, "quality": 3}
                ]},
                "level": {"datas": [{"lv": 1, "exp": 0, "max_lv": 20}]},
                "star": {"datas": []},
                "skill": {"datas": []}
            }),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 104, "quality": 4, "new_bag_item_tag": 9},
                    {"i_d": 105, "quality": 4, "new_bag_item_tag": 9},
                    {"i_d": 101001, "quality": 3, "new_bag_item_tag": 1},
                    {"i_d": 102001, "quality": 3, "new_bag_item_tag": 1}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 1, "new_tag": 1, "in_battle_bag": false},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/Reward.json",
            json!({"reward": {"datas": [
                {"i_d": 600, "item": [{"item_id": 104, "count": 1}, {"item_id": 101, "count": 100}]},
                {"i_d": 2010101, "item": [{"item_id": 105, "count": 1}]}
            ]}}),
        ),
        (
            "data/Story.json",
            json!({
                "story": {"datas": [{"i_d": 1000001, "lv_unlock": 1, "quest_i_d": 100011, "reward": 2010101}]},
                "story_chapter": {"datas": []},
                "story_review": {"datas": []},
                "extra_chapter": {"datas": []}
            }),
        ),
        (
            "data/Quest.json",
            json!({"quest": {"datas": [
                {"i_d": 100011, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100011, "reward_id": 0, "next_quest_i_d": 100012},
                {"i_d": 100012, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100012, "reward_id": 0, "next_quest_i_d": 100013},
                {"i_d": 100013, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100013, "reward_id": 0}
            ]}}),
        ),
        (
            "data/Achieve.json",
            json!({
                "achieve": {"datas": [
                    {"i_d": 11000111, "new_achieve_condition": 37, "param": [10002, 1000112], "count_param": 1},
                    {"i_d": 11000121, "new_achieve_condition": 37, "param": [10001, 1000122], "count_param": 1},
                    {"i_d": 11000131, "new_achieve_condition": 38, "param": [], "count_param": 1}
                ]},
                "achieve_group": {"datas": []}
            }),
        ),
    ];
    build_exploration_test_catalog(dir, name, entries)
}

#[tokio::test]
async fn w4_8_synthetic_blank_slot_and_auto_login_enters_day0_scene100_without_unlocks() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("blank_day0.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = synthetic_onboarding_catalog(dir.path(), "w4_8_syn_cat");
    store
        .set_metadata(
            catalog.0.manifest_sha256(),
            "none",
            &store.utc_now().await.unwrap(),
        )
        .await
        .unwrap();

    // Negative check: empty name is rejected by provision_blank_slot.
    let err = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "blank-neg".into(),
            player: PlayerId(9100001),
            name: "   ".into(),
            utc: store.utc_now().await.unwrap(),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(
        err,
        ServiceError::Domain(DomainError::InvalidInput)
    ));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "auto-uid".into(), "tok-1").unwrap()),
            default_player: None,
            default_player_name: Some("  ".into()), // blank fallback must produce Explorer_<pid>
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // First-time login on empty DB auto-provisions blank slot -> Day-0 init.
    let (client, uid_1, login, main, _packs, scene) =
        boot_account(address, 30114, "auto-uid", "tok-1").await;
    assert_eq!(login.scene_id, 100);
    assert_eq!(scene.scene_id, 100);
    assert!(!login.player_name.trim().is_empty());
    assert!(login.player_name.starts_with("Explorer_"));
    let owned_chars: Vec<u32> = main.characters.iter().map(|ch| ch.character_id).collect();
    assert_eq!(owned_chars, vec![101001]);

    // Starter must NOT receive the 16 pre-granted standard unlocks.
    assert!(
        !main.unlock_functions.contains(&100_000_007),
        "recruit unlock must stay locked at Day-0: {:?}",
        main.unlock_functions
    );
    let quests = main
        .quest_detail
        .as_ref()
        .map(|q| q.quests.as_slice())
        .unwrap_or(&[]);
    assert!(
        !quests
            .iter()
            .any(|q| q.quest_id == 100013 && q.status >= QUEST_STATUS_FINISH),
        "100013 must not be finished on Day-0"
    );
    let ob = store
        .load_onboarding(PlayerId(uid_1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ob.origin, ORIGIN_NEW_DAY0);
    assert_eq!(ob.phase, PHASE_GUIDE_SPACE);
    drop(client);

    // Relog must preserve Scene 100 and idempotently avoid re-initialization.
    let (client2, uid_2, login2, main2, _packs2, _scene2) =
        boot_account(address, 30114, "auto-uid", "tok-1").await;
    assert_eq!(uid_2, uid_1);
    assert_eq!(login2.scene_id, 100);
    assert_eq!(
        main2.characters.len(),
        1,
        "relog must not grant duplicate starter characters"
    );
    drop(client2);

    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
async fn w4_8_synthetic_v2_deferred_recovery_preserves_pity_and_restores_records() {
    let (dir, store) = super::batch4_5::setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "w4_8_v2_cat",
        vec![
            (
                "data/Scene.json",
                json!({"scene": {"datas": [
                    {"i_d": 1, "scene_name": "s1", "new_scene_type": 1},
                    {"i_d": 9999, "scene_name": "garden", "new_scene_type": 2}
                ]}}),
            ),
            (
                "data/Quest.json",
                json!({"quest": {"datas": [
                    {"i_d": 100011, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100011},
                    {"i_d": 100012, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100012},
                    {"i_d": 100013, "quest_group": 100011, "new_type": 1, "condition_set_group_i_d": 100013}
                ]}}),
            ),
            (
                "data/Story.json",
                json!({
                    "story": {"datas": [{"i_d": 1000001, "lv_unlock": 1, "quest_i_d": 100011, "reward": 0}]},
                    "story_chapter": {"datas": [{"i_d": 1, "story_list": [1000001]}]},
                    "story_review": {"datas": []},
                    "extra_chapter": {"datas": []}
                }),
            ),
        ],
    );

    // Seed live partial state (pity_count = 2 on 2000, 2 live records) + v2 deferred retained sections.
    let q100013 = pb::Quest {
        quest_id: 100013,
        status: QUEST_STATUS_FINISH,
        complete_count: 1,
        ..Default::default()
    };
    let chapter1 = pb::Chapter {
        chapter_id: 1,
        rewarded_story_ids: vec![1000001],
    };
    let deferred_gacha = json!({
        "rows": [
            {"gacha_id": 2000, "item_id": 102001, "gacha_time": 1700000001_i64},
            {"gacha_id": 1000, "item_id": 101002, "gacha_time": 1700000002_i64},
            {"gacha_id": 903000, "item_id": 102002, "gacha_time": 1700000003_i64}
        ]
    });
    let deferred_quests = json!({
        "rows": [{"quest_id": 100013, "quest_blob": {"__bytes_b64__": base64_encode(&q100013.encode_to_vec())}}]
    });
    let deferred_kv = json!({
        "rows": [
            {"ns": "archive", "k": "gacha_intro", "v": "1"},
            {"ns": "tutorial", "k": "18", "v": "done"}
        ]
    });
    let deferred_chapters = json!({
        "rows": [{"chapter_blob": {"__bytes_b64__": base64_encode(&chapter1.encode_to_vec())}}]
    });
    let deferred_claims = json!({
        "rows": [{"system": "tutorial_reward", "key": "open_space"}]
    });

    {
        use lh_application::handlers::gacha::GachaRepository;
        let mut tx = store.begin().await.unwrap();
        tx.save_gacha_pity(
            PlayerId(42),
            &lh_application::handlers::gacha::GachaPityRow {
                pity_key: 2000,
                pity_count: 2,
                sr_pity_count: 1,
                big_guarantee_active: false,
            },
        )
        .await
        .unwrap();
        tx.save_banner_state(
            PlayerId(42),
            &lh_application::handlers::gacha::BannerState {
                gacha_id: 2000,
                gacha_times: 2,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        for ts in [1700000100_i64, 1700000101_i64] {
            tx.insert_gacha_record(
                PlayerId(42),
                &lh_application::handlers::gacha::GachaRecordRow {
                    gacha_id: 2000,
                    item_id: 102003,
                    gacha_time: ts,
                },
            )
            .await
            .unwrap();
        }
        tx.record_gacha_import(
            PlayerId(42),
            &lh_application::handlers::gacha::GachaImportReceipt {
                history_rows: 2,
                boot_rows: 1,
                legacy_rows: 0,
                already_equal: 0,
                source_sha256: "s".into(),
                catalog_sha256: catalog.0.manifest_sha256().to_owned(),
                normalized_sha256: "n".into(),
            },
        )
        .await
        .unwrap();
        let mut sections = std::collections::BTreeMap::new();
        sections.insert(
            "legacy_v2_deferred.table.gacha_record".to_owned(),
            deferred_gacha.to_string(),
        );
        sections.insert(
            "legacy_v2_deferred.table.quests".to_owned(),
            deferred_quests.to_string(),
        );
        sections.insert(
            "legacy_v2_deferred.table.player_kv".to_owned(),
            deferred_kv.to_string(),
        );
        sections.insert(
            "legacy_v2_deferred.table.chapters".to_owned(),
            deferred_chapters.to_string(),
        );
        sections.insert(
            "legacy_v2_deferred.table.claimed_rewards".to_owned(),
            deferred_claims.to_string(),
        );
        tx.insert_retained_sections_if_absent(PlayerId(42), &sections)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            default_player: Some(PlayerId(42)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    let (client, _, login, _, _, _) =
        boot_account(address, 0, "canonical-42", "synthetic-fixture-token").await;
    assert_eq!(login.scene_id, 9999);
    drop(client);

    // Relog must be idempotent.
    let (client2, _, _, main2, _, _) =
        boot_account(address, 0, "canonical-42", "synthetic-fixture-token").await;
    let mut tx = store.begin().await.unwrap();
    let all_records = lh_application::handlers::gacha::GachaRepository::list_gacha_records_all(
        &mut tx,
        PlayerId(42),
    )
    .await
    .unwrap();
    assert_eq!(all_records.len(), 5);
    let pity = lh_application::handlers::gacha::GachaRepository::load_gacha_pity(
        &mut tx,
        PlayerId(42),
        2000,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(pity.pity_count, 2);
    let banner2000 = lh_application::handlers::gacha::GachaRepository::load_banner_state(
        &mut tx,
        PlayerId(42),
        2000,
    )
    .await
    .unwrap();
    assert_eq!(banner2000.gacha_times, 3);
    assert_eq!(
        tx.get_quest(PlayerId(42), 100013)
            .await
            .unwrap()
            .unwrap()
            .status,
        QUEST_STATUS_FINISH
    );
    assert!(tx.is_story_rewarded(PlayerId(42), 1000001).await.unwrap());
    assert!(
        tx.has_onboarding_effect(PlayerId(42), 1, EFFECT_OPEN_SPACE)
            .await
            .unwrap()
    );
    assert!(
        tx.has_onboarding_effect(PlayerId(42), 1, EFFECT_TUTORIAL_GACHA_SHI)
            .await
            .unwrap()
    );
    assert_eq!(
        tx.load_onboarding(PlayerId(42))
            .await
            .unwrap()
            .unwrap()
            .origin,
        ORIGIN_V2_RECOVERED
    );
    assert!(
        main2.unlock_functions.contains(&100_000_022),
        "v2_recovered must preserve existing unlocks: {:?}",
        main2.unlock_functions
    );
    tx.rollback().await.unwrap();
    drop(client2);

    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

fn load_pinned_cn_catalog() -> VerifiedCatalog {
    let root = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_CN_CATALOG")
            .expect("set LH_TEST_CN_CATALOG to the compiled CN catalog directory"),
    );
    VerifiedCatalog(lh_catalog::Catalog::load_cn_nov25(&root).unwrap())
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_V2_LEGACY_SAVE"]
async fn w4_8_cn_catalog_aiorilaa_recovery_and_per_account_banner_gating() {
    let src = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_V2_LEGACY_SAVE")
            .expect("set LH_TEST_V2_LEGACY_SAVE to a v2-recovered SQLite save"),
    );
    assert!(src.is_file(), "missing v2 legacy save: {}", src.display());
    let dir = tempfile::tempdir().unwrap();
    let copy_db = dir.path().join("legacy_v2_copy.sqlite3");
    std::fs::copy(&src, &copy_db).unwrap();

    let catalog = load_pinned_cn_catalog();
    let store = SqliteStore::open(&copy_db, 4).await.unwrap();
    store
        .set_metadata(
            catalog.0.manifest_sha256(),
            "none",
            &store.utc_now().await.unwrap(),
        )
        .await
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "local-1000002".into(), "tok-ai").unwrap()),
            default_player: Some(PlayerId(1_000_002)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    let (mut client, _, login, main, _, _) =
        boot_account(address, 30114, "local-1000002", "tok-ai").await;
    assert_eq!(login.scene_id, 9999);
    assert!(main.unlock_functions.contains(&100_000_007));
    assert!(
        main.unlock_functions
            .iter()
            .filter(|id| UNLOCK_IDS.contains(id))
            .count()
            >= 30
    );

    let (gacha_list, notices): (pb::GachaListRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::GACHA_LIST_REQ,
        cmd::GACHA_LIST_RSP,
        pb::GachaListReq {},
    )
    .await;
    assert_eq!(gacha_list.status, OK);
    let visible_ids: std::collections::BTreeSet<u32> =
        gacha_list.gachas.iter().map(|g| g.gacha_id).collect();
    assert!(
        visible_ids.contains(&2000),
        "banner 2000 must stay open: {visible_ids:?}"
    );
    assert!(
        visible_ids.contains(&1000),
        "banner 1000 must be visible at 10/50"
    );
    assert!(
        visible_ids.contains(&9000),
        "banner 9000 must be visible at 0/70"
    );
    let closed_ids: std::collections::BTreeSet<u32> = notices
        .iter()
        .filter(|f| f.msg_id() == cmd::MODULE_CLOSE_NOTICE)
        .flat_map(|f| {
            f.decode_message::<pb::ModuleCloseNotice>()
                .unwrap()
                .data
                .into_iter()
                .flat_map(|d| d.event_id)
        })
        .collect();
    assert!(!closed_ids.contains(&1000) && !closed_ids.contains(&9000));

    // Confirm 41 legacy + 2 live = 43 gacha records and preserved pity_count = 2 on 2000.
    let (total_2000, _) = store
        .list_gacha_records_page(PlayerId(1_000_002), 2000, 0, 100)
        .await
        .unwrap();
    let (total_1000, _) = store
        .list_gacha_records_page(PlayerId(1_000_002), 1000, 0, 100)
        .await
        .unwrap();
    let (total_903000, _) = store
        .list_gacha_records_page(PlayerId(1_000_002), 903_000, 0, 100)
        .await
        .unwrap();
    assert_eq!((total_2000, total_1000, total_903000), (3, 10, 30));
    let pity_before = store
        .list_gacha_pity(PlayerId(1_000_002))
        .await
        .unwrap()
        .into_iter()
        .find(|p| p.pity_key == 2000)
        .unwrap();
    assert_eq!(pity_before.pity_count, 2);

    // Grant 10 recruitment tickets (104) on the disposable test copy and verify 2000 X10 works!
    let catalog_grant = load_pinned_cn_catalog();
    {
        use lh_application::handlers::item_ops::grant_items;
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(PlayerId(1_000_002), 100_013)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        grant_items(&mut tx, &catalog_grant.0, PlayerId(1_000_002), &[(104, 10)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (x10, _) = send_collecting::<pb::GachaRsp>(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 2000,
            is_single: false,
        },
    )
    .await;
    assert_eq!(x10.status, OK);
    assert_eq!(x10.items.len(), 10);
    drop(client);

    // Relog must be idempotent (53 records total: 13 on 2000, 10 on 1000, 30 on 903000).
    let (client2, _, _, _, _, _) = boot_account(address, 30114, "local-1000002", "tok-ai").await;
    let (total_2000_after, _) = store
        .list_gacha_records_page(PlayerId(1_000_002), 2000, 0, 100)
        .await
        .unwrap();
    assert_eq!(total_2000_after, 13);
    drop(client2);

    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires pinned CN Nov25 catalog"]
async fn w4_8_cn_catalog_full_day0_24step_flow_relog_and_gacha_gates() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("day0_e2e.sqlite3");
    let catalog = load_pinned_cn_catalog();
    let store = SqliteStore::open(&db_path, 4).await.unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();

    let profile = provision_blank_slot(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        BlankSlotSpec {
            account_type: 30114,
            sdk_uid: "day0-slot-1".into(),
            player: PlayerId(1_000_099),
            name: "NewExplorer".into(),
            utc,
        },
    )
    .await
    .unwrap();
    let player_id = profile.id();
    assert!(!store.has_any_character(player_id).await.unwrap());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "day0-slot-1".into(), "tok-d0").unwrap()),
            default_player: Some(player_id),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    // 1. First-time login: enters Scene 100 with 101001 菲, non-empty name, 0 pre-granted unlocks.
    let (mut client, _, login, main, _, scene) =
        boot_account(address, 30114, "day0-slot-1", "tok-d0").await;
    assert_eq!((login.scene_id, scene.scene_id), (100, 100));
    assert_eq!(login.player_name, "NewExplorer");
    let chars: Vec<u32> = main.characters.iter().map(|ch| ch.character_id).collect();
    assert_eq!(chars, vec![101001]);
    assert_eq!(
        main.unlock_functions
            .iter()
            .filter(|id| UNLOCK_IDS.contains(id))
            .count(),
        0,
        "Day-0 must not pre-grant any of the 16 seeded unlocks: {:?}",
        main.unlock_functions
    );
    assert!(
        !main
            .quest_detail
            .as_ref()
            .into_iter()
            .flat_map(|q| q.quests.iter())
            .any(|q| q.quest_id == 100013 && q.status >= QUEST_STATUS_FINISH)
    );

    // 2. Scene 100 steps 1..=8 + Scene 100 monster kill must produce zero beam drops.
    for (tid, tname) in [
        (1, "Operating"),
        (2, "Area_101"),
        (3, "Jump"),
        (4, "Collected_10800001"),
        (5, "OpenTreasure_30001"),
        (6, "Attack"),
        (7, "Collected_10800002"),
        (8, "Spell"),
    ] {
        let rsp: pb::TutorialRsp = client
            .rpc(
                cmd::TUTORIAL_REQ,
                cmd::TUTORIAL_RSP,
                pb::TutorialReq {
                    tutorial_id: tid,
                    tutorial_name: tname.into(),
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
    }
    let scene100_kill: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 1106,
                monster_index: 1,
            },
        )
        .await;
    assert_eq!(scene100_kill.status, OK);
    assert!(
        scene100_kill.drop_item.is_none(),
        "SceneGuide 100 must never roll overworld beam drops"
    );

    // 3. Step 9 (LeaveSpace) -> open_space grants 600 + 100011; replay & 1201(100->9999) idempotent.
    let (leave_rsp, leave_notices): (pb::TutorialRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::TUTORIAL_REQ,
        cmd::TUTORIAL_RSP,
        pb::TutorialReq {
            tutorial_id: 9,
            tutorial_name: "LeaveSpace".into(),
        },
    )
    .await;
    assert_eq!(leave_rsp.status, OK);
    assert!(
        leave_notices
            .iter()
            .any(|f| f.msg_id() == cmd::QUEST_NOTICE),
        "LeaveSpace must emit QuestNotice for initial quest 100011"
    );
    {
        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.has_onboarding_effect(player_id, 1, EFFECT_OPEN_SPACE)
                .await
                .unwrap()
        );
        assert!(tx.get_quest(player_id, 100011).await.unwrap().is_some());
        tx.rollback().await.unwrap();
    }
    let tickets_after_leave = store
        .inventory(player_id)
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 104)
        .map_or(0, |s| s.count);

    // Enter Scene 9999 -> must NOT double-grant open_space reward!
    let enter_home: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter_home.status, OK);
    let _ = drain_notices(&mut client).await;
    let tickets_after_enter = store
        .inventory(player_id)
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|s| s.item_id == 104)
        .map_or(0, |s| s.count);
    assert_eq!(
        tickets_after_enter, tickets_after_leave,
        "100->9999 scene switch must not double-grant open_space"
    );

    // 4. Advance quests 100011 -> 100012 -> 100013 via QuestTalk (1803); is_immed_reward=true
    // auto-completes each quest and spawns the next step in group 100011.
    let (talk11, talk11_notices): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000112,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(talk11.status, OK);
    assert!(
        talk11_notices
            .iter()
            .any(|f| f.msg_id() == cmd::QUEST_NOTICE),
        "100011 completion must push QuestNotice"
    );
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(player_id, 100011)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        assert!(tx.get_quest(player_id, 100012).await.unwrap().is_some());
        tx.rollback().await.unwrap();
    }

    let (talk12, _): (pb::NpcTalkRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::NPC_TALK_REQ,
        cmd::NPC_TALK_RSP,
        pb::NpcTalkReq {
            id: 1000122,
            talk_type: 0,
        },
    )
    .await;
    assert_eq!(talk12.status, OK);

    // Ensure 104 has enough for negative/positive tests (on real catalog 100012 grants 1 ticket + open_space).
    let catalog_grant = load_pinned_cn_catalog();
    {
        use lh_application::handlers::item_ops::grant_items;
        let current_tickets = store
            .inventory(player_id)
            .await
            .unwrap()
            .stackables
            .iter()
            .find(|s| s.item_id == 104)
            .map_or(0, |s| s.count);
        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.has_unlock_function(player_id, 100_000_007)
                .await
                .unwrap()
        );
        assert!(tx.get_quest(player_id, 100013).await.unwrap().is_some());
        if current_tickets < 20 {
            grant_items(&mut tx, &catalog_grant.0, player_id, &[(104, 20)])
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }

    // Negative gacha gates during tutorial step 18:
    // X10 on 2000 must fail; non-2000 banner must fail!
    let bad_x10: pb::GachaRsp = client
        .rpc(
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 2000,
                is_single: false,
            },
        )
        .await;
    assert_ne!(bad_x10.status, OK);
    let bad_banner: pb::GachaRsp = client
        .rpc(
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 903_000,
                is_single: true,
            },
        )
        .await;
    assert_ne!(bad_banner.status, OK);

    // 5. Tutorial single draw on 2000 -> guaranteed 102001 诗 + completes 100013.
    let (tut_pull, _): (pb::GachaRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::GACHA_REQ,
        cmd::GACHA_RSP,
        pb::GachaReq {
            gacha_id: 2000,
            is_single: true,
        },
    )
    .await;
    assert_eq!(tut_pull.status, OK);
    assert_eq!(tut_pull.items.len(), 1);
    assert_eq!(
        tut_pull.items[0].main_item.as_ref().unwrap().item_id,
        102_001
    );
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.get_quest(player_id, 100013)
                .await
                .unwrap()
                .unwrap()
                .status,
            QUEST_STATUS_FINISH
        );
        tx.rollback().await.unwrap();
    }

    // 6. Claim Story 1000001 reward (2010101), verify replay + second claim rejection.
    let (story_rsp, story_notices): (pb::ClaimQuestRewardRsp, Vec<Frame>) = send_collecting(
        &mut client,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::CLAIM_QUEST_REWARD_RSP,
        pb::ClaimQuestRewardReq {
            quest_id: 1_000_001,
            quest_type: 1,
        },
    )
    .await;
    assert_eq!(story_rsp.status, OK);
    assert!(!story_rsp.items.is_empty());
    assert!(
        story_notices.iter().any(|f| f.msg_id() == cmd::PACK_NOTICE),
        "Story reward must push PackNotice 1400"
    );
    let story_again: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            pb::ClaimQuestRewardReq {
                quest_id: 1_000_001,
                quest_type: 1,
            },
        )
        .await;
    assert_eq!(story_again.status, pb::StatusCode::AlreadyGotReward as i32);

    // Confirm Phase Completed + Post-Gacha X10 now allowed.
    let ob = store.load_onboarding(player_id).await.unwrap().unwrap();
    assert_eq!(ob.phase, PHASE_COMPLETED);
    let post_x10: pb::GachaRsp = client
        .rpc(
            cmd::GACHA_REQ,
            cmd::GACHA_RSP,
            pb::GachaReq {
                gacha_id: 2000,
                is_single: false,
            },
        )
        .await;
    assert_eq!(post_x10.status, OK);
    let _ = drain_notices(&mut client).await;
    drop(client);

    // 7. Relog stays in Scene 9999 and keeps onboarding completed.
    let (client2, _, login2, _, _, scene2) =
        boot_account(address, 30114, "day0-slot-1", "tok-d0").await;
    assert_eq!((login2.scene_id, scene2.scene_id), (9999, 9999));
    drop(client2);

    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn w4_8_cn_catalog_anhdat_canonical_copy_stays_in_world9999() {
    let src = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_CANONICAL_SAVE")
            .expect("set LH_TEST_CANONICAL_SAVE to a canonical SQLite save"),
    );
    assert!(src.is_file(), "missing canonical save: {}", src.display());
    let dir = tempfile::tempdir().unwrap();
    let copy_db = dir.path().join("canonical_copy.sqlite3");
    std::fs::copy(&src, &copy_db).unwrap();

    let catalog = load_pinned_cn_catalog();
    let store = SqliteStore::open(&copy_db, 4).await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(Credential::new(30114, "canonical-8150155".into(), "tok-ad").unwrap()),
            default_player: Some(PlayerId(8_150_155)),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await }
    });

    let (client, uid, login, main, _, scene) =
        boot_account(address, 30114, "canonical-8150155", "tok-ad").await;
    assert_eq!(uid, 8_150_155);
    assert_eq!((login.scene_id, scene.scene_id), (9999, 9999));
    assert!(!login.player_name.trim().is_empty());
    assert!(main.unlock_functions.contains(&100_000_007));
    assert!(
        main.unlock_functions
            .iter()
            .filter(|id| UNLOCK_IDS.contains(id))
            .count()
            >= 50
    );
    drop(client);

    shutdown.cancel();
    server.await.unwrap().unwrap();
    store.close().await;
}
