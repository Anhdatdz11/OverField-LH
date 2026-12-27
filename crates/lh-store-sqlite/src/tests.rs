use super::*;
use lh_application::{ServiceError, change_sign, place_furniture};
use lh_domain::{GardenChannel, Placement};
use lh_types::{FurnitureInstanceId, ItemTemplateId, OWNER_LABEL, WorldLevelWire};
use std::{fs, path::PathBuf};

const EXPECTED_SCHEMA_VERSION: i64 = 35;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(name: &str) -> Self {
        let root = std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join("overfield-lh-sqlite-tests");
        fs::create_dir_all(&root).unwrap();
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        let dir = root.join(format!("{name}-{}-{}", std::process::id(), time.as_nanos()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // This test owns both the uniquely created directory and the only possible files.
        for file in ["test.sqlite3-shm", "test.sqlite3-wal", "test.sqlite3"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

async fn open(sandbox: &Sandbox) -> SqliteStore {
    SqliteStore::open(&sandbox.0.join("test.sqlite3"), 2)
        .await
        .unwrap()
}

async fn add(store: &SqliteStore, id: u32, tier: UidTier, label: PlayerLabel, name: &str) {
    let profile = Profile::new(
        PlayerId(id),
        label,
        tier,
        name.into(),
        WorldLevelWire::try_from(0).unwrap(),
        GardenChannel::SCENE,
    )
    .unwrap();
    let mut tx = store.begin().await.unwrap();
    assert!(tx.insert_profile(&profile, 0, name, "").await.unwrap());
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn capture_migration_and_supplement_preserve_newer_quest_and_shop_state() {
    use lh_application::handlers::economy_and_inventory::EconomyReader;
    use lh_application::handlers::life_and_crafting::LifeReader;
    use lh_application::handlers::world_and_scene::{SceneReader, SceneRepository};
    const STORY_GUIDE: &str = "引导图片_引导界面-点击第二章按钮";
    let dir = Sandbox::new("capture-restore");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 14)
        .await
        .unwrap();
    add(&old, 1, UidTier::Owner, OWNER_LABEL, "AnhDat").await;
    for (section, body) in [
        (
            "canonical_dmp_v3.provenance_ledger",
            r#"{"source_lineage":{"dmp_sha256":"dump","catalog_manifest_sha256":"catalog"}}"#,
        ),
        (
            "canonical_dmp_v3.player_model_extras",
            r#"{"moon_card_end_epoch":1700000000,"moon_card_reward_day":4,"expression_action_ids":[501],"chat_emotion_ids":[901,902]}"#,
        ),
        (
            "canonical_dmp_v3.quests_and_story",
            r#"{"quests":[{"quest_id":7,"status":"claimed"},{"quest_id":8,"status":"in_progress"},{"quest_id":9,"status":"unknown"}],"rewarded_stories":[5001]}"#,
        ),
        (
            "canonical_dmp_v3.manual_and_life_skills",
            r#"{"professions":[{"life_type":1,"unlocked_recipes":[{"recipe_id":5001,"count":80}]}]}"#,
        ),
    ] {
        sqlx::query("INSERT INTO canonical_retained_sections VALUES (1, ?, ?)")
            .bind(section)
            .bind(body)
            .execute(&old.pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO player_quests (player_id, quest_id, status, complete_count)
                 VALUES (1, 8, 3, 4)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    old.close().await;
    let store = open(&dir).await;
    let player = PlayerId(1);
    assert_eq!(
        store.captured_life_book_counts(player, 1).await.unwrap(),
        [(5001, 80)]
    );
    assert!(
        store
            .captured_life_book_counts(player, 2)
            .await
            .unwrap()
            .is_empty()
    );
    let before = store.main_data_extras(player).await.unwrap();
    assert_eq!(
        before
            .quests
            .iter()
            .map(|r| (r.quest_id, r.status))
            .collect::<Vec<_>>(),
        [(7, 3), (8, 3)]
    );
    assert_eq!(before.rewarded_stories, [5001]);
    assert_eq!(before.unlocked_actions, [501]);
    assert_eq!(before.chat_emotions, [901, 902]);
    assert_eq!(
        (
            before.month_card_overdue_time,
            before.month_card_reward_days
        ),
        (1700000000, 4)
    );
    let capture: CaptureState = serde_json::from_str(r#"{
        "player_id":1,"dmp_sha256":"dump","catalog_manifest_sha256":"catalog","observed_at":1700000000,
        "quests":[{"quest_id":7,"status":3,"complete_count":2,"bonus_times":1,"conditions":[{"condition_id":700,"progress":20,"status":3}]},
                  {"quest_id":8,"status":1,"complete_count":0,"bonus_times":0,"conditions":[]}],
        "shop_grids":[{"shop_id":400,"grid_id":1,"pool_id":401,"pool_index":1,"buy_times":1,"expires_at":1700086400}],
        "moonstone_prerequisites":[[50001001,1,2]],
        "guide_archive":{"引导图片_引导界面-点击第二章按钮":"已显示"}
    }"#).unwrap();
    assert!(
        !store
            .apply_capture_state(PlayerId(2), &capture, "fixture")
            .await
            .unwrap()
    );
    assert!(
        store
            .apply_capture_state(player, &capture, "fixture")
            .await
            .unwrap()
    );
    let after = store.main_data_extras(player).await.unwrap();
    assert_eq!(
        store
            .archive_value(player, STORY_GUIDE)
            .await
            .unwrap()
            .as_deref(),
        Some("已显示")
    );
    let mut tx = store.begin().await.unwrap();
    tx.set_archive(player, STORY_GUIDE, "updated", 1_700_000_001_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(after.quests[0].conditions[0].progress, 20);
    assert_eq!(after.quests[0].complete_count, 2);
    assert_eq!(after.quests[1].complete_count, 4);
    let row = store
        .shop_purchases(player, 400)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        (row.pool_id, row.buy_times, row.expires_at),
        (401, 1, 1700086400)
    );
    sqlx::query("UPDATE player_shop_purchases SET buy_times = 2 WHERE player_id = 1")
        .execute(&store.pool)
        .await
        .unwrap();
    assert!(
        store
            .apply_capture_state(player, &capture, "fixture")
            .await
            .unwrap()
    );
    assert_eq!(
        store.shop_purchases(player, 400).await.unwrap()[0].buy_times,
        2
    );
    assert!(
        store
            .apply_capture_state(player, &capture, "another")
            .await
            .is_err()
    );
    store.close().await;
    let store = open(&dir).await;
    assert_eq!(
        store
            .archive_value(player, STORY_GUIDE)
            .await
            .unwrap()
            .as_deref(),
        Some("updated")
    );
    store.close().await;
}

#[tokio::test]
async fn timeline_debounces_writes_but_checkpoints_the_daily_reset_immediately() {
    let dir = Sandbox::new("timeline-debounce");
    let store = open(&dir).await;
    add(&store, 1, UidTier::Owner, OWNER_LABEL, "AnhDat").await;
    let mut tx = store.begin().await.unwrap();
    let boundary = (86_400 - 10_800) * 1000;
    for (offset, expected) in [
        (-32_000, -32_000),
        (-31_000, -32_000),
        (-1_000, -1_000),
        (0, 0),
        (-500, 0),
    ] {
        tx.timeline_checkpoint(PlayerId(1), boundary + offset, false)
            .await
            .unwrap();
        let saved: i64 = sqlx::query_scalar("SELECT observed_ms FROM player_timeline")
            .fetch_one(&mut *tx.0)
            .await
            .unwrap();
        assert_eq!(saved, boundary + expected);
    }
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn schema_migrates_with_wal_integrity_and_uid_constraints() {
    let dir = Sandbox::new("migrate");
    let store = open(&dir).await;
    let sync: i64 = sqlx::query_scalar("PRAGMA synchronous")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(sync, 1, "WAL should use NORMAL");
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    let enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM schema_migrations")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(
        (mode.as_str(), enabled, version),
        ("wal", 1, EXPECTED_SCHEMA_VERSION)
    );
    add(&store, 1, UidTier::Owner, OWNER_LABEL, "AnhDat").await;
    add(&store, 2, UidTier::DevTest, PlayerLabel(8_150_156), "dev").await;
    add(
        &store,
        3,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "standard",
    )
    .await;

    for (label, tier, owner) in [
        (8_150_155, 1, None),
        (8_150_155, 1, Some("Fixture")),
        (8_150_155, 1, Some("AnhDat")),
        (8_150_157, 3, None),
        (8_150_156, 2, None),
        (2_000_000, 3, None),
        (100_000_000, 3, None),
    ] {
        let result = sqlx::query("INSERT INTO accounts
            (account_id, account_type, sdk_uid, player_id, player_label, uid_tier, owner_name, created_utc)
            VALUES (4, 0, 'invalid', 4, ?, ?, ?, '')")
            .bind(label).bind(tier).bind(owner).execute(&store.pool).await;
        assert!(
            result.is_err(),
            "allowed invalid assignment ({label}, {tier}, {owner:?})"
        );
    }
    assert!(
        sqlx::query("UPDATE players SET player_name = 'Fixture' WHERE player_id = 1")
            .execute(&store.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("INSERT INTO player_unlock_functions VALUES (99, 1)")
            .execute(&store.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&store.pool)
            .await
            .unwrap()
            .is_empty()
    );
    store.close().await;
    open(&dir).await.close().await;
}

#[tokio::test]
async fn commit_rollback_and_retry_are_atomic() {
    let dir = Sandbox::new("transaction");
    let store = open(&dir).await;
    let player = PlayerId(1);
    add(
        &store,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    store
        .fixture_garden(player, "Fixture", 9, 3, 1)
        .await
        .unwrap();

    assert_eq!(
        change_sign(&store, player, "sign", "hello".into())
            .await
            .unwrap(),
        MutationEffect::Applied
    );
    assert_eq!(
        change_sign(&store, player, "sign", "hello".into())
            .await
            .unwrap(),
        MutationEffect::AlreadyApplied
    );
    assert!(matches!(
        change_sign(&store, player, "sign", "other".into()).await,
        Err(ServiceError::Store(StoreError::IdempotencyConflict))
    ));
    assert_eq!(store.read_sign(player).await.unwrap(), "hello");

    let placement = |id| {
        Placement::new(
            FurnitureInstanceId(id),
            ItemTemplateId(9),
            [0.; 3],
            [0.; 3],
            0,
        )
        .unwrap()
    };
    assert!(matches!(
        place_furniture(&store, player, "place", placement(1), &TestRules).await,
        Err(ServiceError::Store(StoreError::PlacementConflict))
    ));
    let count = || {
        sqlx::query_scalar::<_, i64>("SELECT count FROM player_items_stackable")
            .fetch_one(&store.pool)
    };
    assert_eq!(count().await.unwrap(), 3);
    assert_eq!(
        place_furniture(&store, player, "place", placement(2), &TestRules)
            .await
            .unwrap(),
        MutationEffect::Applied
    );
    assert_eq!(
        place_furniture(&store, player, "place", placement(2), &TestRules)
            .await
            .unwrap(),
        MutationEffect::AlreadyApplied
    );
    assert_eq!(count().await.unwrap(), 2);
    assert_eq!(
        store.read_fixture_garden(player).await.unwrap(),
        vec![(1, 9), (2, 9)]
    );
    let changes: i64 = sqlx::query_scalar("SELECT revision FROM players")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(changes, 1);
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&store.pool)
            .await
            .unwrap()
            .is_empty()
    );
    store.close().await;
}

#[tokio::test]
async fn migration_0006_backfills_only_known_archive_values_and_preserves_source() {
    use lh_application::handlers::world_and_scene::SceneReader;
    use std::borrow::Cow;
    let dir = Sandbox::new("migration-0006");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(dir.0.join("test.sqlite3"))
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let old = Migrator {
        migrations: Cow::Owned(
            MIGRATIONS
                .iter()
                .filter(|m| m.version < 6)
                .cloned()
                .collect(),
        ),
        table_name: Cow::Borrowed("schema_migrations"),
        ..Migrator::DEFAULT
    };
    old.run(&pool).await.unwrap();
    let previous = SqliteStore { pool };
    add(
        &previous,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_001),
        "Archive A",
    )
    .await;
    add(
        &previous,
        2,
        UidTier::Standard,
        PlayerLabel(2_000_002),
        "Archive B",
    )
    .await;
    let input = r#"[
        {"ns":"archive","key":"camera","value":"follow","updated_utc":"2026-12-08T00:00:00Z"},
        {"ns":"archive","key":"ambiguous","value":"a"},
        {"ns":"archive","key":"ambiguous","value":"b"},
        {"ns":"other","key":"camera","value":"wrong"},
        {"ns":"archive","key":"unobserved","value":null},
        "unverified"
    ]"#;
    sqlx::query(
        "INSERT INTO canonical_retained_sections (player_id,section,body_json) VALUES (1,?,?)",
    )
    .bind("legacy_v2_deferred.table.player_kv")
    .bind(input)
    .execute(&previous.pool)
    .await
    .unwrap();
    previous.close().await;

    let upgraded = open(&dir).await;
    assert_eq!(
        upgraded
            .archive_value(PlayerId(1), "camera")
            .await
            .unwrap()
            .as_deref(),
        Some("follow")
    );
    assert!(
        upgraded
            .archive_value(PlayerId(1), "ambiguous")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        upgraded
            .archive_value(PlayerId(1), "unobserved")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        upgraded
            .archive_value(PlayerId(2), "camera")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        upgraded
            .scene_pose(PlayerId(1), 9999)
            .await
            .unwrap()
            .position(),
        None
    );
    let source: String =
        sqlx::query_scalar("SELECT body_json FROM canonical_retained_sections WHERE player_id=1")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(source, input);
    upgraded.check_integrity().await.unwrap();
    upgraded.checkpoint_for_publication().await.unwrap();
    upgraded.close().await;
    assert!(!dir.0.join("test.sqlite3-wal").exists());
    assert!(!dir.0.join("test.sqlite3-shm").exists());
}

#[tokio::test]
async fn migration_0008_and_0009_backfill_known_sections_and_preserve_source() {
    use std::borrow::Cow;
    let dir = Sandbox::new("migration-0008-0009");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(dir.0.join("test.sqlite3"))
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let old = Migrator {
        migrations: Cow::Owned(
            MIGRATIONS
                .iter()
                .filter(|m| m.version < 8)
                .cloned()
                .collect(),
        ),
        table_name: Cow::Borrowed("schema_migrations"),
        ..Migrator::DEFAULT
    };
    old.run(&pool).await.unwrap();
    let previous = SqliteStore { pool };
    add(
        &previous,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_001),
        "Migration 0008-0009",
    )
    .await;

    let supply_json = r#"{"state":"known","box_state":"scheduled","nextRewardTime":1900000000}"#;
    let manual_json = r#"{"state":"known","flags":[{"flagId":7,"status":0},{"flagId":9,"status":1,"dungeonTaskFinishNum":27}]}"#;
    let collected_json = r#"{"state":"known","itemIds":[124,401]}"#;
    let scene_col_json = r#"{"state":"known","collection_ids":[9007199254740993]}"#;
    let achieve_json = r#"{"state":"known","groups":{"7001":{"isReward":true,"currentGroupAchieveInfo":{"groupId":7001,"achieveLst":[{"achieveId":88,"count":55}],"finishAchieveLst":[{"achieveId":88,"finishTime":2000}],"rewardedAchieveIdLst":[88]}}}}"#;
    let unknown_supply =
        r#"{"state":"unknown","box_state":"scheduled","nextRewardTime":1800000000}"#;

    let sections = [
        ("m1_boot_v1_2.supply_box", supply_json),
        ("m1_boot_v1_2.manual_flags", manual_json),
        ("m1_boot_v1_2.collected_items", collected_json),
        ("m1_boot_v1_2.scene_collections", scene_col_json),
        ("m1_boot_v1_2.achievement_groups", achieve_json),
        ("m1_boot_v1_2.unknown_shadow", unknown_supply),
    ];
    for (section, body) in sections {
        sqlx::query(
            "INSERT INTO canonical_retained_sections (player_id, section, body_json) VALUES (1, ?, ?)",
        )
        .bind(section)
        .bind(body)
        .execute(&previous.pool)
        .await
        .unwrap();
    }
    previous.close().await;

    let upgraded = open(&dir).await;

    let (box_state, next_reward): (String, i64) = sqlx::query_as(
        "SELECT box_state, next_reward_time FROM player_supply_box WHERE player_id = 1",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(
        (box_state.as_str(), next_reward),
        ("scheduled", 1_900_000_000)
    );

    let flags: Vec<(u32, i32, Option<u32>)> = sqlx::query_as(
        "SELECT flag_id, status, dungeon_task_finish_num FROM player_manual_flags WHERE player_id = 1 ORDER BY flag_id",
    )
    .fetch_all(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(flags, vec![(7, 0, None), (9, 1, Some(27))]);

    let items: Vec<u32> = sqlx::query_scalar(
        "SELECT item_id FROM player_collected_items WHERE player_id = 1 ORDER BY item_id",
    )
    .fetch_all(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(items, vec![124, 401]);

    let scene_cols: Vec<i64> = sqlx::query_scalar(
        "SELECT collection_id FROM player_scene_collections WHERE player_id = 1 ORDER BY collection_id",
    )
    .fetch_all(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(scene_cols, vec![9_007_199_254_740_993_i64]);

    let group_rewarded: bool = sqlx::query_scalar(
        "SELECT rewarded FROM player_achievement_groups WHERE player_id = 1 AND group_id = 7001",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert!(group_rewarded);

    let (count, finished, finish_time, rewarded): (u32, bool, i64, bool) = sqlx::query_as(
        "SELECT count, finished, finish_time, rewarded FROM player_achievements WHERE player_id = 1 AND achieve_id = 88",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(
        (count, finished, finish_time, rewarded),
        (55, true, 2000, true)
    );

    // Verify all active Batch 1..5 migrations ran cleanly
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM schema_migrations ORDER BY version")
            .fetch_all(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(versions, (3..=EXPECTED_SCHEMA_VERSION).collect::<Vec<_>>());

    for (section, expected_body) in sections {
        let actual: String = sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = 1 AND section = ?",
        )
        .bind(section)
        .fetch_one(&upgraded.pool)
        .await
        .unwrap();
        assert_eq!(actual, expected_body);
    }

    upgraded.check_integrity().await.unwrap();
    upgraded.checkpoint_for_publication().await.unwrap();
    upgraded.close().await;
    assert!(!dir.0.join("test.sqlite3-wal").exists());
    assert!(!dir.0.join("test.sqlite3-shm").exists());
}

#[tokio::test]
async fn migration_0007_and_0010_upgrade_from_batch2_3_and_preserve_source() {
    use std::borrow::Cow;
    let dir = Sandbox::new("migration-0007-0010");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(dir.0.join("test.sqlite3"))
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let batch2_3 = Migrator {
        migrations: Cow::Owned(
            MIGRATIONS
                .iter()
                .filter(|m| m.version < 10 && m.version != 7)
                .cloned()
                .collect(),
        ),
        table_name: Cow::Borrowed("schema_migrations"),
        ignore_missing: true,
        ..Migrator::DEFAULT
    };
    batch2_3.run(&pool).await.unwrap();
    let previous = SqliteStore { pool };
    add(
        &previous,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_002),
        "Migration 0007-0010",
    )
    .await;

    let boss_rush_json = r#"{"state":"known","seasons":{"1001":{"info":{"season_id":1001,"best_total_score":42000,"total_rank_ratio":5,"current_stage_index":1,"stage_infos":[{"stage_index":0,"best_score":42000,"is_passed":true}],"used_characters":[101]}}}}"#;
    let badges_json = r#"{"state":"known","abilityBadgePages":[{"page":1,"isReward":true,"activeBoxIds":[11,12]}],"abilityBadgeAchieves":[],"abilityBadgeRewardAchieveIds":[22]}"#;
    let treasure_json = r#"{"state":"known","utensil_reward":[3],"book_reward":[1],"achieves":[{"achieve_type":0,"treasure_achieve":[],"rewarded_treasure_achieve_id_lst":[55]}],"treasure_reward":[2],"shovel_reward":[4]}"#;
    let scene_proc_json =
        r#"{"state":"known","sceneProcessList":[{"sceneId":9999,"process":317}]}"#;
    let sections = [
        ("m1_boot_v1_2.boss_rush", boss_rush_json),
        ("m1_boot_v1_2.ability_badges", badges_json),
        ("m1_boot_v1_2.treasure_illustration", treasure_json),
        ("m1_boot_v1_2.scene_process", scene_proc_json),
    ];
    for (section, body) in sections {
        sqlx::query(
            "INSERT INTO canonical_retained_sections (player_id, section, body_json) VALUES (1, ?, ?)",
        )
        .bind(section)
        .bind(body)
        .execute(&previous.pool)
        .await
        .unwrap();
    }
    previous.close().await;

    let upgraded = open(&dir).await;

    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM schema_migrations ORDER BY version")
            .fetch_all(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(versions, (3..=EXPECTED_SCHEMA_VERSION).collect::<Vec<_>>());

    let (best_score, stage_idx): (i64, i32) = sqlx::query_as(
        "SELECT best_total_score, current_stage_index FROM player_boss_rush_state WHERE player_id = 1 AND season_id = 1001",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!((best_score, stage_idx), (42000, 1));

    let (rewarded, boxes_json): (bool, String) = sqlx::query_as(
        "SELECT is_rewarded, active_box_ids_json FROM player_ability_badge_pages WHERE player_id = 1 AND page_id = 1",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert!(rewarded);
    assert_eq!(boxes_json, "[11,12]");

    let badge_ach: bool = sqlx::query_scalar(
        "SELECT rewarded FROM player_ability_badge_achieves WHERE player_id = 1 AND achieve_id = 22",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert!(badge_ach);

    let illus_cnt: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM player_treasure_illustrations WHERE player_id = 1",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(illus_cnt, 5);

    let proc: i64 = sqlx::query_scalar(
        "SELECT process FROM player_scene_process WHERE player_id = 1 AND scene_id = 9999",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(proc, 317);

    for (section, expected_body) in sections {
        let actual: String = sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = 1 AND section = ?",
        )
        .bind(section)
        .fetch_one(&upgraded.pool)
        .await
        .unwrap();
        assert_eq!(actual, expected_body);
    }

    upgraded.check_integrity().await.unwrap();
    upgraded.checkpoint_for_publication().await.unwrap();
    upgraded.close().await;
    assert!(!dir.0.join("test.sqlite3-wal").exists());
    assert!(!dir.0.join("test.sqlite3-shm").exists());
}

#[tokio::test]
async fn migration_0011_and_0012_upgrade_from_batch4_5_and_preserve_source() {
    use std::borrow::Cow;
    let dir = Sandbox::new("migration-0011-0012");
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(dir.0.join("test.sqlite3"))
                .create_if_missing(true)
                .foreign_keys(true),
        )
        .await
        .unwrap();
    let batch4_5 = Migrator {
        migrations: Cow::Owned(
            MIGRATIONS
                .iter()
                .filter(|m| m.version < 11)
                .cloned()
                .collect(),
        ),
        table_name: Cow::Borrowed("schema_migrations"),
        ignore_missing: true,
        ..Migrator::DEFAULT
    };
    batch4_5.run(&pool).await.unwrap();
    let previous = SqliteStore { pool };
    add(
        &previous,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_003),
        "Migration 0011-0012",
    )
    .await;

    let life_json = r#"{"state":"known","professions":{"1":{"lifeBaseInfo":{"lifeType":1,"proficiencyValue":250,"level":3},"lifeSkill":{"lifeType":1,"lifeSkillInfo":[{"skillId":30100,"lv":2,"startStudyTime":1000}]},"lifeAchieve":{"lifeType":1,"lifeAchieve":[{"achieveId":1501,"count":4}],"rewardedLifeAchieveIdLst":[1501]}}}}"#;
    let explore_json = r#"{"state":"known","explore":[{"exploreId":10101,"times":2,"startTime":1700000000,"isQuickFinish":false,"collectItemId":[124],"collectReward":true}],"activityExplore":[{"exploreId":901,"times":1,"startTime":1700000500,"isQuickFinish":true,"collectItemId":[102],"collectReward":false}]}"#;
    let interval_json = r#"{"state":"known","is_start":true,"interval_id":101,"end_time":1700014400,"interval":{"exploreId":101,"startTime":1700000000}}"#;
    let mails_json = r#"{"state":"known","mails":[{"mail_id":17,"model_id":0,"mail_state":0,"sender":"Sys","send_time":1700000000,"content_type":0,"title":"Hello","content":"World","overdueDay":7,"reward":[],"items":[{"itemId":101,"num":50}],"is_questionnaire":false,"collect_status":false,"is_gem_duel":false}]}"#;
    let sections = [
        ("m1_boot_v1_2.life_professions", life_json),
        ("m1_boot_v1_2.explore_dispatch", explore_json),
        ("m1_boot_v1_2.self_interval", interval_json),
        ("m1_boot_v1_2.mails", mails_json),
    ];
    for (section, body) in sections {
        sqlx::query(
            "INSERT INTO canonical_retained_sections (player_id, section, body_json) VALUES (1, ?, ?)",
        )
        .bind(section)
        .bind(body)
        .execute(&previous.pool)
        .await
        .unwrap();
    }
    previous.close().await;

    let upgraded = open(&dir).await;
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM schema_migrations ORDER BY version")
            .fetch_all(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(versions, (3..=EXPECTED_SCHEMA_VERSION).collect::<Vec<_>>());

    let (lv, prof): (i64, i64) = sqlx::query_as(
        "SELECT level, proficiency FROM player_life_professions WHERE player_id = 1 AND life_type = 1",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!((lv, prof), (3, 250));

    let skill_lv: i64 = sqlx::query_scalar(
        "SELECT level FROM player_life_skills WHERE player_id = 1 AND life_type = 1 AND skill_id = 30100",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert_eq!(skill_lv, 2);

    let ach_rew: bool = sqlx::query_scalar(
        "SELECT rewarded FROM player_life_achieves WHERE player_id = 1 AND life_type = 1 AND achieve_id = 1501",
    )
    .fetch_one(&upgraded.pool)
    .await
    .unwrap();
    assert!(ach_rew);

    let disp_cnt: i64 =
        sqlx::query_scalar("SELECT count(*) FROM player_explore_dispatches WHERE player_id = 1")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(disp_cnt, 2);

    let int_id: i64 =
        sqlx::query_scalar("SELECT interval_id FROM player_intervals WHERE player_id = 1")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(int_id, 101);

    let mail_title: String =
        sqlx::query_scalar("SELECT title FROM player_mails WHERE player_id = 1 AND mail_id = 17")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(mail_title, "Hello");

    for (section, expected_body) in sections {
        let actual: String = sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = 1 AND section = ?",
        )
        .bind(section)
        .fetch_one(&upgraded.pool)
        .await
        .unwrap();
        assert_eq!(actual, expected_body);
    }

    upgraded.check_integrity().await.unwrap();
    upgraded.checkpoint_for_publication().await.unwrap();
    upgraded.close().await;
    assert!(!dir.0.join("test.sqlite3-wal").exists());
    assert!(!dir.0.join("test.sqlite3-shm").exists());
}

#[tokio::test]
async fn migration_0013_runs_on_disposable_copies_from_supported_checkpoints() {
    let dir = Sandbox::new("migration-0013");
    for prior in [5, 6, 12] {
        let db = dir.0.join(format!("schema-{prior}.sqlite3"));
        let old = SqliteStore::open_at_schema_max_version(&db, prior)
            .await
            .unwrap();
        old.set_metadata(&"a".repeat(64), "synthetic", "2026-12-09T00:00:00Z")
            .await
            .unwrap();
        old.close().await;
        let source = std::fs::read(&db).unwrap();

        let preflight = SqliteStore::open_disposable_preflight_in(&db, &dir.0)
            .await
            .unwrap();
        let versions: Vec<i64> = sqlx::query_scalar(
            "SELECT version FROM schema_migrations WHERE success ORDER BY version",
        )
        .fetch_all(&preflight.store().pool)
        .await
        .unwrap();
        assert_eq!(versions, (3..=EXPECTED_SCHEMA_VERSION).collect::<Vec<_>>());
        preflight.close().await.unwrap();

        assert!(std::fs::read(&db).unwrap() == source);
    }
}

#[tokio::test]
async fn scene_gather_limits_are_typed_and_survive_upgrade_reopen_and_day_reset() {
    use lh_application::handlers::exploration::ExplorationRepository;

    let dir = Sandbox::new("scene-gather-quotas");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 13)
        .await
        .unwrap();
    let player = PlayerId(1);
    add(
        &old,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_111),
        "Gather fixture",
    )
    .await;
    sqlx::query(
        "INSERT INTO player_gather_limits (player_id, scope_kind, scope_id, reset_day, used_count)
                 VALUES (1, 'scene', 9999, 42, 9)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    old.close().await;

    let store = SqliteStore::open(&path, 1).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    for (kind, count) in [(0, 1), (1, 2)] {
        let mut quota = tx.load_gather_limit(player, 9999, kind, 42).await.unwrap();
        assert_eq!(quota.used_count, 0);
        quota.used_count = count;
        tx.save_gather_limit(player, &quota).await.unwrap();
    }
    tx.commit().await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&path, 1).await.unwrap();
    let legacy: i64 = sqlx::query_scalar(
        "SELECT used_count FROM player_gather_limits
        WHERE player_id = 1 AND scope_kind = 'scene' AND scope_id = 9999",
    )
    .fetch_one(&reopened.pool)
    .await
    .unwrap();
    assert_eq!(legacy, 9);
    let mut tx = reopened.begin().await.unwrap();
    for (kind, count) in [(0, 1), (1, 2)] {
        assert_eq!(
            tx.load_gather_limit(player, 9999, kind, 42)
                .await
                .unwrap()
                .used_count,
            count
        );
        assert_eq!(
            tx.load_gather_limit(player, 1, kind, 42)
                .await
                .unwrap()
                .used_count,
            0
        );
        assert_eq!(
            tx.load_gather_limit(player, 9999, kind, 43)
                .await
                .unwrap()
                .used_count,
            0
        );
    }
    tx.rollback().await.unwrap();
    reopened.check_integrity().await.unwrap();
    reopened.close().await;
}

#[tokio::test]
async fn disposable_preflight_handles_active_and_orphaned_wal_and_cleans_scratch() {
    use lh_application::boot::{BootReader, Query};
    let dir = Sandbox::new("preflight-wal");
    let scratch_parent = Sandbox::new("preflight-wal-scratch");
    let db_path = dir.0.join("test.sqlite3");

    // Seed a pre-migration [3..=6] database in WAL mode and commit uncheckpointed WAL frames.
    let writer = SqliteStore::open_at_schema_max_version(&db_path, 6)
        .await
        .unwrap();
    writer
        .set_metadata(&"a".repeat(64), "synthetic", "2026-12-09T00:00:00Z")
        .await
        .unwrap();
    add(
        &writer,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_004),
        "WAL Preflight",
    )
    .await;
    sqlx::query("INSERT INTO player_gardens (player_id, garden_name) VALUES (1, 'Home')")
        .execute(&writer.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO canonical_retained_sections (player_id, section, body_json) VALUES (1, ?, ?)",
    )
    .bind("m1_boot_v1_2.mails")
    .bind(r#"{"state":"known","mails":[{"mail_id":51,"model_id":0,"mail_state":2,"sender":"Sys","send_time":1700000000,"content_type":1,"title":"WAL","content":"Box","overdueDay":7,"reward":[],"items":[{"itemId":102,"num":30}],"is_questionnaire":false,"collect_status":false,"is_gem_duel":false}]}"#)
    .execute(&writer.pool)
    .await
    .unwrap();
    let wal = sidecar_path(&db_path, "-wal");
    let shm = sidecar_path(&db_path, "-shm");
    assert!(wal.exists() && shm.exists());
    let before_entries: BTreeSet<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();

    let preflight = SqliteStore::open_disposable_preflight_in(&db_path, &scratch_parent.0)
        .await
        .unwrap();
    let max_v: i64 = sqlx::query_scalar("SELECT max(version) FROM schema_migrations")
        .fetch_one(&preflight.store().pool)
        .await
        .unwrap();
    assert_eq!(max_v, EXPECTED_SCHEMA_VERSION);
    let boot_mails = preflight
        .store()
        .boot_state(PlayerId(1), Query::Mail)
        .await
        .unwrap();
    assert!(
        boot_mails
            .body
            .as_deref()
            .is_some_and(|s| s.contains("\"itemId\":102")),
        "expected normalized itemId in mail boot payload: {:?}",
        boot_mails.body
    );
    preflight.close().await.unwrap();
    assert_eq!(fs::read_dir(&scratch_parent.0).unwrap().count(), 0);
    let after_active_entries: BTreeSet<_> = fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(before_entries, after_active_entries);

    // Synthesize an orphaned `-wal` pair with NO `-shm` sidecar in the source directory.
    writer.close().await;
    let writer2 = SqliteStore::open_at_schema_max_version(&db_path, 6)
        .await
        .unwrap();
    sqlx::query("UPDATE players SET sign = 'uncheckpointed' WHERE player_id = 1")
        .execute(&writer2.pool)
        .await
        .unwrap();
    let wal_bytes = fs::read(&wal).unwrap();
    assert!(!wal_bytes.is_empty(), "expected uncheckpointed WAL frames");
    let db_bytes = fs::read(&db_path).unwrap();
    writer2.close().await;
    fs::write(&db_path, &db_bytes).unwrap();
    fs::write(&wal, &wal_bytes).unwrap();
    let _ = fs::remove_file(&shm);
    assert!(wal.exists() && !shm.exists());

    let preflight2 = SqliteStore::open_disposable_preflight_in(&db_path, &scratch_parent.0)
        .await
        .unwrap();
    let sign = preflight2.store().read_sign(PlayerId(1)).await.unwrap();
    assert_eq!(sign, "uncheckpointed");
    preflight2.close().await.unwrap();
    assert!(!shm.exists(), "source directory must remain sidefile-free");
    assert_eq!(fs::read(&db_path).unwrap(), db_bytes);
    assert_eq!(fs::read(&wal).unwrap(), wal_bytes);
    assert_eq!(fs::read_dir(&scratch_parent.0).unwrap().count(), 0);
}

#[tokio::test]
async fn schema_compatibility_fails_closed_on_newer_and_incompatible_versions() {
    let dir = Sandbox::new("schema-compat");
    let scratch_parent = Sandbox::new("schema-compat-scratch");
    let db_path = dir.0.join("test.sqlite3");

    let store = open(&dir).await;
    store
        .set_metadata(&"a".repeat(64), "synthetic", "2026-12-09T00:00:00Z")
        .await
        .unwrap();
    add(
        &store,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_005),
        "Schema Compat",
    )
    .await;

    // 1. Unsupported newer migration version (99) must fail closed in BOTH open() and preflight().
    store
        .record_test_migration_row(99, "future_schema_99", true)
        .await
        .unwrap();
    store.checkpoint_for_publication().await.unwrap();
    store.close().await;
    let snapshot_bytes = fs::read(&db_path).unwrap();

    assert!(SqliteStore::open(&db_path, 1).await.is_err());
    assert!(
        SqliteStore::open_disposable_preflight_in(&db_path, &scratch_parent.0)
            .await
            .is_err()
    );
    assert_eq!(fs::read(&db_path).unwrap(), snapshot_bytes);
    assert_eq!(fs::read_dir(&scratch_parent.0).unwrap().count(), 0);

    // 2. Incompatible non-v3 schema_version (2) must fail closed in BOTH open() and preflight().
    let legacy_path = dir.0.join("legacy_v2.sqlite3");
    let legacy_pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&legacy_path)
                .create_if_missing(true),
        )
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE save_metadata (
            singleton INTEGER PRIMARY KEY,
            schema_version INTEGER NOT NULL,
            catalog_manifest_sha256 TEXT NOT NULL
        );
        INSERT INTO save_metadata VALUES (1, 2, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa');",
    )
    .execute(&legacy_pool)
    .await
    .unwrap();
    legacy_pool.close().await;
    let legacy_bytes = fs::read(&legacy_path).unwrap();

    assert!(SqliteStore::open(&legacy_path, 1).await.is_err());
    assert!(
        SqliteStore::open_disposable_preflight_in(&legacy_path, &scratch_parent.0)
            .await
            .is_err()
    );
    assert_eq!(fs::read(&legacy_path).unwrap(), legacy_bytes);
    assert_eq!(fs::read_dir(&scratch_parent.0).unwrap().count(), 0);

    // 3. Incomplete/failed migration (success = 0) must fail closed.
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&db_path)
                .create_if_missing(false),
        )
        .await
        .unwrap();
    sqlx::query("DELETE FROM schema_migrations WHERE version = 99")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE schema_migrations SET success = 0 WHERE version = 12")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let _ = fs::remove_file(sidecar_path(&db_path, "-wal"));
    let _ = fs::remove_file(sidecar_path(&db_path, "-shm"));
    let bad_mig_bytes = fs::read(&db_path).unwrap();

    assert!(SqliteStore::open(&db_path, 1).await.is_err());
    assert!(
        SqliteStore::open_disposable_preflight_in(&db_path, &scratch_parent.0)
            .await
            .is_err()
    );
    assert_eq!(fs::read(&db_path).unwrap(), bad_mig_bytes);
    assert_eq!(fs::read_dir(&scratch_parent.0).unwrap().count(), 0);
}

struct TestRules;
impl lh_application::layout::FurnitureRules for TestRules {
    fn points(&self, _: u32) -> Option<u32> {
        Some(1)
    }
    fn bag_tag(&self, _: u32) -> Result<u32, StoreError> {
        Ok(1)
    }
}

#[tokio::test]
async fn w1_garden_competing_holds_replay_and_rollback() {
    use lh_application::layout::{LayoutEdit, edit_layout};
    let dir = Sandbox::new("w1-garden-g4");
    let store = open(&dir).await;
    let player = PlayerId(1);
    add(
        &store,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    store.fixture_garden(player, "Test", 9, 1, 0).await.unwrap();
    let hand = |key| edit_layout(&store, player, key, LayoutEdit::Hold(9), &TestRules);
    let (left, right) = tokio::join!(hand("first"), hand("second"));
    let (key, win, lose) = if left.is_ok() {
        ("first", left, right)
    } else {
        ("second", right, left)
    };
    let id = win.unwrap().hand_id;
    assert!(matches!(
        lose,
        Err(ServiceError::Store(StoreError::InsufficientFurniture))
    ));
    let again = hand(key).await.unwrap();
    assert!(again.replay);
    assert_eq!(again.hand_id, id);
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        0
    );
    let place = |item| {
        LayoutEdit::Place(
            Placement::new(
                FurnitureInstanceId(id),
                ItemTemplateId(item),
                [0.; 3],
                [0.; 3],
                0,
            )
            .unwrap(),
        )
    };
    // Failure after releasing the hold must roll back its DELETE and packet claim.
    assert!(
        edit_layout(&store, player, "place", place(10), &TestRules)
            .await
            .is_err()
    );
    edit_layout(&store, player, "place", place(9), &TestRules)
        .await
        .unwrap();
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        0
    );
    sqlx::query("CREATE TRIGGER w1_abort BEFORE UPDATE ON player_gardens BEGIN SELECT RAISE(ABORT,'fault after stock and layout'); END")
        .execute(&store.pool).await.unwrap();
    assert!(
        edit_layout(&store, player, "clear", LayoutEdit::Clear, &TestRules)
            .await
            .is_err()
    );
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        0
    );
    assert_eq!(
        store.read_fixture_garden(player).await.unwrap(),
        vec![(id, 9)]
    );
    sqlx::query("DROP TRIGGER w1_abort")
        .execute(&store.pool)
        .await
        .unwrap();
    edit_layout(&store, player, "clear", LayoutEdit::Clear, &TestRules)
        .await
        .unwrap();
    store.close().await;
    let reopened = open(&dir).await;
    assert_eq!(
        reopened
            .read_test_stackable_balance(player, 9)
            .await
            .unwrap(),
        1
    );
    let receipt = edit_layout(&reopened, player, key, LayoutEdit::Hold(9), &TestRules)
        .await
        .unwrap();
    assert_eq!(receipt.hand_id, id);
    assert!(receipt.replay);
    assert_eq!(
        reopened
            .read_test_stackable_balance(player, 9)
            .await
            .unwrap(),
        1
    );
    reopened.close().await;
}

#[tokio::test]
async fn w1_upgrade_old_unpaid_hand_is_not_a_refund() {
    use lh_application::layout::{LayoutEdit, edit_layout};
    let dir = Sandbox::new("w1-garden-upgrade");
    let old = SqliteStore::open_at_schema_max_version(&dir.0.join("test.sqlite3"), 19)
        .await
        .unwrap();
    let player = PlayerId(1);
    add(&old, 1, UidTier::Standard, PlayerLabel(2_000_000), "old").await;
    old.fixture_garden(player, "Garden", 9, 1, 0).await.unwrap();
    sqlx::query("INSERT INTO player_handing_furniture VALUES(1,22,9)")
        .execute(&old.pool)
        .await
        .unwrap();
    old.close().await;
    let store = open(&dir).await;
    edit_layout(&store, player, "cancel", LayoutEdit::Cancel(22), &TestRules)
        .await
        .unwrap();
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        1
    );
    store.check_integrity().await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w1_insufficient_scheme_and_over_limit_are_atomic() {
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::layout::{LayoutEdit, edit_layout};
    let dir = Sandbox::new("w1-garden-boundary");
    let store = open(&dir).await;
    let player = PlayerId(1);
    add(
        &store,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    store.fixture_garden(player, "Test", 9, 0, 2).await.unwrap();
    let edit = |key, command| edit_layout(&store, player, key, command, &TestRules);
    edit("save", LayoutEdit::Save(1)).await.unwrap();
    edit("clear", LayoutEdit::Clear).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.adjust_stackable(player, 9, 1, -1).await.unwrap(),
        Some(1)
    );
    tx.commit().await.unwrap();
    assert!(matches!(
        edit("apply", LayoutEdit::Apply(1)).await,
        Err(ServiceError::Store(StoreError::InsufficientFurniture))
    ));
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        1
    );
    assert!(store.read_fixture_garden(player).await.unwrap().is_empty());
    sqlx::query("UPDATE player_gardens SET furniture_limit_num=0")
        .execute(&store.pool)
        .await
        .unwrap();
    let chair = Placement::new(
        FurnitureInstanceId(42),
        ItemTemplateId(9),
        [0.; 3],
        [0.; 3],
        0,
    )
    .unwrap();
    assert!(edit("place", LayoutEdit::Place(chair)).await.is_err());
    assert_eq!(
        store.read_test_stackable_balance(player, 9).await.unwrap(),
        1
    );
    assert!(store.read_fixture_garden(player).await.unwrap().is_empty());
    store.close().await;
}

#[tokio::test]
async fn w2a_gacha_import_input_and_receipt_are_transactional() {
    use lh_application::handlers::gacha::{BannerState, GachaImportReceipt, GachaRepository};
    let dir = Sandbox::new("w2a-gacha");
    let store = open(&dir).await;
    let player = PlayerId(1);
    add(
        &store,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    let mut tx = store.begin().await.unwrap();
    assert!(
        tx.read_gacha_import(player)
            .await
            .unwrap()
            .unwrap()
            .history
            .is_none()
    );
    sqlx::query("INSERT INTO canonical_retained_sections(player_id,section,body_json) VALUES (1,'canonical_dmp_v3.gacha_history',?)")
        .bind(r#"{"records":[{"gacha_id":2000,"gacha_times":372}]}"#).execute(&mut *tx.0).await.unwrap();
    sqlx::query("INSERT INTO player_gacha_records(player_id,gacha_id,item_id,gacha_time) VALUES (1,2000,101,1)")
        .execute(&mut *tx.0).await.unwrap();
    let input = tx.read_gacha_import(player).await.unwrap().unwrap();
    assert!(input.history.is_some());
    assert_eq!(input.record_counts.get(&2000), Some(&1));
    tx.record_gacha_import(
        player,
        &GachaImportReceipt {
            history_rows: 1,
            boot_rows: 0,
            legacy_rows: 0,
            already_equal: 0,
            source_sha256: "a".repeat(64),
            catalog_sha256: "b".repeat(64),
            normalized_sha256: "c".repeat(64),
        },
    )
    .await
    .unwrap();
    assert!(tx.read_gacha_import(player).await.unwrap().is_none());
    tx.rollback().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let input = tx.read_gacha_import(player).await.unwrap().unwrap();
    assert!(input.history.is_none());
    assert!(input.record_counts.is_empty());
    tx.save_banner_state(
        player,
        &BannerState {
            gacha_id: 2000,
            gacha_times: 3,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(tx.read_gacha_import(player).await.is_err());
    assert_eq!(
        tx.load_banner_state(player, 2000)
            .await
            .unwrap()
            .gacha_times,
        3
    );
    tx.rollback().await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w2b1_upgrade_anchors_only_known_finished_challenge_times() {
    use lh_application::handlers::exploration::{ExplorationReader, ExplorationRepository};
    let dir = Sandbox::new("w2b1-challenge-ms");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 23)
        .await
        .unwrap();
    add(
        &old,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    sqlx::query(
        "INSERT INTO player_riddles_and_challenges(player_id,kind,entry_id,state,use_time,star)
         VALUES(1,'challenge',400001,1,2126,1), (1,'challenge',400002,0,0,2)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    old.close().await;
    for _ in 0..2 {
        let reopened = open(&dir).await;
        assert_eq!(
            reopened
                .completed_challenge_times(PlayerId(1))
                .await
                .unwrap(),
            vec![(400001, 2126)]
        );
        let mut tx = reopened.begin().await.unwrap();
        let legacy = tx
            .load_challenge_or_riddle(PlayerId(1), "challenge", 400001)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(legacy.last_time.wire(), 2126);
        assert_eq!(
            legacy.best_time.map(lh_types::ChallengeDurationMs::wire),
            Some(2126)
        );
        assert_eq!(legacy.last_star, None);
        tx.commit().await.unwrap();
        reopened.check_integrity().await.unwrap();
        reopened.close().await;
    }
}

#[tokio::test]
async fn w3a_migration_0028_life_skill_study_dig_cooldowns_and_all_life_achieves() {
    use lh_application::boot::{BootReader, Query};
    use lh_application::handlers::exploration::ExplorationRepository;
    use lh_application::handlers::life_and_crafting::{LifeReader, LifeRepository, LifeSkillRow};
    use lh_application::ports::UnitOfWork;

    let dir = Sandbox::new("w3a-m28");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 27)
        .await
        .unwrap();
    add(
        &old,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    old.close().await;

    let reopened = open(&dir).await;
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM schema_migrations")
        .fetch_one(&reopened.pool)
        .await
        .unwrap();
    assert_eq!(version, EXPECTED_SCHEMA_VERSION);

    let player = PlayerId(1);
    let mut tx = reopened.begin().await.unwrap();
    tx.upsert_life_skill(
        player,
        &LifeSkillRow {
            life_type: 2,
            skill_id: 20100,
            level: 0,
            start_study_time: 1000,
            studying_level: 1,
            study_finish_time: 4600,
        },
    )
    .await
    .unwrap();
    let due = tx.list_all_studying_life_skills_tx(player).await.unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].studying_level, due[0].study_finish_time), (1, 4600));

    assert_eq!(tx.treasure_dig_last_time(player, 3704).await.unwrap(), 0);
    tx.save_treasure_dig_time(player, 3704, 12345)
        .await
        .unwrap();
    assert_eq!(
        tx.treasure_dig_last_time(player, 3704).await.unwrap(),
        12345
    );

    let fish_ach = tx
        .increment_life_achieve(player, 2, 920_001, 1)
        .await
        .unwrap();
    assert_eq!(
        (fish_ach.achieve_id, fish_ach.count, fish_ach.rewarded),
        (920_001, 1, false)
    );
    tx.increment_gather_life_achieve(player, 600_001, 2)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Verify BootReader loads life_achieve rows and materializes life_boot JSON for Fishing (2) and LifeGather (6).
    for (lt, expected_id) in [(2_i32, 920_001_u32), (6_i32, 600_001_u32)] {
        let saved = BootReader::boot_state(&reopened, player, Query::Life(lt))
            .await
            .unwrap();
        assert!(
            saved.body.is_some(),
            "missing life_boot body for Query::Life({lt})"
        );
        assert!(
            saved
                .life_achieves
                .iter()
                .any(|a| a.achieve_id == expected_id && a.count > 0),
            "expected achieve {expected_id} in Boot Query::Life({lt}): {:?}",
            saved.life_achieves
        );
    }
    let due_ro = reopened.list_life_skills(player, 2).await.unwrap();
    assert_eq!(due_ro.len(), 1);
    assert_eq!((due_ro[0].level, due_ro[0].studying_level), (0, 1));

    reopened.check_integrity().await.unwrap();
    reopened.close().await;
}

#[tokio::test]
async fn w3b_migration_0029_cutover_fk_and_double_reopen_idempotency() {
    use lh_application::handlers::companions_and_dispatch::CompanionsReader;
    use lh_application::handlers::world_and_scene::{SceneReader, SceneRepository};
    use lh_application::ports::UnitOfWork;
    use lh_domain::scene::SceneSeat;

    let dir = Sandbox::new("w3b-m29");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 28)
        .await
        .unwrap();
    let player = PlayerId(1);
    add(
        &old,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_042),
        "w3b-fixture",
    )
    .await;

    // Seed legacy second-scale Explore & Interval rows, canonical explore_collection_flags,
    // legacy moon_spot row, legacy bless node, and placed furniture + character.
    sqlx::query(
        "INSERT INTO player_explore_dispatches
         (player_id, is_activity, explore_id, times, start_time, is_quick_finish, collect_items_json, collect_reward)
         VALUES (1, 0, 10101, 2, 1760000000, 0, '[109]', 0)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO player_intervals
         (player_id, interval_id, explore_id, start_time, end_time, is_start, state_json)
         VALUES (1, 1, 101, 1760000000, 1760003600, 1, '{}')",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO canonical_retained_sections (player_id, section, body_json)
         VALUES (1, 'canonical_dmp_v3.exploration_moons', ?)",
    )
    .bind(
        serde_json::json!({
            "explore_collection_flags": [
                {"explore_id": 10101, "collected_items": [109], "perfect_reward_status": 0},
                {"explore_id": 10301, "collected_items": [10, 101, 102, 481, 491], "perfect_reward_status": 2}
            ]
        })
        .to_string(),
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO player_moons_and_voice_regions
         (player_id, kind, entry_id, scene_id, interacted, data_json)
         VALUES (1, 'moon_spot', 3501, 9999, 1, '{\"instance_id\": 7, \"create_time\": 1760000000}')",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO player_characters (player_id, character_id, level, max_level, exp, star)
         VALUES (1, 101, 1, 20, 0, 0), (1, 102, 1, 20, 0, 0)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT OR IGNORE INTO player_gardens (player_id, garden_name)
         VALUES (1, 'w3b-garden')",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO garden_placed_furniture
         (player_id, furniture_instance_id, furniture_item_id, pos_x, pos_y, pos_z, rot_x, rot_y, rot_z, layer_num)
         VALUES (1, 7001, 5042306, 0, 0, 0, 0, 0, 0, 0)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO garden_character_seats (player_id, character_id, furniture_id, seat_id)
         VALUES (1, 101, 7001, 0)",
    )
    .execute(&old.pool)
    .await
    .unwrap();
    old.close().await;

    // First reopen runs migration 0029; place negative static chair seat and remove placed furniture to test trigger.
    let s1 = open(&dir).await;
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM schema_migrations")
        .fetch_one(&s1.pool)
        .await
        .unwrap();
    assert_eq!(version, EXPECTED_SCHEMA_VERSION);
    let fk_rows: Vec<(String, i64, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&s1.pool)
        .await
        .unwrap();
    assert!(fk_rows.is_empty(), "FK check failed: {fk_rows:?}");
    s1.check_integrity().await.unwrap();

    let dispatches = s1.list_explore_dispatches(player).await.unwrap();
    assert_eq!(dispatches.len(), 2);
    assert_eq!(dispatches[0].start_time, 1_760_000_000_000);
    assert_eq!(dispatches[0].collect_items, vec![109]);
    assert!(dispatches[1].collect_reward);
    assert_eq!(dispatches[1].collect_items, vec![10, 101, 102, 481, 491]);

    let iv = s1.load_interval_state(player).await.unwrap();
    assert_eq!(
        (iv.start_time, iv.end_time, iv.is_start),
        (1_760_000_000_000, 1_760_003_600_000, true)
    );

    let spots = s1
        .list_room_moon_spots(9999, 2_000_042, 1_760_100_000)
        .await
        .unwrap();
    assert_eq!(spots.len(), 1);
    assert_eq!((spots[0].spot_id, spots[0].instance_id), (3501, 7));

    // Place character 102 on a negative int64 static chair, then delete furniture 7001:
    // trigger removes 101's furniture seat while leaving static seat -42 intact.
    let mut tx = s1.begin().await.unwrap();
    tx.place_character(
        player,
        102,
        SceneSeat {
            furniture_id: -42,
            seat_id: 1,
        },
        false,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        "DELETE FROM garden_placed_furniture WHERE player_id = 1 AND furniture_instance_id = 7001",
    )
    .execute(&s1.pool)
    .await
    .unwrap();
    let seats_after = s1.character_seats(player).await.unwrap();
    assert_eq!(
        seats_after,
        vec![(
            102,
            SceneSeat {
                furniture_id: -42,
                seat_id: 1,
            }
        )]
    );
    s1.close().await;

    // Second reopen (G3 idempotency): values and integrity remain identical.
    let s2 = open(&dir).await;
    s2.check_integrity().await.unwrap();
    assert_eq!(s2.list_explore_dispatches(player).await.unwrap().len(), 2);
    assert_eq!(s2.character_seats(player).await.unwrap(), seats_after);
    s2.close().await;
}

#[tokio::test]
async fn hotfix_w3_default_outfit_dye_plan_preserves_existing_colors() {
    use lh_application::handlers::{
        fashion_and_appearance::FashionAppearanceRepository, item_ops::BatchInventoryRepository,
    };
    let dir = Sandbox::new("w3-hotfix-dye");
    let path = dir.0.join("test.sqlite3");
    let old = SqliteStore::open_at_schema_max_version(&path, 29)
        .await
        .unwrap();
    let player = PlayerId(1);
    add(
        &old,
        1,
        UidTier::Standard,
        PlayerLabel(2_000_000),
        "fixture",
    )
    .await;
    sqlx::query("INSERT INTO player_owned_fashions VALUES(1,8001),(1,8002)")
        .execute(&old.pool)
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO player_fashion_dye_schemes VALUES(1,8001,0,0,'[{"pos":1,"red":17,"green":22,"blue":3}]')"#)
        .execute(&old.pool).await.unwrap();
    old.close().await;
    let store = open(&dir).await;
    let mut tx = store.begin().await.unwrap();
    for outfit in [8001, 8002, 8003] {
        if outfit == 8003 {
            assert!(tx.grant_fashion(player, outfit).await.unwrap());
        }
        let plans = tx.load_dye_schemes(player, outfit).await.unwrap();
        assert_eq!(plans.len(), 1);
        assert!(plans[0].is_unlocked);
        assert_eq!(plans[0].scheme_index, 0);
        if outfit == 8001 {
            assert_eq!(plans[0].colors[0].red, 17);
        }
    }
    tx.commit().await.unwrap();
    store.check_integrity().await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn c06_receipt_stats_and_safe_prune_preserve_coupled_rows() {
    use lh_application::settlement::SettlementReceiptRepository;
    let dir = Sandbox::new("c06-receipts");
    let store = open(&dir).await;
    let player = PlayerId(1);
    add(&store, 1, UidTier::Standard, PlayerLabel(2_000_001), "c06").await;

    let mut tx = store.begin().await.unwrap();
    // 1. Transient receipt (explicitly allowlisted command) + non-allowlisted business receipt
    for i in 0..20_u32 {
        let _ = tx
            .claim(player, &format!("tmp:{i}"), "noop", b"payload")
            .await
            .unwrap();
    }
    let _ = tx
        .claim(player, "biz:1", "chest_claim_history", b"b")
        .await
        .unwrap();
    // 2. Coupled photo_copy_dye receipt (MUST be preserved)
    let _ = tx
        .claim(player, "photo:1", "photo_copy_dye:abc123", b"p")
        .await
        .unwrap();
    // 3. Coupled garden_hand_id receipt (MUST be preserved)
    let _ = tx
        .claim(player, "garden:1", "garden_hold", b"g")
        .await
        .unwrap();
    sqlx::query(
        "UPDATE applied_commands SET garden_hand_id = 77 WHERE player_id = ? AND request_key = 'garden:1'",
    )
    .bind(player.0)
    .execute(&mut *tx.0)
    .await
    .unwrap();
    // 4. Coupled settlement_action_receipts FK row (MUST be preserved)
    let _ = tx
        .claim(player, "settle:1", "chest_open", b"s")
        .await
        .unwrap();
    tx.save_scoped_receipt(player, "settle:1", None, b"outcome".to_vec())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (before_ac, before_ac_bytes, before_sr, _) = store.receipt_storage_stats().await.unwrap();
    assert_eq!((before_ac, before_sr), (24, 1));
    assert!(before_ac_bytes > 0);

    // Empty allowlist must prune nothing (fail-safe default).
    assert_eq!(store.prune_transient_receipts(3, &[]).await.unwrap(), 0);

    // Keep only the 3 newest rows; ONLY explicitly allowlisted "noop" rows may be pruned.
    let pruned = store.prune_transient_receipts(3, &["noop"]).await.unwrap();
    assert!(
        pruned >= 17,
        "expected >=17 transient rows pruned, got {pruned}"
    );

    let preserved_keys: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM applied_commands WHERE player_id = ? ORDER BY request_key",
    )
    .bind(player.0)
    .fetch_all(&store.pool)
    .await
    .unwrap();
    for required in ["biz:1", "photo:1", "garden:1", "settle:1"] {
        assert!(
            preserved_keys.iter().any(|k| k == required),
            "coupled/non-allowlisted receipt {required} must never be pruned: {preserved_keys:?}"
        );
    }
    store.check_integrity().await.unwrap();
    store.close().await;
}

/// Adds the migration a future backend would have applied, with the oldest reader it declares.
async fn record_future_migration(store: &SqliteStore, version: i64, min_reader: Option<i64>) {
    store
        .record_test_migration_row(version, "future", true)
        .await
        .unwrap();
    if let Some(min_reader) = min_reader {
        sqlx::query("INSERT INTO schema_compatibility (version, min_reader_version) VALUES (?, ?)")
            .bind(version)
            .bind(min_reader)
            .execute(&store.pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn newer_save_opens_only_when_it_declares_this_binary_can_read_it() {
    const CURRENT: i64 = EXPECTED_SCHEMA_VERSION;
    for (name, future, opens) in [
        ("additive", vec![(CURRENT + 1, Some(CURRENT))], true),
        ("breaking", vec![(CURRENT + 1, Some(CURRENT + 1))], false),
        ("undeclared", vec![(CURRENT + 1, None)], false),
        (
            "additive-after-breaking",
            vec![
                (CURRENT + 1, Some(CURRENT + 1)),
                (CURRENT + 2, Some(CURRENT)),
            ],
            false,
        ),
        (
            "two-additive",
            vec![(CURRENT + 1, Some(CURRENT)), (CURRENT + 2, Some(CURRENT))],
            true,
        ),
    ] {
        let dir = Sandbox::new(&format!("compat-{name}"));
        let store = open(&dir).await;
        add(
            &store,
            1,
            UidTier::Standard,
            PlayerLabel(2_000_100),
            "Compat",
        )
        .await;
        for (version, min_reader) in future {
            record_future_migration(&store, version, min_reader).await;
        }
        store.close().await;

        let reopened = SqliteStore::open(&dir.0.join("test.sqlite3"), 1).await;
        assert_eq!(reopened.is_ok(), opens, "{name}");
        match reopened {
            Ok(store) => {
                assert_eq!(store.player(PlayerId(1)).await.unwrap().name, "Compat");
                store.close().await;
            }
            Err(error) => assert!(format!("{error:?}").contains("newer schema"), "{error:?}"),
        }
    }
}

#[test]
fn every_migration_after_0035_declares_its_oldest_reader() {
    for migration in MIGRATIONS.iter().filter(|m| m.version >= 35) {
        let expected = format!("VALUES ({},", migration.version);
        assert!(
            migration
                .sql
                .as_str()
                .contains("INSERT INTO schema_compatibility")
                && migration.sql.as_str().contains(&expected),
            "migration {} must add its schema_compatibility row",
            migration.version
        );
    }
}

#[tokio::test]
async fn first_wish_list_edit_starts_from_the_imported_list() {
    use lh_application::{
        boot::{BootReader, Query},
        handlers::wish_list::{WishListRepository, WishRow},
    };
    let sandbox = Sandbox::new("wish-list");
    let store = open(&sandbox).await;
    add(&store, 1, UidTier::Owner, OWNER_LABEL, "AnhDat").await;
    let imported = r#"{"state":"known","players":{
        "1":{"playerId":1,"wishList":[{"shopId":5,"gridId":6,"poolId":7,"createTime":8}],"weekSendCount":0},
        "2":{"playerId":2,"wishList":[],"weekSendCount":3}}}"#;
    sqlx::query(
        "INSERT INTO canonical_retained_sections (player_id,section,body_json) VALUES (1,?,?)",
    )
    .bind(Query::Wish(1).section())
    .bind(imported)
    .execute(&store.pool)
    .await
    .unwrap();
    let player = PlayerId(1);
    let mut tx = store.begin().await.unwrap();
    let mut rows = tx.load_wish_list(player).await.unwrap();
    assert_eq!((rows[0].shop_id, rows[0].create_time), (5, 8));
    rows.push(WishRow {
        shop_id: 9,
        grid_id: 1,
        pool_id: 2,
        create_time: 10,
    });
    tx.save_wish_list(player, &rows, 0).await.unwrap();
    assert_eq!(tx.load_wish_list(player).await.unwrap(), rows);
    tx.commit().await.unwrap();

    let read = async |owner| {
        let saved = store.boot_state(player, Query::Wish(owner)).await.unwrap();
        serde_json::from_str::<serde_json::Value>(&saved.body.unwrap()).unwrap()
    };
    let own = read(1).await;
    assert_eq!(own["players"]["1"]["wishList"], serde_json::json!(rows));
    assert_eq!(own["players"]["2"]["weekSendCount"], 3);
    // Someone else's list still comes from the import alone.
    let source: serde_json::Value = serde_json::from_str(imported).unwrap();
    assert_eq!(read(2).await, source);
}
