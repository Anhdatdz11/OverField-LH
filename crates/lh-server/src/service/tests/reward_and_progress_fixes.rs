//! Tests for reward eligibility checks (A06), regular pool mapping and legacy
//! cross-pool protection (A05, N03), activity instance-to-config resolution
//! (A11), per-level area upgrade checks and replay (A10), and challenge state
//! timing lifecycle (A09).
use super::batch4_5::setup_batch4_5;
use super::*;
use lh_application::{
    handlers::{
        character_and_equipment::CharacterEquipmentRepository,
        events_and_activities::{
            ActivitiesReader, ActivitiesRepository, ActivityStateRow, EventsAndActivities,
            build_activity_regular_notice,
        },
        exploration::{AreaRow, Exploration, ExplorationRepository},
        item_ops::BatchInventoryRepository,
        progression::{AchieveRow, ProgressionRepository},
    },
    ports::{
        Clock, CommandContext, HandlerOutput, InboundCommand, Repository, SubsystemHandler,
        UnitOfWork,
    },
};
use lh_catalog::{MANIFEST, sha256};
use lh_domain::combat::{
    BATTLE_STATE_CLOSE, BATTLE_STATE_FAIL, BATTLE_STATE_FINISH, BATTLE_STATE_RESET,
    BATTLE_STATE_START,
};
use lh_types::CombatTick;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicI64, AtomicU64, Ordering},
};

const PLAYER: PlayerId = PlayerId(42);

pub(super) struct TestClock {
    unix_ms: AtomicI64,
    tick_clock_id: AtomicU64,
    tick_ms: AtomicU64,
}

impl TestClock {
    fn new(unix_ms: i64, tick_clock_id: u64) -> Self {
        Self {
            unix_ms: AtomicI64::new(unix_ms),
            tick_clock_id: AtomicU64::new(tick_clock_id),
            tick_ms: AtomicU64::new(0),
        }
    }

    pub(super) fn advance(&self, secs: i64) {
        self.unix_ms.fetch_add(secs * 1_000, Ordering::SeqCst);
    }

    pub(super) fn pass(&self, millis: u32) {
        self.unix_ms.fetch_add(millis.into(), Ordering::SeqCst);
        self.tick_ms.fetch_add(millis.into(), Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn unix_millis(&self) -> i64 {
        self.unix_ms.load(Ordering::SeqCst)
    }

    fn combat_tick(&self) -> CombatTick {
        CombatTick {
            clock_id: self.tick_clock_id.load(Ordering::SeqCst),
            millis: self.tick_ms.load(Ordering::SeqCst),
        }
    }
}

pub(super) struct Rig {
    pub(super) store: SqliteStore,
    pub(super) catalog: VerifiedCatalog,
    pub(super) clock: TestClock,
    _dir: tempfile::TempDir,
}

impl Rig {
    pub(super) async fn new(catalog: VerifiedCatalog, unix_ms: i64, tick_clock_id: u64) -> Self {
        let (dir, store) = setup_batch4_5().await;
        Self {
            store,
            catalog,
            clock: TestClock::new(unix_ms, tick_clock_id),
            _dir: dir,
        }
    }

    pub(super) async fn run<H: SubsystemHandler<SqliteStore>>(
        &self,
        handler: H,
        scene_id: u32,
        id: MsgId,
        key: &str,
        body: &impl Message,
    ) -> HandlerOutput {
        let ctx = CommandContext {
            store: &self.store,
            player: PLAYER,
            room: lh_domain::scene::SceneRoom {
                scene_id,
                channel_id: 1,
                channel_label: 1,
                garden_owner: None,
            },
            scene_entered_at: None,
            garden_access: lh_application::layout::GardenAccessContext::Outside,
            request_key: key,
            dungeon_return: None,
            catalog: &self.catalog.0,
            clock: &self.clock,
        };
        let payload = body.encode_to_vec();
        let frame = InboundCommand {
            msg_id: id,
            packet_id: 1,
            cs_seq_id: 1,
            payload: &payload,
        };
        handler.handle(&ctx, &frame).await.unwrap()
    }

    pub(super) async fn balance(&self, item_id: u32) -> i64 {
        self.store
            .read_test_stackable_balance(PLAYER, item_id)
            .await
            .unwrap()
    }
}

fn assert_repeated(first: &HandlerOutput, again: &HandlerOutput) {
    assert_eq!(first.reply.status, OK);
    assert_eq!(again.reply.status, OK);
    assert_eq!(first.reply.payload, again.reply.payload);
    assert!(again.notices.is_empty());
}

fn build_synthetic_catalog(root: &Path, name: &str, entries: &[(&str, Value)]) -> VerifiedCatalog {
    let cat_dir = root.join(name);
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut files = BTreeMap::new();
    let defaults = [
        (
            "data/Level.json",
            json!({"world_level": {"datas": (1..=6).map(|id| json!({
                "i_d": id, "level": id - 1, "monster_level": 10
            })).collect::<Vec<_>>()}}),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [{"i_d": 1, "scene_name": "Fixture"}]}}),
        ),
        (
            "data/PlayerUnlock.json",
            json!({"player_unlock": {"datas": [{"i_d": 1_234_567}]}}),
        ),
    ];
    for (rel, val) in defaults.iter().chain(entries.iter()) {
        let bytes = serde_json::to_vec(val).unwrap();
        let out = cat_dir.join(rel);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&out, &bytes).unwrap();
        files.insert(
            (*rel).to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    let manifest = json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": name,
        "file_count": files.len(),
        "files": files,
    });
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest_bytes).unwrap();
    VerifiedCatalog(lh_catalog::Catalog::load(&cat_dir, &sha256(&manifest_bytes), name).unwrap())
}

pub(super) fn load_cn_catalog() -> VerifiedCatalog {
    let root = PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    VerifiedCatalog(lh_catalog::Catalog::load_cn_nov25(&root).unwrap())
}

fn not_eligible_status() -> i32 {
    pb::StatusCode::Fail as i32
}

#[tokio::test]
async fn synthetic_activity_rewards_enforce_eligibility_and_replay_once() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = build_synthetic_catalog(
        dir.path(),
        "reward_gate_syn",
        &[
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 101, "new_bag_item_tag": 9},
                    {"i_d": 102, "new_bag_item_tag": 9},
                    {"i_d": 103, "new_bag_item_tag": 9},
                    {"i_d": 6001, "new_bag_item_tag": 9}
                ]}}),
            ),
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 7001, "count_param": 1, "new_achieve_condition": 2, "param": [6001]},
                    {"i_d": 7002, "count_param": 1, "new_achieve_condition": 82, "param": []},
                    {"i_d": 7003, "count_param": 1, "new_achieve_condition": 169, "param": []}
                ]}}),
            ),
            (
                "data/Activity.json",
                json!({"activity": {"datas": [
                    {"i_d": 260815130, "new_activity_type": 4, "activity_i_d": 5075, "opening_time": "2026-10-29 15:00:00", "closing_time": "2026-11-11 23:59:59"},
                    {"i_d": 5075, "new_activity_type": 4, "activity_i_d": 5075, "opening_time": "2025-10-23 00:00:00", "closing_time": "2025-11-10 23:59:59"},
                    {"i_d": 1001, "activity_i_d": 1001},
                    {"i_d": 4002, "new_activity_type": 4, "activity_i_d": 4002},
                    {"i_d": 3001, "new_activity_type": 2, "activity_i_d": 3001}
                ]}}),
            ),
            (
                "data/ActivityQuest.json",
                json!({
                    "activity_quest": {"datas": [{
                        "i_d": 1001,
                        "activity_quest_reward_i_d": 1001,
                        "activity_quest_achieve_items": [{
                            "achieve_i_d": 7001,
                            "activity_quest_item": [{"item_i_d": 101, "item_num": 50}]
                        }]
                    }]},
                    "activity_quest_reward": {"datas": [{
                        "i_d": 1001,
                        "activity_quest_reward_item": [{
                            "index": 1,
                            "condition_item_i_d": 6001,
                            "condition_item_num": 5,
                            "reward_item_i_d": 103,
                            "reward_item_num": 2
                        }]
                    }]}
                }),
            ),
            (
                "data/ActivityGift.json",
                json!({"activity_gift": {"datas": [{
                    "i_d": 3001,
                    "activity_gift_item": [{
                        "achieve_i_d": 7002,
                        "a_activity_gift_reward_item": [{"item_i_d": 102, "item_num": 5}]
                    }]
                }]}}),
            ),
            (
                "data/ActivityRegular.json",
                json!({
                    "activity_regular": {"datas": [
                        {"i_d": 4002, "pool_i_d": 40023},
                        {"i_d": 5075, "daily_pool_i_d": 50751}
                    ]},
                    "activity_regular_pool": {"datas": [
                        {"i_d": 40023, "activity_regular_pool_item": [{
                            "achieve_i_d": 7003,
                            "activity_regular_pool_reward_item": [{"item_i_d": 102, "item_num": 7}]
                        }]},
                        {"i_d": 50751, "activity_regular_pool_item": [{
                            "achieve_i_d": 7002,
                            "activity_regular_pool_reward_item": [{"item_i_d": 101, "item_num": 9}]
                        }]}
                    ]}
                }),
            ),
        ],
    );
    let nov1 = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let rig = Rig::new(catalog, nov1, 100).await;
    let gold0 = rig.balance(101).await;
    let item102_0 = rig.balance(102).await;
    let item103_0 = rig.balance(103).await;

    // A06: ActivityQuest achieve & progress, ActivityGift denied before condition met.
    let q_req = pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: 7001,
        is_progress: false,
    };
    let denied = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "q-early",
            &q_req,
        )
        .await;
    assert_eq!(denied.reply.status, not_eligible_status());
    let qp_req = pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: 1,
        is_progress: true,
    };
    let denied = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "qp-early",
            &qp_req,
        )
        .await;
    assert_eq!(denied.reply.status, not_eligible_status());
    let g_req = pb::ActivityGiftRewardReq {
        activity_id: 3001,
        achieve_id: 7002,
    };
    let denied = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "g-early",
            &g_req,
        )
        .await;
    assert_eq!(denied.reply.status, not_eligible_status());

    // A05: ActivityRegular 4002 only has pool_type 3; types 1 and 2 must be rejected.
    for pt in [1, 2] {
        let bad = rig
            .run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_REGULAR_REWARD_REQ,
                &format!("r-bad-{pt}"),
                &pb::ActivityRegularRewardReq {
                    activity_id: 4002,
                    param: 7003,
                    pool_type: pt,
                },
            )
            .await;
        assert_eq!(bad.reply.status, pb::StatusCode::CfgNotFound as i32);
    }
    let r_req = pb::ActivityRegularRewardReq {
        activity_id: 4002,
        param: 7003,
        pool_type: 3,
    };
    let denied = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r-early",
            &r_req,
        )
        .await;
    assert_eq!(denied.reply.status, not_eligible_status());
    assert_eq!(rig.balance(101).await, gold0);
    assert_eq!(rig.balance(102).await, item102_0);
    assert_eq!(rig.balance(103).await, item103_0);
    assert!(
        rig.store
            .load_activity_state(PLAYER, 1001, "quest:7001")
            .await
            .unwrap()
            .is_none()
    );

    // Satisfy conditions: achieve 7001 & 7003, item 6001 >= 5, login day today.
    let today = lh_domain::economy::cn_day_number(rig.clock.unix_seconds());
    rig.store.record_login_day(PLAYER, today).await.unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    for aid in [7001, 7003] {
        tx.upsert_achieve(
            PLAYER,
            &AchieveRow {
                achieve_id: aid,
                count: 1,
                finished: true,
                finish_time: rig.clock.unix_seconds(),
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    tx.adjust_stackable(PLAYER, 6001, 9, 5).await.unwrap();
    tx.commit().await.unwrap();

    // Claim once, replay identical reply, second key rejected.
    let q_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "q-ok",
            &q_req,
        )
        .await;
    assert_repeated(
        &q_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "q-ok",
            &q_req,
        )
        .await,
    );
    let q_dup = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "q-dup",
            &q_req,
        )
        .await;
    assert_eq!(q_dup.reply.status, pb::StatusCode::AlreadyGotReward as i32);

    let qp_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "qp-ok",
            &qp_req,
        )
        .await;
    assert_repeated(
        &qp_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "qp-ok",
            &qp_req,
        )
        .await,
    );

    let g_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "g-ok",
            &g_req,
        )
        .await;
    assert_repeated(
        &g_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "g-ok",
            &g_req,
        )
        .await,
    );

    let r_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r-ok",
            &r_req,
        )
        .await;
    assert_repeated(
        &r_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r-ok",
            &r_req,
        )
        .await,
    );
    assert_eq!(rig.balance(101).await, gold0 + 50);
    assert_eq!(rig.balance(102).await, item102_0 + 12);
    assert_eq!(rig.balance(103).await, item103_0 + 2);

    // A11: 1994 contains open instance 260815130 for a brand-new account with zero states.
    let notice = build_activity_regular_notice(
        &rig.store,
        &rig.catalog.0,
        PLAYER,
        nov1 / 1_000,
        nov1 / 1_000,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(notice.info.iter().any(|e| e.activity_id == 260815130));
    let reg_new = pb::ActivityRegularRewardReq {
        activity_id: 260815130,
        param: 7002,
        pool_type: 1,
    };
    let ok_new = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r-new",
            &reg_new,
        )
        .await;
    assert_eq!(ok_new.reply.status, OK);
    assert_eq!(rig.balance(101).await, gold0 + 59);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_a06_a05_a11_n03_activity_rewards_and_reruns() {
    let nov1 = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let rig = Rig::new(load_cn_catalog(), nov1, 200).await;
    let gold0 = rig.balance(101).await;
    let item110_0 = rig.balance(110).await;
    let item5136_0 = rig.balance(5136).await;

    // A06: Empty profile must be denied 80100101 (ActivityQuest 1001) and 80300101 (ActivityGift 3001).
    let q_req = pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: 80100101,
        is_progress: false,
    };
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "cn-q-early",
            &q_req,
        )
        .await
        .reply
        .status,
        not_eligible_status()
    );
    let g_req = pb::ActivityGiftRewardReq {
        activity_id: 3001,
        achieve_id: 80300101,
    };
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "cn-g-early",
            &g_req,
        )
        .await
        .reply
        .status,
        not_eligible_status()
    );
    assert_eq!(rig.balance(101).await, gold0);
    assert_eq!(rig.balance(110).await, item110_0);

    // Satisfy 80100101 via real character level >= 20 (cond 79) and 80300101 via login day (cond 82).
    let today = lh_domain::economy::cn_day_number(rig.clock.unix_seconds());
    rig.store.record_login_day(PLAYER, today).await.unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    tx.update_character_level(PLAYER, 101, 20, 0, 20, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let q_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "cn-q-ok",
            &q_req,
        )
        .await;
    assert_repeated(
        &q_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "cn-q-ok",
            &q_req,
        )
        .await,
    );
    let g_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "cn-g-ok",
            &g_req,
        )
        .await;
    assert_repeated(
        &g_ok,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "cn-g-ok",
            &g_req,
        )
        .await,
    );
    assert_eq!(rig.balance(110).await, item110_0 + 5);

    // A05: Activity 4002 only defines pool_i_d 40023 (pool_type 3) with 80400201 -> 5136 x1.
    for pt in [1, 2] {
        let bad = rig
            .run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_REGULAR_REWARD_REQ,
                &format!("cn-4002-pt{pt}"),
                &pb::ActivityRegularRewardReq {
                    activity_id: 4002,
                    param: 80400201,
                    pool_type: pt,
                },
            )
            .await;
        assert_eq!(bad.reply.status, pb::StatusCode::CfgNotFound as i32);
    }
    let r4002 = pb::ActivityRegularRewardReq {
        activity_id: 4002,
        param: 80400201,
        pool_type: 3,
    };
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-4002-early",
            &r4002,
        )
        .await
        .reply
        .status,
        not_eligible_status()
    );
    assert_eq!(rig.balance(5136).await, item5136_0);

    // Legacy save compatibility: claim recorded under wrong pool_type 1 blocks re-claim under pool_type 3.
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 80400201,
            count: 1,
            finished: true,
            finish_time: rig.clock.unix_seconds(),
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.save_activity_tx(
        PLAYER,
        &ActivityStateRow {
            activity_id: 4002,
            sub_key: "regular:1:80400201".into(),
            progress: 1,
            claimed: true,
            data_json: "{}".into(),
            updated_at: rig.clock.unix_seconds(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let legacy_dup = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-4002-legacy-dup",
            &r4002,
        )
        .await;
    assert_eq!(
        legacy_dup.reply.status,
        pb::StatusCode::AlreadyGotReward as i32
    );
    assert_eq!(rig.balance(5136).await, item5136_0);

    // A11: New account sees 260815130 in 1994 even with zero prior rows; claiming old 5075 does not block 260815130.
    let notice = build_activity_regular_notice(
        &rig.store,
        &rig.catalog.0,
        PLAYER,
        nov1 / 1_000,
        nov1 / 1_000,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        notice.info.iter().any(|e| e.activity_id == 260815130),
        "1994 must include open instance 260815130 for a brand-new account"
    );
    let mut tx = rig.store.begin().await.unwrap();
    tx.save_activity_tx(
        PLAYER,
        &ActivityStateRow {
            activity_id: 5075,
            sub_key: "regular:1:80507501".into(),
            progress: 1,
            claimed: true,
            data_json: "{}".into(),
            updated_at: rig.clock.unix_seconds(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let req_5075 = pb::ActivityRegularRewardReq {
        activity_id: 5075,
        param: 80507501,
        pool_type: 1,
    };
    // 5075 was open 2025-10-23..2025-11-10; verify duplicate rejection inside its open window.
    let nov1_2025 = lh_catalog::parse_cn_datetime("2025-11-01 12:00:00").unwrap() * 1_000;
    rig.clock.unix_ms.store(nov1_2025, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-5075-dup",
            &req_5075,
        )
        .await
        .reply
        .status,
        pb::StatusCode::AlreadyGotReward as i32
    );
    // Return to 2026-11-01: closed 5075 does not block open rerun 260815130.
    rig.clock.unix_ms.store(nov1, Ordering::SeqCst);
    let req_new = pb::ActivityRegularRewardReq {
        activity_id: 260815130,
        param: 80507501,
        pool_type: 1,
    };
    let ok_new = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-260815130-ok",
            &req_new,
        )
        .await;
    assert_repeated(
        &ok_new,
        &rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-260815130-ok",
            &req_new,
        )
        .await,
    );

    // N03: Daily regular activity 4008 marks both player_activities and player_achievements.rewarded atomically.
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 80400801,
            count: 1,
            finished: true,
            finish_time: rig.clock.unix_seconds(),
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let r4008 = pb::ActivityRegularRewardReq {
        activity_id: 4008,
        param: 80400801,
        pool_type: 1,
    };
    let ok_4008 = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "cn-4008-ok",
            &r4008,
        )
        .await;
    assert_eq!(ok_4008.reply.status, OK);
    let mut tx = rig.store.begin().await.unwrap();
    let ach = tx.get_achieve(PLAYER, 80400801).await.unwrap().unwrap();
    tx.rollback().await.unwrap();
    assert!(ach.rewarded);
    assert!(
        rig.store
            .load_activity_state(PLAYER, 4008, "regular:1:80400801")
            .await
            .unwrap()
            .is_some_and(|r| r.claimed)
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_a10_area_level_up_checks_current_level_and_replays_first_reply() {
    let rig = Rig::new(load_cn_catalog(), 1_775_100_000_000, 300).await;
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_area(
        PLAYER,
        &AreaRow {
            area_id: 1001,
            state: 1,
            level: 1,
        },
    )
    .await
    .unwrap();
    // Completing Level 2 missions (10121-10123) must NOT unlock Level 1 -> Level 2.
    for aid in [10121, 10122, 10123] {
        tx.upsert_achieve(
            PLAYER,
            &AchieveRow {
                achieve_id: aid,
                count: 3,
                finished: true,
                finish_time: rig.clock.unix_seconds(),
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let up_req = pb::AreaLevelUpReq { area_id: 1001 };
    let early = rig
        .run(
            Exploration,
            1,
            cmd::AREA_LEVEL_UP_REQ,
            "area-early",
            &up_req,
        )
        .await;
    assert_eq!(early.reply.status, not_eligible_status());

    // Complete Level 1 missions (scenic 1004 for 10111, plus 10112 and 10113).
    assert_eq!(
        rig.run(
            lh_application::handlers::combat_and_dungeon::CombatAndDungeon,
            1,
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            "a10-scenic-1004",
            &pb::FlagBattleStateUpdateReq {
                battle_id: 1004,
                mission_type: pb::EMissionType::ScenicSpot as i32,
                battle_state: 1,
            },
        )
        .await
        .reply
        .status,
        OK
    );
    let mut tx = rig.store.begin().await.unwrap();
    for aid in [10112, 10113] {
        tx.upsert_achieve(
            PLAYER,
            &AchieveRow {
                achieve_id: aid,
                count: 1,
                finished: true,
                finish_time: rig.clock.unix_seconds(),
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let lv2_out = rig
        .run(Exploration, 1, cmd::AREA_LEVEL_UP_REQ, "area-up-2", &up_req)
        .await;
    assert_eq!(lv2_out.reply.status, OK);
    let lv2_rsp = pb::AreaLevelUpRsp::decode(lv2_out.reply.payload.as_slice()).unwrap();
    assert_eq!(lv2_rsp.area.as_ref().unwrap().level, 2);
    let returned_ids: Vec<u32> = lv2_rsp.achieves.iter().map(|a| a.achieve_id).collect();
    assert_eq!(returned_ids, vec![10121, 10122, 10123]);

    // Advance further to Level 3, then replay original Level 2 key -> must get exact Level 2 reply!
    let lv3_out = rig
        .run(Exploration, 1, cmd::AREA_LEVEL_UP_REQ, "area-up-3", &up_req)
        .await;
    assert_eq!(lv3_out.reply.status, OK);
    assert_eq!(
        pb::AreaLevelUpRsp::decode(lv3_out.reply.payload.as_slice())
            .unwrap()
            .area
            .unwrap()
            .level,
        3
    );

    let replay_out = rig
        .run(Exploration, 1, cmd::AREA_LEVEL_UP_REQ, "area-up-2", &up_req)
        .await;
    assert_repeated(&lv2_out, &replay_out);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_a09_challenge_timing_lifecycle_and_restart_fallback() {
    let rig = Rig::new(load_cn_catalog(), 1_775_100_000_000, 400).await;
    let challenge_id = 100_001; // star_timer3 = 35s
    let step = |state, use_time| pb::ChallengeStateUpdateReq {
        challenge_id,
        battle_state: state,
        use_time,
    };

    // 1. START -> CLOSE -> FINISH without new START must be denied.
    rig.clock.tick_ms.store(1_000, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-s1",
            &step(BATTLE_STATE_START, 0),
        )
        .await
        .reply
        .status,
        OK
    );
    rig.clock.tick_ms.store(10_000, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-c1",
            &step(BATTLE_STATE_CLOSE, 0),
        )
        .await
        .reply
        .status,
        OK
    );
    rig.clock.tick_ms.store(121_000, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-f-bad",
            &step(BATTLE_STATE_FINISH, 20_000),
        )
        .await
        .reply
        .status,
        not_eligible_status()
    );

    // 2. START -> FAIL -> FINISH and START -> RESET -> FINISH must be denied.
    for (tag, mid) in [("fail", BATTLE_STATE_FAIL), ("reset", BATTLE_STATE_RESET)] {
        assert_eq!(
            rig.run(
                Exploration,
                1,
                cmd::CHALLENGE_STATE_UPDATE_REQ,
                &format!("ch-s-{tag}"),
                &step(BATTLE_STATE_START, 0),
            )
            .await
            .reply
            .status,
            OK
        );
        assert_eq!(
            rig.run(
                Exploration,
                1,
                cmd::CHALLENGE_STATE_UPDATE_REQ,
                &format!("ch-m-{tag}"),
                &step(mid, 0),
            )
            .await
            .reply
            .status,
            OK
        );
        assert_eq!(
            rig.run(
                Exploration,
                1,
                cmd::CHALLENGE_STATE_UPDATE_REQ,
                &format!("ch-f-{tag}"),
                &step(BATTLE_STATE_FINISH, 20_000),
            )
            .await
            .reply
            .status,
            not_eligible_status()
        );
    }

    // 3. START -> CLOSE -> START (at 121s) -> FINISH (at 141s, client 20s) => 20s, 3 stars!
    rig.clock.tick_ms.store(121_000, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-s2",
            &step(BATTLE_STATE_START, 0),
        )
        .await
        .reply
        .status,
        OK
    );
    rig.clock.tick_ms.store(141_000, Ordering::SeqCst);
    let f_ok = rig
        .run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-f2",
            &step(BATTLE_STATE_FINISH, 20_000),
        )
        .await;
    assert_repeated(
        &f_ok,
        &rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-f2",
            &step(BATTLE_STATE_FINISH, 20_000),
        )
        .await,
    );
    let data = pb::ChallengeStateUpdateRsp::decode(f_ok.reply.payload.as_slice())
        .unwrap()
        .challenge_data
        .unwrap();
    assert_eq!((data.use_time, data.star), (20_000, 3));

    // 4. Restart mid-run: DB state is START, in-memory start cleared -> uses client use_time.
    rig.clock.tick_ms.store(200_000, Ordering::SeqCst);
    assert_eq!(
        rig.run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-s3",
            &step(BATTLE_STATE_START, 0),
        )
        .await
        .reply
        .status,
        OK
    );
    rig.clock.tick_clock_id.fetch_add(1, Ordering::SeqCst);
    rig.clock.tick_ms.store(500_000, Ordering::SeqCst);
    let f_restart = rig
        .run(
            Exploration,
            1,
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            "ch-f3",
            &step(BATTLE_STATE_FINISH, 15_000),
        )
        .await;
    assert_eq!(f_restart.reply.status, OK);
    let data = pb::ChallengeStateUpdateRsp::decode(f_restart.reply.payload.as_slice())
        .unwrap()
        .challenge_data
        .unwrap();
    assert_eq!((data.use_time, data.star), (15_000, 3));
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_round2_legacy_state_derives_progress_without_double_count() {
    use lh_application::handlers::{
        combat_and_dungeon::{CombatDungeonRepository, FlagBattleRow},
        exploration::{ChallengeRiddleRow, CollectionItemRow},
        progression::QuestRow,
    };
    use lh_domain::progress_fact::ProgressEvent;

    let rig = Rig::new(load_cn_catalog(), 1_775_100_000_000, 500).await;
    let now = rig.clock.unix_seconds();

    // Seed raw persisted state directly WITHOUT firing progress_engine events
    // and WITHOUT inserting any rows into player_achievements.
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_area(
        PLAYER,
        &AreaRow {
            area_id: 1001,
            state: 1,
            level: 1,
        },
    )
    .await
    .unwrap();
    tx.upsert_area(
        PLAYER,
        &AreaRow {
            area_id: 2002,
            state: 1,
            level: 2,
        },
    )
    .await
    .unwrap();
    // cond=11 (Scenic) & cond=142 (BeautifulScenicNum x5)
    for sid in [1004_u32, 1001, 1003, 1002, 2003] {
        tx.upsert_flag_battle(
            PLAYER,
            &FlagBattleRow {
                battle_id: sid,
                mission_type: 1,
                state: 1,
                finish_times: 1,
                voice_id: 0,
            },
            now,
        )
        .await
        .unwrap();
    }
    // cond=12..17 (CollectFile..CollectData) & cond=141 (DeliveryPointNum x10)
    // Area 1001: 10101015 (file), 10201013 (item), 10401012 (tape), 10501010 (portal),
    //            10601006/10601019/10601017 (data x3)
    // Area 2002: 10102031 (file -> mission 20212)
    // Portals (collection_type=5): 10501001..=10501010 (10 portals)
    for (col_type, iid) in [
        (1_u32, 10101015_u32),
        (2, 10201013),
        (3, 10353009),
        (4, 10401012),
        (6, 10601006),
        (6, 10601019),
        (6, 10601017),
        (1, 10102031),
    ] {
        tx.upsert_collection(
            PLAYER,
            &CollectionItemRow {
                collection_type: col_type,
                item_id: iid,
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    for pid in 10501001_u32..=10501010 {
        tx.upsert_collection(
            PLAYER,
            &CollectionItemRow {
                collection_type: 5,
                item_id: pid,
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    // cond=18 (Challenge) & cond=19 (Riddle) & cond=118 (Riddle0)
    tx.upsert_challenge_or_riddle(
        PLAYER,
        "challenge",
        &ChallengeRiddleRow {
            entry_id: 400_001,
            state: BATTLE_STATE_FINISH,
            star: 3,
            is_win: false,
            ..Default::default()
        },
        now,
    )
    .await
    .unwrap();
    tx.upsert_challenge_or_riddle(
        PLAYER,
        "riddle",
        &ChallengeRiddleRow {
            entry_id: 300_002,
            state: BATTLE_STATE_FINISH,
            is_win: true,
            ..Default::default()
        },
        now,
    )
    .await
    .unwrap();
    // cond=136 (CompleteATask: 101097, 102141) & cond=162 (FinishSideQuestNum x3)
    for (qid, qtype) in [
        (101_097_u32, 1_i32),
        (102_141, 1),
        (301_011, 2),
        (301_012, 2),
        (301_013, 2),
    ] {
        tx.upsert_quest(
            PLAYER,
            &QuestRow {
                quest_id: qid,
                quest_type: qtype,
                status: 3,
                complete_count: 1,
                bonus_times: 0,
                activity_id: 0,
                conditions: Vec::new(),
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    // 1. AREA_ACHIEVE_LIST_RSP returns state-derived counts even though player_achievements is empty.
    let area1_list_out = rig
        .run(
            Exploration,
            1,
            cmd::AREA_ACHIEVE_LIST_REQ,
            "r2-list-1001",
            &pb::AreaAchieveListReq { area_id: 1001 },
        )
        .await;
    assert_eq!(area1_list_out.reply.status, OK);
    let area1_map: BTreeMap<u32, u64> =
        pb::AreaAchieveListRsp::decode(area1_list_out.reply.payload.as_slice())
            .unwrap()
            .achieves
            .into_iter()
            .map(|a| (a.achieve_id, a.count))
            .collect();
    assert_eq!(area1_map.get(&10111), Some(&1)); // cond=11
    assert_eq!(area1_map.get(&10112), Some(&1)); // cond=13
    assert_eq!(area1_map.get(&10113), Some(&1)); // cond=19
    assert_eq!(area1_map.get(&10121), Some(&1)); // cond=12
    assert_eq!(area1_map.get(&10122), Some(&3)); // cond=17
    assert_eq!(area1_map.get(&10123), Some(&1)); // cond=18
    assert_eq!(area1_map.get(&10132), Some(&1)); // cond=15
    assert_eq!(area1_map.get(&10133), Some(&2)); // cond=16 (10501002 & 10501010)

    let area2_list_out = rig
        .run(
            Exploration,
            1,
            cmd::AREA_ACHIEVE_LIST_REQ,
            "r2-list-2002",
            &pb::AreaAchieveListReq { area_id: 2002 },
        )
        .await;
    assert_eq!(area2_list_out.reply.status, OK);
    let area2_map: BTreeMap<u32, u64> =
        pb::AreaAchieveListRsp::decode(area2_list_out.reply.payload.as_slice())
            .unwrap()
            .achieves
            .into_iter()
            .map(|a| (a.achieve_id, a.count))
            .collect();
    assert_eq!(area2_map.get(&20212), Some(&1)); // Area 2002 Lv.1 mission

    let area1003_out = rig
        .run(
            Exploration,
            1,
            cmd::AREA_ACHIEVE_LIST_REQ,
            "r2-list-1003001",
            &pb::AreaAchieveListReq { area_id: 1003001 },
        )
        .await;
    assert_eq!(area1003_out.reply.status, OK);
    let area1003_map: BTreeMap<u32, u64> =
        pb::AreaAchieveListRsp::decode(area1003_out.reply.payload.as_slice())
            .unwrap()
            .achieves
            .into_iter()
            .map(|a| (a.achieve_id, a.count))
            .collect();
    assert_eq!(area1003_map.get(&10030132), Some(&1)); // cond=14 (collect_book_i_d)

    // 2. AREA_LEVEL_UP_REQ succeeds from legacy state and 1906 returns derived counts for Lv.2.
    let up_out = rig
        .run(
            Exploration,
            1,
            cmd::AREA_LEVEL_UP_REQ,
            "r2-up-1001",
            &pb::AreaLevelUpReq { area_id: 1001 },
        )
        .await;
    assert_eq!(up_out.reply.status, OK);
    let up_rsp = pb::AreaLevelUpRsp::decode(up_out.reply.payload.as_slice()).unwrap();
    assert_eq!(up_rsp.area.as_ref().unwrap().level, 2);
    let lv2_map: BTreeMap<u32, u64> = up_rsp
        .achieves
        .into_iter()
        .map(|a| (a.achieve_id, a.count))
        .collect();
    assert_eq!(lv2_map.get(&10121), Some(&1));
    assert_eq!(lv2_map.get(&10122), Some(&3));
    assert_eq!(lv2_map.get(&10123), Some(&1));

    // 3. Picking up a 2nd and 3rd collect_file_i_d for Area 1001 must NOT double-count 10131 (1 -> 2 -> 3).
    for (idx, item_id, expected) in [(2, 10101016_u32, 2_u64), (3, 10101010, 3)] {
        let mut tx = rig.store.begin().await.unwrap();
        tx.upsert_collection(
            PLAYER,
            &CollectionItemRow {
                collection_type: 1,
                item_id,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        let ctx = CommandContext {
            store: &rig.store,
            player: PLAYER,
            room: lh_domain::scene::SceneRoom {
                scene_id: 1,
                channel_id: 1,
                channel_label: 1,
                garden_owner: None,
            },
            scene_entered_at: None,
            garden_access: lh_application::layout::GardenAccessContext::Outside,
            request_key: "pick",
            dungeon_return: None,
            catalog: &rig.catalog.0,
            clock: &rig.clock,
        };
        lh_application::progress_engine::consume(
            &mut tx,
            &ctx,
            &format!("r2-pick-{idx}"),
            vec![ProgressEvent::CollectiblePickedUp {
                scene_id: 1,
                item_id,
                collection_type: 1,
            }],
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let check = rig
            .run(
                Exploration,
                1,
                cmd::AREA_ACHIEVE_LIST_REQ,
                &format!("r2-list-after-{idx}"),
                &pb::AreaAchieveListReq { area_id: 1001 },
            )
            .await;
        let map: BTreeMap<u32, u64> =
            pb::AreaAchieveListRsp::decode(check.reply.payload.as_slice())
                .unwrap()
                .achieves
                .into_iter()
                .map(|a| (a.achieve_id, a.count))
                .collect();
        assert_eq!(map.get(&10131), Some(&expected));
    }

    // 4. ActivityQuest rewards for 136, 140, 141, 142, 162, 139, 118 succeed from legacy state.
    for aid in [
        80100305_u32, // cond=136 (101097)
        80100505,     // cond=136 (102141)
        80100609,     // cond=140 (area level up >= 1)
        80100506,     // cond=141 (10 portals)
        80100608,     // cond=142 (5 scenics)
        80100705,     // cond=162 (3 side quests)
        80100207,     // cond=139 (area unlocked >= 1)
        80100107,     // cond=118 (riddle >= 1)
    ] {
        let out = rig
            .run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_QUEST_REWARD_REQ,
                &format!("r2-aq-{aid}"),
                &pb::ActivityQuestRewardReq {
                    activity_id: 1001,
                    param: aid,
                    is_progress: false,
                },
            )
            .await;
        assert_eq!(
            out.reply.status, OK,
            "legacy state should satisfy ActivityQuest achieve {aid}"
        );
    }
    let _ = <SqliteStore as ActivitiesReader>::list_activity_states(&rig.store, PLAYER, 1001).await;
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_round2_daily_regular_resets_condition_each_day() {
    use lh_application::handlers::events_and_activities::collect_activity_achieves_tx;
    use lh_domain::progress_fact::ProgressEvent;

    let day1_sec = lh_catalog::parse_cn_datetime("2026-03-26 12:00:00").unwrap();
    // Monster 1204 comes back after the sixteen of the list.
    let day2_sec = lh_catalog::parse_cn_datetime("2026-04-11 12:00:00").unwrap();
    let rig = Rig::new(load_cn_catalog(), day1_sec * 1_000, 600).await;
    let item102_0 = rig.balance(102).await;

    let emit_event = |key: &str, event: ProgressEvent| {
        let rig = &rig;
        let key = key.to_owned();
        async move {
            let mut tx = rig.store.begin().await.unwrap();
            let ctx = CommandContext {
                store: &rig.store,
                player: PLAYER,
                room: lh_domain::scene::SceneRoom {
                    scene_id: 1,
                    channel_id: 1,
                    channel_label: 1,
                    garden_owner: None,
                },
                scene_entered_at: None,
                garden_access: lh_application::layout::GardenAccessContext::Outside,
                request_key: &key,
                dungeon_return: None,
                catalog: &rig.catalog.0,
                clock: &rig.clock,
            };
            let delta = lh_application::progress_engine::consume(&mut tx, &ctx, &key, vec![event])
                .await
                .unwrap();
            tx.commit().await.unwrap();
            delta
        }
    };
    let kill_event = || ProgressEvent::MonsterKilled {
        scene_id: 1,
        dungeon_id: None,
        monster_id: 1204,
    };
    let daily_quest_event = || ProgressEvent::QuestClaimed { quest_id: 500101 };

    // Day 1: kill monster 1204 -> daily count is 1, claim 260326130 / pool_type 4 / 80509101 succeeds.
    let d1 = emit_event("r2-day1-kill", kill_event()).await;
    assert!(
        d1.achieves
            .iter()
            .any(|a| a.achieve_id == 80509101 && a.count == 1),
        "Day 1 ACHIEVE_NOTICE must report count=1"
    );
    let req = pb::ActivityRegularRewardReq {
        activity_id: 260326130,
        param: 80509101,
        pool_type: 4,
    };
    let c1 = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day1-claim",
            &req,
        )
        .await;
    assert_eq!(c1.reply.status, OK);
    assert_eq!(rig.balance(102).await, item102_0 + 30);

    // Day 1: daily quest 500101 (new_type=4) -> 100303 / pool_type 1 / 80400601 (cond=84) count is 1, claim succeeds.
    // 100303 was open 2025-05-16..2025-05-29; test inside its open window.
    let may20_sec = lh_catalog::parse_cn_datetime("2025-05-20 12:00:00").unwrap();
    let may21_sec = lh_catalog::parse_cn_datetime("2025-05-21 12:00:00").unwrap();
    rig.clock.unix_ms.store(may20_sec * 1_000, Ordering::SeqCst);
    let d1_dq = emit_event("r2-day1-dq", daily_quest_event()).await;
    assert!(
        d1_dq
            .achieves
            .iter()
            .any(|a| a.achieve_id == 80400601 && a.count == 1),
        "Day 1 ACHIEVE_NOTICE must report 80400601 count=1"
    );
    let req_dq = pb::ActivityRegularRewardReq {
        activity_id: 100303,
        param: 80400601,
        pool_type: 1,
    };
    let c1_dq = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day1-dq-claim",
            &req_dq,
        )
        .await;
    assert_eq!(c1_dq.reply.status, OK);

    // Day 2 for 100303 (2025-05-21 after 05:00 UTC+8 rollover): claiming before redoing quest is rejected!
    rig.clock.unix_ms.store(may21_sec * 1_000, Ordering::SeqCst);
    let c2_dq_early = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day2-dq-early",
            &req_dq,
        )
        .await;
    assert_eq!(c2_dq_early.reply.status, not_eligible_status());
    let d2_dq = emit_event("r2-day2-dq", daily_quest_event()).await;
    assert!(
        d2_dq
            .achieves
            .iter()
            .any(|a| a.achieve_id == 80400601 && a.count == 1),
        "Day 2 ACHIEVE_NOTICE must reset and report 80400601 count=1"
    );
    let c2_dq_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day2-dq-claim",
            &req_dq,
        )
        .await;
    assert_eq!(c2_dq_ok.reply.status, OK);

    // Day 2 for 260326130 (2026-04-11 after 05:00 UTC+8 rollover): count is 0 and claiming before redoing kill is rejected!
    rig.clock.unix_ms.store(day2_sec * 1_000, Ordering::SeqCst);
    let mut tx = rig.store.begin().await.unwrap();
    let day2_list =
        collect_activity_achieves_tx(&mut tx, &rig.catalog.0, PLAYER, day2_sec, day2_sec)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        day2_list
            .iter()
            .find(|a| a.achieve_id == 80509101)
            .map(|a| a.count),
        Some(0)
    );
    let c2_early = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day2-early",
            &req,
        )
        .await;
    assert_eq!(c2_early.reply.status, not_eligible_status());
    assert_eq!(rig.balance(102).await, item102_0 + 30);

    // Day 2 redo: kill monster 1204 again -> count is 1 (not 2), claim succeeds!
    let d2 = emit_event("r2-day2-kill", kill_event()).await;
    assert!(
        d2.achieves
            .iter()
            .any(|a| a.achieve_id == 80509101 && a.count == 1),
        "Day 2 ACHIEVE_NOTICE must reset and report count=1"
    );
    let c2_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r2-day2-claim",
            &req,
        )
        .await;
    assert_eq!(c2_ok.reply.status, OK);
    assert_eq!(rig.balance(102).await, item102_0 + 60);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_round3_boot_and_live_activity_notices_and_gift_login_days() {
    use lh_application::{
        ProvisionPlayer, canonical::seed_profile, handlers::progression::QuestRow,
        ports::OsUidRandom,
    };
    use lh_domain::progress_fact::ProgressEvent;
    use lh_types::UidTier;
    use std::sync::Arc;

    let day1_sec = lh_catalog::parse_cn_datetime("2026-03-27 12:00:00").unwrap();
    let day2_sec = lh_catalog::parse_cn_datetime("2026-03-28 12:00:00").unwrap();
    let day3_sec = lh_catalog::parse_cn_datetime("2026-03-29 12:00:00").unwrap();
    let clock = Arc::new(TestClock::new(day2_sec * 1_000, 700));
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("round3_cn.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-03-28T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "Round3Cn".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    // Seed legacy state WITHOUT player_achievements:
    // - quest 101097 finished (drives 80100305, cond=136)
    // - character 101001 at level 20 (drives 80100101, cond=79)
    // - Day 1 login day recorded (so booting on Day 2 yields 2 login days for ActivityGift 3001)
    store
        .record_login_day(PLAYER, lh_domain::economy::cn_day_number(day1_sec))
        .await
        .unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.upsert_quest(
        PLAYER,
        &QuestRow {
            quest_id: 101_097,
            quest_type: 1,
            status: 3,
            complete_count: 1,
            bonus_times: 0,
            activity_id: 0,
            conditions: Vec::new(),
        },
    )
    .await
    .unwrap();
    tx.update_character_level(PLAYER, 101_001, 20, 0, 20, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(load_cn_catalog()),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    async fn collect_boot_notices(
        client: &mut Client,
    ) -> (Vec<pb::Achieve>, Vec<pb::ActivityGiftDataNotice>) {
        let (pkt, seq) = client.counters.next(cmd::PLAYER_PING_REQ);
        client
            .socket
            .send(Frame::message(
                cmd::PLAYER_PING_REQ,
                pkt,
                seq,
                &pb::PlayerPingReq::default(),
            ))
            .await
            .unwrap();
        let mut achieves = Vec::new();
        let mut gifts = Vec::new();
        let mut marked = false;
        loop {
            let f = client.next().await;
            match f.msg_id() {
                cmd::PLAYER_PING_RSP => break,
                cmd::ACTIVITY_QUEST_DATA_NOTICE | cmd::ACTIVITY_REGULAR_DATA_NOTICE => {
                    marked = true;
                }
                cmd::ACHIEVE_NOTICE => {
                    assert!(!marked, "the count of a task clears its claimed mark");
                    let n: pb::AchieveNotice = f.decode_message().unwrap();
                    achieves.extend(n.achieves);
                }
                cmd::ACTIVITY_GIFT_DATA_NOTICE => {
                    gifts.push(f.decode_message().unwrap());
                }
                _ => {}
            }
        }
        (achieves, gifts)
    }

    async fn send_rpc_drain<R: Message + Default>(
        client: &mut Client,
        req_id: MsgId,
        rsp_id: MsgId,
        req: &impl Message,
    ) -> R {
        let (pkt, seq) = client.counters.next(req_id);
        client
            .socket
            .send(Frame::message(req_id, pkt, seq, req))
            .await
            .unwrap();
        loop {
            let f = client.next().await;
            if f.msg_id() == rsp_id {
                return f.decode_message().unwrap();
            }
        }
    }

    // 1. Boot on Day 2: 1720 includes derived 80100305=1 & 80100101=1, leaves out tasks with no progress,
    //    and 2124 reports 2 login days for 80300102 which can be claimed over TCP.
    let (mut client, ..) = boot_client(addr).await;
    let (boot1_ach, boot1_gift) = collect_boot_notices(&mut client).await;
    let find_ach =
        |list: &[pb::Achieve], id: u32| list.iter().find(|a| a.achieve_id == id).map(|a| a.count);
    assert_eq!(find_ach(&boot1_ach, 80100305), Some(1));
    assert_eq!(find_ach(&boot1_ach, 80100101), Some(1));
    for untouched in [80100102_u32, 80100103, 80100307] {
        assert_eq!(
            find_ach(&boot1_ach, untouched),
            None,
            "{untouched} has no progress to report in 1720"
        );
    }
    let gift_80300102 = boot1_gift
        .iter()
        .flat_map(|g| g.quest_info_lst.iter())
        .find(|a| a.achieve_id == 80300102)
        .map(|a| a.count);
    assert_eq!(gift_80300102, Some(2));
    let gift_rsp: pb::ActivityGiftRewardRsp = send_rpc_drain(
        &mut client,
        cmd::ACTIVITY_GIFT_REWARD_REQ,
        cmd::ACTIVITY_GIFT_REWARD_RSP,
        &pb::ActivityGiftRewardReq {
            activity_id: 3001,
            achieve_id: 80300102,
        },
    )
    .await;
    assert_eq!(gift_rsp.status, OK);

    // 2. Claim 1001 achieves (80100305 & 80100101) over TCP -> repeating progress & re-login omit them.
    for aid in [80100305_u32, 80100101] {
        let rsp: pb::ActivityQuestRewardRsp = send_rpc_drain(
            &mut client,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            cmd::ACTIVITY_QUEST_REWARD_RSP,
            &pb::ActivityQuestRewardReq {
                activity_id: 1001,
                param: aid,
                is_progress: false,
            },
        )
        .await;
        assert_eq!(rsp.status, OK);
    }

    let emit_consume = |key: &str, event: ProgressEvent| {
        let store = &store;
        let catalog = &catalog;
        let clock = &clock;
        let key = key.to_owned();
        async move {
            let mut tx = store.begin().await.unwrap();
            let ctx = CommandContext {
                store,
                player: PLAYER,
                room: lh_domain::scene::SceneRoom {
                    scene_id: 1,
                    channel_id: 1,
                    channel_label: 1,
                    garden_owner: None,
                },
                scene_entered_at: None,
                garden_access: lh_application::layout::GardenAccessContext::Outside,
                request_key: &key,
                dungeon_return: None,
                catalog: &catalog.0,
                clock: clock.as_ref(),
            };
            let delta = lh_application::progress_engine::consume(&mut tx, &ctx, &key, vec![event])
                .await
                .unwrap();
            tx.commit().await.unwrap();
            delta
        }
    };

    // Raise character level again -> CharacterGrowthUpdated must NOT re-emit claimed 80100101.
    let mut tx = store.begin().await.unwrap();
    tx.update_character_level(PLAYER, 101_001, 25, 0, 25, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let growth_delta = emit_consume(
        "r3-growth-repeat",
        ProgressEvent::CharacterGrowthUpdated {
            character_id: 101_001,
        },
    )
    .await;
    assert_eq!(find_ach(&growth_delta.achieves, 80100101), None);

    // 3. Daily regular 260326130 / 80509103 (pool_type=4): kill -> claim -> kill again omits 1720
    //    while counter still increments; same-day relogin sends the full count; Day 3 sends 0!
    let k1 = emit_consume(
        "r3-kill-1",
        ProgressEvent::MonsterKilled {
            scene_id: 1,
            dungeon_id: None,
            monster_id: 1009,
        },
    )
    .await;
    assert_eq!(find_ach(&k1.achieves, 80509103), Some(1));
    let reg_rsp: pb::ActivityRegularRewardRsp = send_rpc_drain(
        &mut client,
        cmd::ACTIVITY_REGULAR_REWARD_REQ,
        cmd::ACTIVITY_REGULAR_REWARD_RSP,
        &pb::ActivityRegularRewardReq {
            activity_id: 260326130,
            param: 80509103,
            pool_type: 4,
        },
    )
    .await;
    assert_eq!(reg_rsp.status, OK);

    let k2 = emit_consume(
        "r3-kill-2",
        ProgressEvent::MonsterKilled {
            scene_id: 1,
            dungeon_id: None,
            monster_id: 1009,
        },
    )
    .await;
    assert_eq!(find_ach(&k2.achieves, 80509103), None);
    let mut tx = store.begin().await.unwrap();
    let today_count = tx
        .bp_progress(
            PLAYER,
            lh_application::progress_engine::daily_regular_scope(
                lh_domain::economy::cn_day_number(day2_sec),
            ),
            80509103,
        )
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(today_count, 2);

    // Reconnect on same day (Day 2): claimed tasks come with a full count, or the client shows them
    // as not done.
    drop(client);
    let (mut client2, ..) = boot_client(addr).await;
    let (boot2_ach, _) = collect_boot_notices(&mut client2).await;
    for claimed in [80100305, 80100101, 80509103] {
        assert!(find_ach(&boot2_ach, claimed) >= Some(1), "{claimed}");
    }

    // Advance to Day 3 (after 05:00 UTC+8 rollover): reconnect sends 80509103 with count=0!
    drop(client2);
    clock.unix_ms.store(day3_sec * 1_000, Ordering::SeqCst);
    let (mut client3, ..) = boot_client(addr).await;
    let (boot3_ach, boot3_gift) = collect_boot_notices(&mut client3).await;
    assert_eq!(find_ach(&boot3_ach, 80509103), Some(0));
    assert!(find_ach(&boot3_ach, 80100305) >= Some(1));
    let gift_day3 = boot3_gift
        .iter()
        .flat_map(|g| g.quest_info_lst.iter())
        .find(|a| a.achieve_id == 80300102)
        .map(|a| a.count);
    assert_eq!(gift_day3, Some(3));

    drop(client3);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_01_scenic_id_does_not_leak_to_colliding_area_and_ignores_stale_row() {
    use lh_application::handlers::combat_and_dungeon::CombatAndDungeon;

    let now_ms = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let rig = Rig::new(load_cn_catalog(), now_ms, 801).await;
    for area_id in [1001_u32, 1002_u32] {
        let mut tx = rig.store.begin().await.unwrap();
        tx.upsert_area(
            PLAYER,
            &AreaRow {
                area_id,
                state: 1,
                level: 1,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    // Complete scenic 1001 (belongs to area 1002, collides with area 1001 which owns scenic 1004).
    let out1 = rig
        .run(
            CombatAndDungeon,
            1,
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            "r4-scenic-1001",
            &pb::FlagBattleStateUpdateReq {
                battle_id: 1001,
                mission_type: pb::EMissionType::ScenicSpot as i32,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(out1.reply.status, OK);

    let area_count = |area_id: u32, ach_id: u32| {
        let rig = &rig;
        async move {
            let out = rig
                .run(
                    Exploration,
                    1,
                    cmd::AREA_ACHIEVE_LIST_REQ,
                    &format!("r4-alist-{area_id}-{ach_id}"),
                    &pb::AreaAchieveListReq { area_id },
                )
                .await;
            assert_eq!(out.reply.status, OK);
            pb::AreaAchieveListRsp::decode(out.reply.payload.as_slice())
                .unwrap()
                .achieves
                .into_iter()
                .find(|a| a.achieve_id == ach_id)
                .map(|a| a.count)
        }
    };
    assert_eq!(area_count(1002, 10211).await, Some(1));
    assert_eq!(
        area_count(1001, 10111).await,
        Some(0),
        "completing scenic 1001 (owned by area 1002) must NOT credit area 1001 achieve 10111"
    );

    // Seed stale legacy row claiming 10111 is finished even though scenic 1004 is NOT completed.
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 10111,
            count: 1,
            finished: true,
            finish_time: rig.clock.unix_seconds(),
            rewarded: false,
        },
    )
    .await
    .unwrap();
    let eff = lh_application::progress_engine::effective_achieve_count(
        &mut tx,
        &rig.catalog.0,
        PLAYER,
        10111,
        lh_application::progress_engine::AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    let sat = lh_application::progress_engine::is_achieve_satisfied(
        &mut tx,
        &rig.catalog.0,
        PLAYER,
        10111,
        lh_application::progress_engine::AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(eff, 0, "cond=11 must ignore stale stored count");
    assert!(!sat, "cond=11 must ignore stale stored finished flag");
    assert_eq!(area_count(1001, 10111).await, Some(0));

    // Completing area 1001's real scenic spot 1004 satisfies 10111.
    let out2 = rig
        .run(
            CombatAndDungeon,
            1,
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            "r4-scenic-1004",
            &pb::FlagBattleStateUpdateReq {
                battle_id: 1004,
                mission_type: pb::EMissionType::ScenicSpot as i32,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(out2.reply.status, OK);
    assert_eq!(area_count(1001, 10111).await, Some(1));
    let mut tx = rig.store.begin().await.unwrap();
    let sat_after = lh_application::progress_engine::is_achieve_satisfied(
        &mut tx,
        &rig.catalog.0,
        PLAYER,
        10111,
        lh_application::progress_engine::AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert!(sat_after);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_02_furniture_count_uses_placed_piece_count_not_layout_score() {
    use lh_application::{
        ProvisionPlayer, canonical::seed_profile, layout::LayoutEdit, ports::OsUidRandom,
    };
    use lh_types::UidTier;

    let now_ms = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let clock = TestClock::new(now_ms, 802);
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("r4_02.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-11-01T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "R4Furn".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    // Brand-new seeded profile starts with 0 placed furniture pieces.
    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.garden_furniture_count(PLAYER).await.unwrap(), 0);

    // Grant and place 1 high-point furniture piece (5041006 -> home_item_point_num = 381).
    lh_application::handlers::item_ops::grant_items(&mut tx, &catalog.0, PLAYER, &[(5_041_006, 1)])
        .await
        .unwrap();
    let _ = tx
        .claim(PLAYER, "r4-place-1", "place", b"{}")
        .await
        .unwrap();
    tx.edit_layout(
        PLAYER,
        "r4-place-1",
        LayoutEdit::Place(
            lh_domain::Placement::new(
                lh_types::FurnitureInstanceId(1),
                lh_types::ItemTemplateId(5_041_006),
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

    let mut tx = store.begin().await.unwrap();
    let derived = lh_application::progress_engine::derived_achieve_count(
        &mut tx,
        &catalog.0,
        PLAYER,
        80100610, // cond=129, count_param=3
        lh_application::progress_engine::AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    let eff = lh_application::progress_engine::effective_achieve_count(
        &mut tx,
        &catalog.0,
        PLAYER,
        80100610,
        lh_application::progress_engine::AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        derived,
        Some(1),
        "derived cond=129 must count placed pieces (1), not layout score (381)"
    );
    assert_eq!(eff, 1);

    let ctx = CommandContext {
        store: &store,
        player: PLAYER,
        room: lh_domain::scene::SceneRoom {
            scene_id: 1,
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        },
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        request_key: "r4-claim-80100610",
        dungeon_return: None,
        catalog: &catalog.0,
        clock: &clock,
    };
    let payload = pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: 80100610,
        is_progress: false,
    }
    .encode_to_vec();
    let out = EventsAndActivities
        .handle(
            &ctx,
            &InboundCommand {
                msg_id: cmd::ACTIVITY_QUEST_REWARD_REQ,
                packet_id: 1,
                cs_seq_id: 1,
                payload: &payload,
            },
        )
        .await
        .unwrap();
    assert_eq!(out.reply.status, not_eligible_status());
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_03_spending_items_preserves_cond2_get_item_eligibility() {
    use lh_application::{
        ProvisionPlayer, canonical::seed_profile,
        handlers::economy_and_inventory::EconomyAndInventory, ports::OsUidRandom,
    };
    use lh_domain::progress_fact::ProgressEvent;
    use lh_types::UidTier;

    // 2026-03-26: ActivityRegular 260326130 is open and grants 30x item 102 (Starstone) for 80509101.
    let mar26_ms = lh_catalog::parse_cn_datetime("2026-03-26 12:00:00").unwrap() * 1_000;
    let clock = TestClock::new(mar26_ms, 803);
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("r4_03.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-03-26T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "R4Cond2".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    let bal102 = async || {
        store
            .read_test_stackable_balance(PLAYER, 102)
            .await
            .unwrap()
    };
    let run_rpc = |handler: &str, id: MsgId, key: &str, payload: Vec<u8>| {
        let store = &store;
        let catalog = &catalog;
        let clock = &clock;
        let handler = handler.to_owned();
        let key = key.to_owned();
        async move {
            let ctx = CommandContext {
                store,
                player: PLAYER,
                room: lh_domain::scene::SceneRoom {
                    scene_id: 1,
                    channel_id: 1,
                    channel_label: 1,
                    garden_owner: None,
                },
                scene_entered_at: None,
                garden_access: lh_application::layout::GardenAccessContext::Outside,
                request_key: &key,
                dungeon_return: None,
                catalog: &catalog.0,
                clock,
            };
            let frame = InboundCommand {
                msg_id: id,
                packet_id: 1,
                cs_seq_id: 1,
                payload: &payload,
            };
            if handler == "economy" {
                EconomyAndInventory.handle(&ctx, &frame).await.unwrap()
            } else {
                EventsAndActivities.handle(&ctx, &frame).await.unwrap()
            }
        }
    };
    assert_eq!(bal102().await, 0);

    // Earn monster kill -> claim 80509101 -> receives 30x Starstone (102) via real gameplay reward path.
    let mut tx = store.begin().await.unwrap();
    let ctx = CommandContext {
        store: &store,
        player: PLAYER,
        room: lh_domain::scene::SceneRoom {
            scene_id: 1,
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        },
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        request_key: "r4-03-kill",
        dungeon_return: None,
        catalog: &catalog.0,
        clock: &clock,
    };
    lh_application::progress_engine::consume(
        &mut tx,
        &ctx,
        "r4-03-kill",
        vec![ProgressEvent::MonsterKilled {
            scene_id: 1,
            dungeon_id: None,
            monster_id: 1204,
        }],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let reg_req = pb::ActivityRegularRewardReq {
        activity_id: 260326130,
        param: 80509101,
        pool_type: 4,
    };
    let earn = run_rpc(
        "events",
        cmd::ACTIVITY_REGULAR_REWARD_REQ,
        "r4-03-earn",
        reg_req.encode_to_vec(),
    )
    .await;
    assert_eq!(earn.reply.status, OK);
    assert_eq!(bal102().await, 30);

    // Replay of earning request must NOT double-increment cond=2 counter.
    let earn_replay = run_rpc(
        "events",
        cmd::ACTIVITY_REGULAR_REWARD_REQ,
        "r4-03-earn",
        reg_req.encode_to_vec(),
    )
    .await;
    assert_repeated(&earn, &earn_replay);

    let mut tx = store.begin().await.unwrap();
    let stored_after_earn = tx
        .get_achieve(PLAYER, 80100105)
        .await
        .unwrap()
        .map_or(0, |r| r.count);
    tx.rollback().await.unwrap();
    assert_eq!(
        stored_after_earn, 30,
        "earning 30 Starstone via ActivityRegular must record ItemReceived count=30 once (not 60, not 0)"
    );

    // Spend all 30 Starstone via BUY_GAME_COIN_REQ (6 coins * 5 Starstone = 30 Starstone).
    let spend = run_rpc(
        "economy",
        cmd::BUY_GAME_COIN_REQ,
        "r4-03-spend",
        pb::BuyGameCoinReq { buy_count: 6 }.encode_to_vec(),
    )
    .await;
    assert_eq!(spend.reply.status, OK);
    assert!(bal102().await < 10);

    // 80100105 (cond=2, param=[102], count_param=10) must STILL be satisfied and claimable!
    let claim = run_rpc(
        "events",
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        "r4-03-claim",
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 80100105,
            is_progress: false,
        }
        .encode_to_vec(),
    )
    .await;
    assert_eq!(
        claim.reply.status, OK,
        "spending earned Starstone must not lose 80100105 (cond=2) reward eligibility"
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_04_challenge_timer_survives_scene_leave_and_reconnect() {
    use lh_application::{ProvisionPlayer, canonical::seed_profile, ports::OsUidRandom};
    use lh_types::UidTier;
    use std::sync::Arc;

    let now_ms = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let clock = Arc::new(TestClock::new(now_ms, 804));
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("r4_04.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-11-01T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "R4Chal".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_types::SceneId(1),
            utc,
        },
    )
    .await
    .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(load_cn_catalog()),
            credential: Some(credential()),
            host_clock: Some(clock.clone()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });

    async fn send_rpc_drain<R: Message + Default>(
        client: &mut Client,
        req_id: MsgId,
        rsp_id: MsgId,
        req: &impl Message,
    ) -> R {
        let (pkt, seq) = client.counters.next(req_id);
        client
            .socket
            .send(Frame::message(req_id, pkt, seq, req))
            .await
            .unwrap();
        loop {
            let f = client.next().await;
            if f.msg_id() == rsp_id {
                return f.decode_message().unwrap();
            }
        }
    }

    let (mut client, ..) = boot_client(addr).await;
    // Challenge 100001: scene=1, timers=[90, 40, 35]. Start at tick 1_000 ms.
    clock.tick_ms.store(1_000, Ordering::SeqCst);
    let s_rsp: pb::ChallengeStateUpdateRsp = send_rpc_drain(
        &mut client,
        cmd::CHALLENGE_STATE_UPDATE_REQ,
        cmd::CHALLENGE_STATE_UPDATE_RSP,
        &pb::ChallengeStateUpdateReq {
            challenge_id: 100_001,
            battle_state: BATTLE_STATE_START,
            use_time: 0,
        },
    )
    .await;
    assert_eq!(s_rsp.status, OK);

    // Leave scene 1 -> scene 2, then log off and reconnect over TCP after 60s.
    let _tr: pb::ChangeSceneChannelRsp = send_rpc_drain(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        &pb::ChangeSceneChannelReq {
            scene_id: 2,
            ..Default::default()
        },
    )
    .await;
    let _off: pb::PlayerOfflineRsp = send_rpc_drain(
        &mut client,
        cmd::PLAYER_OFFLINE_REQ,
        cmd::PLAYER_OFFLINE_RSP,
        &pb::PlayerOfflineReq::default(),
    )
    .await;
    drop(client);

    clock.tick_ms.store(61_000, Ordering::SeqCst);
    let (mut client2, ..) = boot_client(addr).await;
    let _tr_back: pb::ChangeSceneChannelRsp = send_rpc_drain(
        &mut client2,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        &pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;

    // Submit forged 1_000 ms finish time -> server must enforce elapsed 60_000 ms (1 star, not 3!).
    let f_rsp: pb::ChallengeStateUpdateRsp = send_rpc_drain(
        &mut client2,
        cmd::CHALLENGE_STATE_UPDATE_REQ,
        cmd::CHALLENGE_STATE_UPDATE_RSP,
        &pb::ChallengeStateUpdateReq {
            challenge_id: 100_001,
            battle_state: BATTLE_STATE_FINISH,
            use_time: 1_000,
        },
    )
    .await;
    assert_eq!(f_rsp.status, OK);
    let data = f_rsp.challenge_data.unwrap();
    assert!(
        data.use_time >= 60_000 && data.star == 1,
        "challenge timer must survive scene leave and reconnect (got use_time={}, star={})",
        data.use_time,
        data.star
    );

    drop(client2);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_05_regular_legacy_pool_zero_claim_blocks_reclaim_and_notices() {
    use lh_application::handlers::events_and_activities::{
        collect_activity_achieves_tx, ensure_dessert_supply_daily_achieve_tx,
    };

    let day1_sec = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap();
    let day2_sec = lh_catalog::parse_cn_datetime("2026-11-02 12:00:00").unwrap();
    let today1 = lh_domain::economy::cn_day_number(day1_sec);
    let rig = Rig::new(load_cn_catalog(), day1_sec * 1_000, 805).await;

    // Seed legacy regular:0:... claims for daily 4008/80400801 and permanent 4002/80400201.
    let mut tx = rig.store.begin().await.unwrap();
    for (aid, sub_key) in [
        (4008_u32, "regular:0:80400801"),
        (4002_u32, "regular:0:80400201"),
    ] {
        tx.save_activity_tx(
            PLAYER,
            &ActivityStateRow {
                activity_id: aid,
                sub_key: sub_key.into(),
                progress: 1,
                claimed: true,
                data_json: "{}".into(),
                updated_at: day1_sec,
            },
        )
        .await
        .unwrap();
    }
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 80400201,
            count: 1,
            finished: true,
            finish_time: day1_sec,
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // 1. Direct claim requests must reject with AlreadyGotReward.
    let r4008 = pb::ActivityRegularRewardReq {
        activity_id: 4008,
        param: 80400801,
        pool_type: 1,
    };
    let r4002 = pb::ActivityRegularRewardReq {
        activity_id: 4002,
        param: 80400201,
        pool_type: 3,
    };
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-05-4008",
            &r4008,
        )
        .await
        .reply
        .status,
        pb::StatusCode::AlreadyGotReward as i32,
        "regular:0:80400801 must block claiming 4008/pool 1 on same day"
    );
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-05-4002",
            &r4002,
        )
        .await
        .reply
        .status,
        pb::StatusCode::AlreadyGotReward as i32,
        "regular:0:80400201 must block claiming permanent 4002/pool 3"
    );

    // 2. Wrong pool_type requests are still rejected with CfgNotFound.
    for pt in [0_u32, 2] {
        assert_eq!(
            rig.run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_REGULAR_REWARD_REQ,
                &format!("r4-05-badpt-{pt}"),
                &pb::ActivityRegularRewardReq {
                    activity_id: 4002,
                    param: 80400201,
                    pool_type: pt,
                },
            )
            .await
            .reply
            .status,
            pb::StatusCode::CfgNotFound as i32
        );
    }

    // 3. ensure_dessert_supply_daily_achieve_tx, collect_activity_achieves_tx, is_activity_achieve_claimed_tx agree.
    let mut tx = rig.store.begin().await.unwrap();
    let ds =
        ensure_dessert_supply_daily_achieve_tx(&mut tx, &rig.catalog.0, PLAYER, today1, day1_sec)
            .await
            .unwrap();
    assert!(
        ds.iter().any(|a| a.achieve_id == 80400801 && a.count == 1),
        "the client shows a claimed task as claimed only with its count"
    );
    let ach_4008 = tx.get_achieve(PLAYER, 80400801).await.unwrap().unwrap();
    assert!(ach_4008.rewarded);
    let collected =
        collect_activity_achieves_tx(&mut tx, &rig.catalog.0, PLAYER, day1_sec, day1_sec)
            .await
            .unwrap();
    for task in [80400801, 80400201] {
        let goal = u64::from(rig.catalog.0.achieve_count_param(task));
        assert!(
            collected
                .iter()
                .any(|a| a.achieve_id == task && a.count >= goal),
            "{task}"
        );
    }
    assert!(
        lh_application::progress_engine::is_activity_achieve_claimed_tx(
            &mut tx,
            &rig.catalog.0,
            PLAYER,
            80400801,
            day1_sec,
            today1,
        )
        .await
        .unwrap()
    );
    assert!(
        lh_application::progress_engine::is_activity_achieve_claimed_tx(
            &mut tx,
            &rig.catalog.0,
            PLAYER,
            80400201,
            day1_sec,
            today1,
        )
        .await
        .unwrap()
    );
    tx.rollback().await.unwrap();

    // 4. build_activity_regular_notice marks both is_reward=true.
    let notice =
        build_activity_regular_notice(&rig.store, &rig.catalog.0, PLAYER, day1_sec, day1_sec)
            .await
            .unwrap()
            .unwrap();
    let e4008 = notice.info.iter().find(|e| e.activity_id == 4008).unwrap();
    assert!(
        e4008
            .daily_achieve
            .iter()
            .any(|a| a.achieve_id == 80400801 && a.is_reward)
    );
    // The client marks claimed tasks from this list only.
    assert!(
        e4008
            .pool_achieve
            .iter()
            .any(|a| a.achieve_id == 80400801 && a.is_reward)
    );
    let e4002 = notice.info.iter().find(|e| e.activity_id == 4002).unwrap();
    assert!(
        e4002
            .pool_achieve
            .iter()
            .any(|a| a.achieve_id == 80400201 && a.is_reward)
    );

    // 5. Next CN day: record login day -> daily 4008 becomes claimable again; permanent 4002 stays AlreadyGotReward.
    rig.clock.unix_ms.store(day2_sec * 1_000, Ordering::SeqCst);
    rig.store
        .record_login_day(PLAYER, lh_domain::economy::cn_day_number(day2_sec))
        .await
        .unwrap();
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-05-4008-d2",
            &r4008,
        )
        .await
        .reply
        .status,
        OK
    );
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-05-4002-d2",
            &r4002,
        )
        .await
        .reply
        .status,
        pb::StatusCode::AlreadyGotReward as i32
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_06_closed_and_cfg_id_activity_claims_rejected_while_replay_works() {
    let feb20_sec = lh_catalog::parse_cn_datetime("2026-02-20 12:00:00").unwrap();
    let nov01_sec = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap();
    let nov15_sec = lh_catalog::parse_cn_datetime("2026-11-15 12:00:00").unwrap();
    let rig = Rig::new(load_cn_catalog(), feb20_sec * 1_000, 806).await;

    rig.store
        .record_login_day(PLAYER, lh_domain::economy::cn_day_number(feb20_sec))
        .await
        .unwrap();

    // During 260212110 (cfg_id=3006) open window: cfg_id 3006 rejected, act_id 260212110 succeeds.
    assert_ne!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-cfg",
            &pb::ActivityGiftRewardReq {
                activity_id: 3006,
                achieve_id: 80300601,
            },
        )
        .await
        .reply
        .status,
        OK,
        "gift reward must reject config ID 3006"
    );
    let gift_req = pb::ActivityGiftRewardReq {
        activity_id: 260212110,
        achieve_id: 80300601,
    };
    let gift_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-open",
            &gift_req,
        )
        .await;
    assert_eq!(gift_ok.reply.status, OK);

    // Move clock to 2026-11-01: 260212110, 3002, and 5075 are closed; 260815130 and 3001 are open.
    rig.clock.unix_ms.store(nov01_sec * 1_000, Ordering::SeqCst);
    rig.store
        .record_login_day(PLAYER, lh_domain::economy::cn_day_number(nov01_sec))
        .await
        .unwrap();

    // Replay of previously succeeded 260212110 request still returns exact recorded OK reply.
    let gift_replay = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-open",
            &gift_req,
        )
        .await;
    assert_repeated(&gift_ok, &gift_replay);

    // New request against closed 260212110 or 3002 must be rejected.
    assert_ne!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-closed",
            &pb::ActivityGiftRewardReq {
                activity_id: 260212110,
                achieve_id: 80300602,
            },
        )
        .await
        .reply
        .status,
        OK
    );
    assert_ne!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-3002",
            &pb::ActivityGiftRewardReq {
                activity_id: 3002,
                achieve_id: 80300201,
            },
        )
        .await
        .reply
        .status,
        OK
    );

    // Permanent gift 3001 still succeeds.
    assert_eq!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_GIFT_REWARD_REQ,
            "r4-06-gift-3001",
            &pb::ActivityGiftRewardReq {
                activity_id: 3001,
                achieve_id: 80300101,
            },
        )
        .await
        .reply
        .status,
        OK
    );

    // Closed ActivityRegular 5075 (closed 2025-11-10) must be rejected; open rerun 260815130 succeeds.
    let mut tx = rig.store.begin().await.unwrap();
    tx.add_bp_progress(
        PLAYER,
        lh_application::progress_engine::daily_regular_scope(lh_domain::economy::cn_day_number(
            nov01_sec,
        )),
        80507501,
        1,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_ne!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-06-reg-5075",
            &pb::ActivityRegularRewardReq {
                activity_id: 5075,
                param: 80507501,
                pool_type: 1,
            },
        )
        .await
        .reply
        .status,
        OK,
        "closed ActivityRegular 5075 must be rejected"
    );
    let reg_open_req = pb::ActivityRegularRewardReq {
        activity_id: 260815130,
        param: 80507501,
        pool_type: 1,
    };
    let reg_ok = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-06-reg-open",
            &reg_open_req,
        )
        .await;
    assert_eq!(reg_ok.reply.status, OK);

    // Advance past 2026-11-11 (260815130 closed): replay succeeds, new key rejected.
    rig.clock.unix_ms.store(nov15_sec * 1_000, Ordering::SeqCst);
    let reg_replay = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-06-reg-open",
            &reg_open_req,
        )
        .await;
    assert_repeated(&reg_ok, &reg_replay);
    assert_ne!(
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_REGULAR_REWARD_REQ,
            "r4-06-reg-closed",
            &reg_open_req,
        )
        .await
        .reply
        .status,
        OK
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r4_07_activity_quest_1001_stays_open_until_all_achieves_and_milestones_claimed() {
    use lh_application::handlers::events_and_activities::{
        build_activity_change_notice_for, build_activity_quest_notice, collect_activity_achieves_tx,
    };

    let now_sec = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap();
    let rig = Rig::new(load_cn_catalog(), now_sec * 1_000, 807).await;

    // Grant 105+ of item 6001 via claiming a subset of ActivityQuest 1001 tasks, leaving at least
    // one finished (80100101) and one unfinished (80100102) achieve unclaimed.
    let all_ids = rig.catalog.0.activity_quest_achieve_ids(1001);
    let mut tx = rig.store.begin().await.unwrap();
    let mut claimed_pts = 0_u32;
    for aid in &all_ids {
        if *aid == 80100101 || *aid == 80100102 {
            continue;
        }
        tx.save_activity_tx(
            PLAYER,
            &ActivityStateRow {
                activity_id: 1001,
                sub_key: format!("quest:{aid}"),
                progress: 1,
                claimed: true,
                data_json: "{}".into(),
                updated_at: now_sec,
            },
        )
        .await
        .unwrap();
        if let Some(pairs) = rig.catalog.0.activity_quest_achieve_rewards(1001, *aid) {
            for (item_id, num) in pairs {
                if item_id == 6001 {
                    claimed_pts += num;
                }
            }
        }
    }
    lh_application::handlers::item_ops::grant_items(
        &mut tx,
        &rig.catalog.0,
        PLAYER,
        &[(6001, claimed_pts)],
    )
    .await
    .unwrap();
    // Satisfy left-over tracked achieve 80100101 via character level 20.
    tx.update_character_level(PLAYER, 101, 20, 0, 20, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(claimed_pts >= 105, "claimed_pts={claimed_pts}");

    // Claim all 7 progress milestones (quest_progress:1..=7).
    let mut last_out = None;
    for idx in 1..=7_u32 {
        let out = rig
            .run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_QUEST_REWARD_REQ,
                &format!("r4-07-prog-{idx}"),
                &pb::ActivityQuestRewardReq {
                    activity_id: 1001,
                    param: idx,
                    is_progress: true,
                },
            )
            .await;
        assert_eq!(out.reply.status, OK);
        last_out = Some(out);
    }
    let last_out = last_out.unwrap();
    assert!(
        !last_out
            .notices
            .iter()
            .any(|n| n.msg_id == cmd::ACTIVITY_CHANGE_NOTICE),
        "must NOT emit ACTIVITY_CHANGE_NOTICE(is_open=false) while achieves remain unclaimed"
    );

    // 1982, 1990, and 1720 must STILL keep 1001 open and emit unclaimed tracked achieve 80100101.
    let open = build_activity_change_notice_for(&rig.store, &rig.catalog.0, PLAYER, now_sec)
        .await
        .unwrap()
        .unwrap();
    assert!(
        open.activity_id.contains(&1001),
        "1982 must still include 1001 while task achieves remain unclaimed"
    );
    let qn = build_activity_quest_notice(&rig.store, &rig.catalog.0, PLAYER, now_sec)
        .await
        .unwrap()
        .unwrap();
    assert!(
        qn.info.iter().any(|e| e.activity_id == 1001),
        "1990 must still include 1001 while task achieves remain unclaimed"
    );
    let mut tx = rig.store.begin().await.unwrap();
    let collected = collect_activity_achieves_tx(&mut tx, &rig.catalog.0, PLAYER, now_sec, now_sec)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(
        collected
            .iter()
            .any(|a| a.achieve_id == 80100101 && a.count >= 1),
        "1720 must still emit unclaimed tracked achieve 80100101"
    );

    // Now claim remaining 80100101 -> STILL open because 80100102 is unclaimed!
    let c_tracked = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "r4-07-tracked",
            &pb::ActivityQuestRewardReq {
                activity_id: 1001,
                param: 80100101,
                is_progress: false,
            },
        )
        .await;
    assert_eq!(c_tracked.reply.status, OK);
    assert!(
        !c_tracked
            .notices
            .iter()
            .any(|n| n.msg_id == cmd::ACTIVITY_CHANGE_NOTICE),
        "must NOT close 1001 while achieve 80100102 remains unclaimed"
    );

    // The last one, 80100102, asks for a breakthrough: it pays only after one, and then 1001 closes.
    let last = pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: 80100102,
        is_progress: false,
    };
    let claim_last = |key| {
        rig.run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            key,
            &last,
        )
    };
    let refused = claim_last("r4-07-too-early").await;
    assert_ne!(refused.reply.status, OK);
    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 80100102,
            count: 1,
            finished: true,
            finish_time: now_sec,
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let c_last = claim_last("r4-07-last").await;
    assert_eq!(c_last.reply.status, OK);
    assert!(
        c_last
            .notices
            .iter()
            .any(|n| n.msg_id == cmd::ACTIVITY_CHANGE_NOTICE),
        "must emit ACTIVITY_CHANGE_NOTICE(is_open=false) once all milestones AND achieves are claimed"
    );
    let open_after = build_activity_change_notice_for(&rig.store, &rig.catalog.0, PLAYER, now_sec)
        .await
        .unwrap();
    assert!(open_after.is_none_or(|n| !n.activity_id.contains(&1001)));
    let qn_after = build_activity_quest_notice(&rig.store, &rig.catalog.0, PLAYER, now_sec)
        .await
        .unwrap();
    assert!(qn_after.is_none_or(|n| !n.info.iter().any(|e| e.activity_id == 1001)));
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r5_01_bless_tree_unlock_101_11_emits_item_received_for_starstone_and_replays_once() {
    use lh_application::{
        ProvisionPlayer, canonical::seed_profile, handlers::ability_systems::AbilitySystems,
        handlers::economy_and_inventory::EconomyAndInventory, ports::OsUidRandom,
    };
    use lh_types::UidTier;

    let may09_ms = lh_catalog::parse_cn_datetime("2025-05-09 12:00:00").unwrap() * 1_000;
    let clock = TestClock::new(may09_ms, 901);
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("r5_01.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2025-05-09T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "R5Bless1".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    // Item 102 starts at 0; grant 10x item 125 to pay BlessTree node (101, 11) cost.
    let mut tx = store.begin().await.unwrap();
    lh_application::handlers::item_ops::grant_items(&mut tx, &catalog.0, PLAYER, &[(125, 10)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        store
            .read_test_stackable_balance(PLAYER, 102)
            .await
            .unwrap(),
        0
    );

    let run_rpc = |kind: &str, id: MsgId, key: &str, payload: Vec<u8>| {
        let store = &store;
        let catalog = &catalog;
        let clock = &clock;
        let kind = kind.to_owned();
        let key = key.to_owned();
        async move {
            let ctx = CommandContext {
                store,
                player: PLAYER,
                room: lh_domain::scene::SceneRoom {
                    scene_id: 1,
                    channel_id: 1,
                    channel_label: 1,
                    garden_owner: None,
                },
                scene_entered_at: None,
                garden_access: lh_application::layout::GardenAccessContext::Outside,
                request_key: &key,
                dungeon_return: None,
                catalog: &catalog.0,
                clock,
            };
            let frame = InboundCommand {
                msg_id: id,
                packet_id: 1,
                cs_seq_id: 1,
                payload: &payload,
            };
            match kind.as_str() {
                "ability" => AbilitySystems.handle(&ctx, &frame).await.unwrap(),
                "economy" => EconomyAndInventory.handle(&ctx, &frame).await.unwrap(),
                _ => EventsAndActivities.handle(&ctx, &frame).await.unwrap(),
            }
        }
    };

    let req = pb::BlessTreeUnlockReq {
        def_id: 101,
        tree_id: 11,
    };
    let out = run_rpc(
        "ability",
        cmd::BLESS_TREE_UNLOCK_REQ,
        "r5-01-unlock",
        req.encode_to_vec(),
    )
    .await;
    assert_eq!(out.reply.status, OK);
    assert_eq!(
        store
            .read_test_stackable_balance(PLAYER, 102)
            .await
            .unwrap(),
        100
    );

    let has_80100105_100 = out
        .notices
        .iter()
        .filter(|n| n.msg_id == cmd::ACHIEVE_NOTICE)
        .filter_map(|n| pb::AchieveNotice::decode(n.payload.as_slice()).ok())
        .flat_map(|n| n.achieves)
        .any(|a| a.achieve_id == 80100105 && a.count == 100);
    assert!(
        has_80100105_100,
        "BLESS_TREE_UNLOCK_REQ (101, 11) must emit 1720 with 80100105 count=100"
    );
    let mut tx = store.begin().await.unwrap();
    let ach_count = tx
        .get_achieve(PLAYER, 80100105)
        .await
        .unwrap()
        .map_or(0, |r| r.count);
    tx.rollback().await.unwrap();
    assert_eq!(ach_count, 100);

    // Replay returns identical OK reply, empty achieve notice, and keeps count at 100.
    let replay_out = run_rpc(
        "ability",
        cmd::BLESS_TREE_UNLOCK_REQ,
        "r5-01-unlock",
        req.encode_to_vec(),
    )
    .await;
    assert_eq!(replay_out.reply.status, OK);
    assert_eq!(replay_out.reply.payload, out.reply.payload);
    assert!(
        !replay_out
            .notices
            .iter()
            .any(|n| n.msg_id == cmd::ACHIEVE_NOTICE),
        "replaying BLESS_TREE_UNLOCK_REQ must not emit 1720"
    );
    let mut tx = store.begin().await.unwrap();
    let ach_after_replay = tx
        .get_achieve(PLAYER, 80100105)
        .await
        .unwrap()
        .map_or(0, |r| r.count);
    tx.rollback().await.unwrap();
    assert_eq!(ach_after_replay, 100);

    // Spend all 100 Starstone via real RPCs (50 vitality + 30 energy + 20 game coins = 100 -> 0).
    assert_eq!(
        run_rpc(
            "economy",
            cmd::PLAYER_VITALITY_BUY_REQ,
            "r5-01-spend-vit",
            pb::PlayerVitalityBuyReq::default().encode_to_vec(),
        )
        .await
        .reply
        .status,
        OK
    );
    assert_eq!(
        run_rpc(
            "economy",
            cmd::PLAYER_ENERGY_BUY_REQ,
            "r5-01-spend-ene",
            pb::PlayerEnergyBuyReq::default().encode_to_vec(),
        )
        .await
        .reply
        .status,
        OK
    );
    assert_eq!(
        run_rpc(
            "economy",
            cmd::BUY_GAME_COIN_REQ,
            "r5-01-spend-coin",
            pb::BuyGameCoinReq { buy_count: 4 }.encode_to_vec(),
        )
        .await
        .reply
        .status,
        OK
    );
    assert_eq!(
        store
            .read_test_stackable_balance(PLAYER, 102)
            .await
            .unwrap(),
        0
    );

    // 80100105 (cond=2, param=[102], target=10) must still be claimable after spending all 100!
    let claim = run_rpc(
        "events",
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        "r5-01-claim",
        pb::ActivityQuestRewardReq {
            activity_id: 1001,
            param: 80100105,
            is_progress: false,
        }
        .encode_to_vec(),
    )
    .await;
    assert_eq!(claim.reply.status, OK);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r5_02_bless_tree_unlock_50016_11_advances_gold_quest_521007() {
    use lh_application::{
        ProvisionPlayer,
        canonical::seed_profile,
        handlers::{
            ability_systems::AbilitySystems,
            progression::{QuestConditionRow, QuestRow},
        },
        ports::OsUidRandom,
    };
    use lh_types::UidTier;

    let dec23_ms = lh_catalog::parse_cn_datetime("2026-12-23 12:00:00").unwrap() * 1_000;
    let clock = TestClock::new(dec23_ms, 902);
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("r5_02.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-12-23T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "R5Bless2".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();

    // Grant 5x item 125 for node cost and insert active quest 521007 (cond 15210071: earn 2000 Gold).
    let mut tx = store.begin().await.unwrap();
    lh_application::handlers::item_ops::grant_items(&mut tx, &catalog.0, PLAYER, &[(125, 5)])
        .await
        .unwrap();
    tx.upsert_quest(
        PLAYER,
        &QuestRow {
            quest_id: 521_007,
            quest_type: 7,
            status: 1,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions: vec![QuestConditionRow {
                condition_id: 15_210_071,
                progress: 0,
                status: 1,
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let ctx = CommandContext {
        store: &store,
        player: PLAYER,
        room: lh_domain::scene::SceneRoom {
            scene_id: 1,
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        },
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        request_key: "r5-02-unlock",
        dungeon_return: None,
        catalog: &catalog.0,
        clock: &clock,
    };
    let payload = pb::BlessTreeUnlockReq {
        def_id: 50_016,
        tree_id: 11,
    }
    .encode_to_vec();
    let out = AbilitySystems
        .handle(
            &ctx,
            &InboundCommand {
                msg_id: cmd::BLESS_TREE_UNLOCK_REQ,
                packet_id: 1,
                cs_seq_id: 1,
                payload: &payload,
            },
        )
        .await
        .unwrap();
    assert_eq!(out.reply.status, OK);
    assert!(
        store
            .read_test_stackable_balance(PLAYER, 101)
            .await
            .unwrap()
            >= 10_000,
        "node (50016, 11) must grant 10000 Gold"
    );

    let q_completed = out
        .notices
        .iter()
        .filter(|n| n.msg_id == cmd::QUEST_NOTICE)
        .filter_map(|n| pb::QuestNotice::decode(n.payload.as_slice()).ok())
        .flat_map(|n| n.quests)
        .any(|q| q.quest_id == 521_007 && q.status >= 2);
    assert!(
        q_completed,
        "BLESS_TREE_UNLOCK_REQ (50016, 11) granting 10000 Gold must advance quest 521007 and emit QUEST_NOTICE"
    );
    let mut tx = store.begin().await.unwrap();
    let q_row = tx.get_quest(PLAYER, 521_007).await.unwrap().unwrap();
    tx.rollback().await.unwrap();
    assert!(q_row.status >= 2);
    assert!(
        q_row
            .conditions
            .iter()
            .any(|c| c.condition_id == 15_210_071 && c.progress >= 2_000)
    );
}

#[tokio::test]
async fn synthetic_r5_03_gacha_full_pick_increments_cond2_achieve_and_replays_once() {
    use lh_application::handlers::gacha::{BannerState, Gacha, GachaRepository};

    let dir = tempfile::tempdir().unwrap();
    let catalog = build_synthetic_catalog(
        dir.path(),
        "r5_gacha_pick_syn",
        &[
            (
                "data/Item.json",
                json!({"item": {"datas": [
                    {"i_d": 104, "new_bag_item_tag": 9},
                    {"i_d": 50_001, "new_bag_item_tag": 9}
                ]}}),
            ),
            (
                "data/Achieve.json",
                json!({"achieve": {"datas": [
                    {"i_d": 9001, "param": [50_001], "count_param": 1, "new_achieve_condition": 2, "new_function_of_achievement": 23}
                ]}}),
            ),
            (
                "data/Gacha.json",
                json!({
                    "info": {"datas": [{
                        "i_d": 2000,
                        "new_u_i_gacha_type": 2,
                        "new_show_type": 1,
                        "method1_i_d": 2000,
                        "consume_item1_i_d": 104,
                        "method1_count": 1,
                        "consume_item1_num": 1,
                        "optional_num": 10,
                        "optional_pool_i_d": 500,
                        "big_guarantee_pool_i_d": 400
                    }]},
                    "pool": {"datas": [{"i_d": 2000, "items": [{"free_gacha_pool_i_d": 400}]}]},
                    "reward_pool": {"datas": [
                        {"i_d": 400, "items": [{"item_i_d": 50_001}]},
                        {"i_d": 500, "items": [{"item_i_d": 50_001}]}
                    ]}
                }),
            ),
        ],
    );
    let now_ms = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let rig = Rig::new(catalog, now_ms, 903).await;

    lh_application::handlers::gacha::reconcile_gacha(&rig.store, &rig.catalog.0, PLAYER)
        .await
        .unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    tx.save_banner_state(
        PLAYER,
        &BannerState {
            gacha_id: 2000,
            gacha_times: 10,
            has_full_pick: false,
            is_free: false,
            optional_up_item: 0,
            optional_value: 0,
            choose_pool_id: 0,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let req = pb::GachaFullPickReq {
        gacha_id: 2000,
        item_id: 50_001,
    };
    let out = rig
        .run(Gacha, 1, cmd::GACHA_FULL_PICK_REQ, "r5-03-pick", &req)
        .await;
    assert_eq!(out.reply.status, OK);

    let mut tx = rig.store.begin().await.unwrap();
    let ach_count = tx
        .get_achieve(PLAYER, 9001)
        .await
        .unwrap()
        .map_or(0, |r| r.count);
    tx.rollback().await.unwrap();
    assert_eq!(
        ach_count, 1,
        "GACHA_FULL_PICK_REQ must increment cond=2 achieve 9001 to 1"
    );

    let replay_out = rig
        .run(Gacha, 1, cmd::GACHA_FULL_PICK_REQ, "r5-03-pick", &req)
        .await;
    assert_repeated(&out, &replay_out);
    let mut tx = rig.store.begin().await.unwrap();
    let ach_after_replay = tx
        .get_achieve(PLAYER, 9001)
        .await
        .unwrap()
        .map_or(0, |r| r.count);
    tx.rollback().await.unwrap();
    assert_eq!(ach_after_replay, 1);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_r5_04_scenic_stale_row_still_emits_1720_and_1764_when_real_spot_completed() {
    use lh_application::handlers::combat_and_dungeon::CombatAndDungeon;

    let now_ms = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap() * 1_000;
    let rig = Rig::new(load_cn_catalog(), now_ms, 904).await;

    let mut tx = rig.store.begin().await.unwrap();
    tx.upsert_area(
        PLAYER,
        &AreaRow {
            area_id: 1001,
            state: 1,
            level: 1,
        },
    )
    .await
    .unwrap();
    // Stale row from older buggy version: count=1, finished=true, rewarded=false while scenic 1004 is NOT done.
    tx.upsert_achieve(
        PLAYER,
        &AchieveRow {
            achieve_id: 10111,
            count: 1,
            finished: true,
            finish_time: rig.clock.unix_seconds(),
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let req = pb::FlagBattleStateUpdateReq {
        battle_id: 1004,
        mission_type: pb::EMissionType::ScenicSpot as i32,
        battle_state: 1,
    };
    let out = rig
        .run(
            CombatAndDungeon,
            1,
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            "r5-scenic-1004",
            &req,
        )
        .await;
    assert_eq!(out.reply.status, OK);

    let has_1720 = out
        .notices
        .iter()
        .filter(|n| n.msg_id == cmd::ACHIEVE_NOTICE)
        .filter_map(|n| pb::AchieveNotice::decode(n.payload.as_slice()).ok())
        .flat_map(|n| n.achieves)
        .any(|a| a.achieve_id == 10111 && a.count == 1);
    let has_1764 = out
        .notices
        .iter()
        .filter(|n| n.msg_id == cmd::ACHIEVE_FINISH_NOTICE)
        .filter_map(|n| pb::AchieveFinishNotice::decode(n.payload.as_slice()).ok())
        .filter_map(|n| n.finish_info)
        .any(|f| f.achieve_id == 10111);
    assert!(
        has_1720,
        "completing scenic 1004 must emit 1720 for 10111 even with stale count=1 row"
    );
    assert!(
        has_1764,
        "completing scenic 1004 must emit 1764 for 10111 even with stale finished=true row"
    );

    // Replay must not emit 1720 or 1764.
    let replay_out = rig
        .run(
            CombatAndDungeon,
            1,
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            "r5-scenic-1004",
            &req,
        )
        .await;
    assert_repeated(&out, &replay_out);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn cn_garden_limit_grows_with_storage_skill_and_refused_piece_can_be_taken_back() {
    use lh_application::{
        ProvisionPlayer,
        canonical::seed_profile,
        handlers::life_and_crafting::{LifeRepository, LifeSkillRow},
        layout::{LayoutEdit, edit_layout},
        ports::OsUidRandom,
    };
    use lh_types::UidTier;

    const MOON: u32 = 5_043_903; // 554 points
    const HOUSE: u32 = 5_041_604; // 5,858 points
    const STORAGE_SKILL: u32 = 34_200;

    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("garden_limit.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = load_cn_catalog();
    let utc = "2026-11-01T04:00:00Z".to_owned();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "canonical-42".into(),
            player: PLAYER,
            name: "GardenLimit".into(),
            tier: UidTier::Standard,
            world_level: 1.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let mut tx = store.begin().await.unwrap();
    lh_application::handlers::item_ops::grant_items(
        &mut tx,
        &catalog.0,
        PLAYER,
        &[(HOUSE, 8), (MOON, 6)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let place = |id: i64, item: u32| {
        LayoutEdit::Place(
            lh_domain::Placement::new(
                lh_types::FurnitureInstanceId(id),
                lh_types::ItemTemplateId(item),
                [id as f64, 0.0, 1.0],
                [0.0; 3],
                0,
            )
            .unwrap(),
        )
    };
    let edit = async |key: &str, change: LayoutEdit| {
        edit_layout(&store, PLAYER, key, change, &catalog.0).await
    };
    let limit = async || {
        let saved = store.garden(PLAYER).await.unwrap().unwrap();
        store
            .garden_point_limit(PLAYER, saved.furniture_limit_num, &catalog.0)
            .await
            .unwrap()
    };
    assert_eq!(limit().await, 50_000);

    // 8 houses and 5 moons make 49,634 points, so a sixth moon does not fit.
    for id in 1..=8 {
        edit(&format!("house-{id}"), place(id, HOUSE))
            .await
            .unwrap();
    }
    for id in 9..=13 {
        edit(&format!("moon-{id}"), place(id, MOON)).await.unwrap();
    }
    let held = edit("hold", LayoutEdit::Hold(MOON)).await.unwrap().hand_id;
    let stock = async || {
        store
            .read_test_stackable_balance(PLAYER, MOON)
            .await
            .unwrap()
    };
    assert_eq!(stock().await, 0);
    let refused = edit("place-over", place(held, MOON)).await.err().unwrap();
    assert!(matches!(
        refused,
        ServiceError::Store(StoreError::FurnitureLimit)
    ));

    // The refused piece stays in hand: lifting it again changes nothing, storing it returns it.
    edit("lift", LayoutEdit::Take(held, false)).await.unwrap();
    assert_eq!(stock().await, 0);
    edit("store", LayoutEdit::Take(held, true)).await.unwrap();
    assert_eq!(stock().await, 1);
    assert!(
        edit("store-twice", LayoutEdit::Take(held, true))
            .await
            .is_err()
    );
    assert_eq!(stock().await, 1);

    // Each skill level replaces the bonus of the previous one, and the higher limit is saved.
    let learn = async |level: u32| {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_life_skill(
            PLAYER,
            &LifeSkillRow {
                life_type: 3,
                skill_id: STORAGE_SKILL,
                level,
                start_study_time: 0,
                studying_level: 0,
                study_finish_time: 0,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    };
    learn(1).await;
    assert_eq!(limit().await, 60_000);
    let held = edit("hold-again", LayoutEdit::Hold(MOON))
        .await
        .unwrap()
        .hand_id;
    let placed = edit("place-fits", place(held, MOON)).await.unwrap();
    assert_eq!(placed.points, 50_188);
    assert_eq!(limit().await, 60_000);
    learn(2).await;
    assert_eq!(limit().await, 70_000);
}
