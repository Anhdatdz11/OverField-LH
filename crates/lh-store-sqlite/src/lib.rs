#![forbid(unsafe_code)]

mod ability;
mod account_social;
mod activities;
mod boot;
mod canonical;
mod character_equipment;
mod combat;
mod companions;
mod economy;
mod exploration;
mod fashion;
mod gacha;
mod garden;
mod item_ops;
mod life;
mod progression;
mod restoration;
mod scene;
mod settlement;
pub mod social;
mod state;
mod timeline;
mod wish_list;
pub use restoration::CaptureState;

use lh_application::{
    MutationEffect,
    ports::{Repository, StoreError, UnitOfWork},
};
use lh_domain::{Profile, Sign};
use lh_types::{PlayerId, PlayerLabel, UidTier};
use sqlx::{
    Sqlite, SqlitePool, Transaction,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

static MIGRATIONS: Migrator = Migrator {
    table_name: std::borrow::Cow::Borrowed("schema_migrations"),
    // `validate_schema_compatibility` runs first and is the stricter check: it accepts unknown
    // migrations only when the save itself says this binary can still read it.
    ignore_missing: true,
    ..sqlx::migrate!()
};

pub struct SqliteStore {
    pool: SqlitePool,
}

pub struct DisposablePreflightStore {
    store: SqliteStore,
    dir: tempfile::TempDir,
}

impl DisposablePreflightStore {
    pub fn store(&self) -> &SqliteStore {
        &self.store
    }

    pub async fn close(self) -> Result<(), StoreError> {
        self.store.close().await;
        self.dir.close().map_err(backend)
    }
}

impl SqliteStore {
    pub async fn open_read_only(path: &Path) -> Result<Self, StoreError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .read_only(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(backend)?;
        Ok(Self { pool })
    }

    pub async fn open_disposable_preflight(
        path: &Path,
    ) -> Result<DisposablePreflightStore, StoreError> {
        open_disposable_preflight_in(path, &std::env::temp_dir()).await
    }

    pub async fn open_disposable_preflight_in(
        path: &Path,
        scratch_parent: &Path,
    ) -> Result<DisposablePreflightStore, StoreError> {
        open_disposable_preflight_in(path, scratch_parent).await
    }

    pub async fn catalog_pin(&self) -> Result<String, StoreError> {
        sqlx::query_scalar("SELECT catalog_manifest_sha256 FROM save_metadata WHERE singleton = 1")
            .fetch_one(&self.pool)
            .await
            .map_err(backend)
    }

    /// C06: Reports receipt row counts and approximate BLOB sizes without mutating data.
    pub async fn receipt_storage_stats(&self) -> Result<(i64, i64, i64, i64), StoreError> {
        let (ac_rows, ac_bytes): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(payload)), 0) FROM applied_commands",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(backend)?;
        let (sr_rows, sr_bytes): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(outcome)), 0) FROM settlement_action_receipts",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(backend)?;
        Ok((ac_rows, ac_bytes, sr_rows, sr_bytes))
    }

    /// C06: Safely prunes old transient `applied_commands` rows ONLY for explicitly allowlisted
    /// command names, never enabled by default, while preserving:
    /// - rows carrying `garden_hand_id` (used for furniture hand ID monotonicity),
    /// - rows with `command LIKE 'photo_copy_dye:%'` (used for photo download counts),
    /// - rows referenced by `settlement_action_receipts` (FK + business history),
    /// - any command NOT listed in `allowed_commands`,
    /// - the newest `keep_recent_per_player` rows per player.
    pub async fn prune_transient_receipts(
        &self,
        keep_recent_per_player: i64,
        allowed_commands: &[&str],
    ) -> Result<u64, StoreError> {
        if allowed_commands.is_empty() {
            return Ok(0);
        }
        let keep = keep_recent_per_player.max(0);
        let mut qb = sqlx::QueryBuilder::new(
            "DELETE FROM applied_commands
             WHERE garden_hand_id IS NULL
               AND command NOT LIKE 'photo_copy_dye:%'
               AND NOT EXISTS (
                   SELECT 1 FROM settlement_action_receipts s
                   WHERE s.player_id = applied_commands.player_id
                     AND s.request_key = applied_commands.request_key
               )
               AND command IN (",
        );
        let mut separated = qb.separated(", ");
        for cmd in allowed_commands {
            separated.push_bind(*cmd);
        }
        separated.push_unseparated(
            ") AND rowid NOT IN (
                   SELECT rowid FROM (
                       SELECT rowid,
                              ROW_NUMBER() OVER (PARTITION BY player_id ORDER BY rowid DESC) AS rn
                       FROM applied_commands
                   )
                   WHERE rn <= ",
        );
        qb.push_bind(keep);
        qb.push(")");
        let result = qb.build().execute(&self.pool).await.map_err(backend)?;
        Ok(result.rows_affected())
    }
    pub async fn is_seeded_standard_profile(
        &self,
        player: lh_types::PlayerId,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM accounts, save_metadata
            WHERE accounts.player_id = ?1 AND accounts.uid_tier = 3 AND save_metadata.singleton = 1
            AND save_metadata.source_archive_id = 'none')
            AND NOT EXISTS (SELECT 1 FROM player_onboarding
            WHERE player_id = ?1 AND origin IN ('new_day0', 'v2_recovered'))",
        )
        .bind(player.0)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)
    }

    pub async fn has_any_character(&self, player: PlayerId) -> Result<bool, StoreError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM player_characters WHERE player_id = ?)")
            .bind(player.0)
            .fetch_one(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn load_onboarding(
        &self,
        player: PlayerId,
    ) -> Result<Option<lh_application::onboarding::OnboardingRow>, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        crate::progression::load_onboarding_conn(&mut conn, player).await
    }

    pub async fn next_standard_player_id(&self) -> Result<u32, StoreError> {
        let max_id: Option<i64> = sqlx::query_scalar("SELECT MAX(player_id) FROM accounts")
            .fetch_one(&self.pool)
            .await
            .map_err(backend)?;
        let next = max_id.unwrap_or(1_000_000).max(1_000_000) + 1;
        u32::try_from(next).map_err(|e| backend(std::io::Error::other(e)))
    }
    pub async fn open(path: &Path, max_connections: u32) -> Result<Self, StoreError> {
        if path.exists() {
            let probe_options = SqliteConnectOptions::new()
                .filename(path)
                .create_if_missing(false)
                .busy_timeout(Duration::from_secs(10));
            let probe_pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(probe_options)
                .await
                .map_err(backend)?;
            let check = validate_schema_compatibility(&probe_pool, false).await;
            probe_pool.close().await;
            check?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .min_connections(1)
            .max_connections(max_connections)
            .connect_with(options)
            .await
            .map_err(backend)?;
        if let Err(err) = async {
            validate_schema_compatibility(&pool, false).await?;
            MIGRATIONS.run(&pool).await.map_err(backend)
        }
        .await
        {
            pool.close().await;
            return Err(err);
        }
        Ok(Self { pool })
    }

    pub fn shared(&self) -> Self {
        Self {
            pool: self.pool.clone(),
        }
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn checkpoint_for_publication(&self) -> Result<(), StoreError> {
        let (busy, _, _): (i64, i64, i64) = sqlx::query_as("PRAGMA wal_checkpoint(TRUNCATE)")
            .fetch_one(&self.pool)
            .await
            .map_err(backend)?;
        if busy != 0 {
            return Err(backend(std::io::Error::other("SQLite checkpoint is busy")));
        }
        Ok(())
    }

    pub async fn check_integrity(&self) -> Result<(), StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        check_integrity(&mut conn).await
    }

    pub async fn set_metadata(
        &self,
        manifest: &str,
        archive: &str,
        utc: &str,
    ) -> Result<(), StoreError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(backend)?;
        sqlx::query("INSERT INTO save_metadata VALUES (1, 3, ?, ?, ?, ?) ON CONFLICT (singleton) DO NOTHING")
            .bind(manifest).bind(archive).bind(utc).bind(utc)
            .execute(&mut *tx).await.map_err(backend)?;
        let pin: String = sqlx::query_scalar(
            "SELECT catalog_manifest_sha256 FROM save_metadata WHERE singleton = 1",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(backend)?;
        if pin != manifest {
            return Err(backend(std::io::Error::other(
                "database uses a different catalog manifest",
            )));
        }
        tx.commit().await.map_err(backend)
    }

    pub async fn read_sign(&self, id: PlayerId) -> Result<String, StoreError> {
        sqlx::query_scalar("SELECT sign FROM players WHERE player_id = ?")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(backend)?
            .ok_or(StoreError::MissingPlayer)
    }

    pub async fn fixture_garden(
        &self,
        id: PlayerId,
        name: &str,
        item: u32,
        count: i64,
        placed: u32,
    ) -> Result<(), StoreError> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_gardens (player_id, garden_name, furniture_num) VALUES (?, ?, ?)",
        )
        .bind(id.0)
        .bind(name)
        .bind(placed)
        .execute(&mut *tx)
        .await
        .map_err(backend)?;
        sqlx::query("INSERT INTO player_items_stackable (player_id, item_id, bag_tab, count) VALUES (?, ?, 1, ?)")
            .bind(id.0).bind(item).bind(count).execute(&mut *tx).await.map_err(backend)?;
        for instance in 1..=placed {
            sqlx::query(
                "INSERT INTO garden_placed_furniture VALUES (?, ?, ?, ?, 0, 0, 0, 0, 0, 0)",
            )
            .bind(id.0)
            .bind(instance)
            .bind(item)
            .bind(instance)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
        }
        tx.commit().await.map_err(backend)
    }

    #[doc(hidden)]
    pub async fn open_at_schema_max_version(
        path: &Path,
        max_version: i64,
    ) -> Result<Self, StoreError> {
        use std::borrow::Cow;
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .min_connections(1)
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(backend)?;
        let subset = Migrator {
            migrations: Cow::Owned(
                MIGRATIONS
                    .iter()
                    .filter(|m| m.version <= max_version)
                    .cloned()
                    .collect(),
            ),
            table_name: Cow::Borrowed("schema_migrations"),
            ..Migrator::DEFAULT
        };
        if let Err(err) = subset.run(&pool).await.map_err(backend) {
            pool.close().await;
            return Err(err);
        }
        Ok(Self { pool })
    }

    #[doc(hidden)]
    pub async fn record_test_migration_row(
        &self,
        version: i64,
        description: &str,
        success: bool,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO schema_migrations (version, description, installed_on, success, checksum, execution_time)
             VALUES (?, ?, CURRENT_TIMESTAMP, ?, X'00', 1)
             ON CONFLICT (version) DO UPDATE SET description = excluded.description, success = excluded.success",
        )
        .bind(version)
        .bind(description)
        .bind(success)
        .execute(&self.pool)
        .await
        .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn set_test_migration_failed(&self, version: i64) -> Result<(), StoreError> {
        sqlx::query("UPDATE schema_migrations SET success = 0 WHERE version = ?")
            .bind(version)
            .execute(&self.pool)
            .await
            .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn delete_test_mail(&self, player: PlayerId, mail_id: u32) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM player_mails WHERE player_id = ? AND mail_id = ?")
            .bind(player.0)
            .bind(mail_id)
            .execute(&self.pool)
            .await
            .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn upsert_test_mail(
        &self,
        player: PlayerId,
        mail_id: u32,
        mail_state: i32,
        title: &str,
        items_json: &str,
        reward_json: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_mails (
                 player_id, mail_id, model_id, mail_state, sender, send_time, content_type,
                 title, content, overdue_day, reward_json, items_json,
                 is_questionnaire, collect_status, is_gem_duel, deleted
             ) VALUES (?, ?, 0, ?, 'Synthetic', 1700000000, 1, ?, 'Body', 30, ?, ?, FALSE, FALSE, FALSE, FALSE)
             ON CONFLICT (player_id, mail_id) DO UPDATE SET
                 mail_state = excluded.mail_state,
                 title = excluded.title,
                 items_json = excluded.items_json,
                 reward_json = excluded.reward_json,
                 deleted = FALSE",
        )
        .bind(player.0)
        .bind(mail_id)
        .bind(mail_state)
        .bind(title)
        .bind(reward_json)
        .bind(items_json)
        .execute(&self.pool)
        .await
        .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn read_test_mail_state(
        &self,
        player: PlayerId,
        mail_id: u32,
    ) -> Result<Option<(i32, bool, bool)>, StoreError> {
        sqlx::query_as(
            "SELECT mail_state, collect_status, deleted FROM player_mails WHERE player_id = ? AND mail_id = ?",
        )
        .bind(player.0)
        .bind(mail_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)
    }

    #[doc(hidden)]
    pub async fn read_test_stackable_balance(
        &self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<i64, StoreError> {
        let count: Option<i64> = sqlx::query_scalar(
            "SELECT count FROM player_items_stackable WHERE player_id = ? AND item_id = ?",
        )
        .bind(player.0)
        .bind(item_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        Ok(count.unwrap_or(0))
    }

    #[doc(hidden)]
    pub async fn seed_test_bless_node(
        &self,
        player: PlayerId,
        def_id: u32,
        level: u32,
        unlocked: bool,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_bless_nodes (player_id, def_id, level, unlocked)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, def_id) DO UPDATE SET
                 level = excluded.level,
                 unlocked = excluded.unlocked",
        )
        .bind(player.0)
        .bind(def_id)
        .bind(level)
        .bind(unlocked)
        .execute(&self.pool)
        .await
        .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn seed_test_legacy_zero_level_area(
        &self,
        player: PlayerId,
        area_id: u32,
        state: i32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_areas (player_id, area_id, state, level)
             VALUES (?, ?, ?, 0)
             ON CONFLICT (player_id, area_id) DO UPDATE SET
                 state = excluded.state,
                 level = 0",
        )
        .bind(player.0)
        .bind(area_id)
        .bind(state)
        .execute(&self.pool)
        .await
        .map_err(backend)?;
        Ok(())
    }

    #[doc(hidden)]
    pub async fn read_test_area_row(
        &self,
        player: PlayerId,
        area_id: u32,
    ) -> Result<Option<(i32, u32)>, StoreError> {
        sqlx::query_as("SELECT state, level FROM player_areas WHERE player_id = ? AND area_id = ?")
            .bind(player.0)
            .bind(area_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(backend)
    }

    #[doc(hidden)]
    pub async fn count_test_import_receipts(
        &self,
        player: PlayerId,
        section: &str,
        mapping_version: i64,
    ) -> Result<i64, StoreError> {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM import_section_receipts
             WHERE player_id = ? AND section = ? AND mapping_version = ?",
        )
        .bind(player.0)
        .bind(section)
        .bind(mapping_version)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)
    }

    pub async fn read_fixture_garden(&self, id: PlayerId) -> Result<Vec<(i64, u32)>, StoreError> {
        sqlx::query_as(
            "SELECT furniture_instance_id, furniture_item_id FROM garden_placed_furniture
            WHERE player_id = ? ORDER BY furniture_instance_id",
        )
        .bind(id.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }
}

/// One transaction. The second field holds the vitality, energy and gold that it spent and that the
/// progress engine has not counted yet, by player and item.
pub struct SqliteRepository(Transaction<'static, Sqlite>, BTreeMap<(PlayerId, u32), i64>);

impl UnitOfWork for SqliteStore {
    type Transaction<'a> = SqliteRepository;

    async fn begin(&self) -> Result<SqliteRepository, StoreError> {
        self.pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map(|tx| SqliteRepository(tx, BTreeMap::new()))
            .map_err(backend)
    }
}

impl Repository for SqliteRepository {
    async fn occupied_labels(&mut self) -> Result<BTreeSet<PlayerLabel>, StoreError> {
        let ids = sqlx::query_scalar::<_, u32>("SELECT player_label FROM accounts")
            .fetch_all(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(ids.into_iter().map(PlayerLabel).collect())
    }

    async fn insert_profile(
        &mut self,
        profile: &Profile,
        account_type: u32,
        sdk_uid: &str,
        utc: &str,
    ) -> Result<bool, StoreError> {
        let id = profile.id().0;
        let label = profile.label().0;
        let tier = profile.tier() as u8;
        let owner = (profile.tier() == UidTier::Owner).then(|| profile.name());
        let inserted = sqlx::query("INSERT INTO accounts
            (account_id, account_type, sdk_uid, player_id, player_label, uid_tier, owner_name, created_utc)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (player_label) DO NOTHING")
            .bind(id).bind(account_type).bind(sdk_uid).bind(id).bind(label).bind(tier).bind(owner).bind(utc)
            .execute(&mut *self.0).await.map_err(backend)?;
        if inserted.rows_affected() == 0 {
            return Ok(false);
        }
        let channel = if profile.scene == lh_domain::GardenChannel::SCENE {
            label
        } else {
            0
        };
        sqlx::query("INSERT INTO players
            (player_id, player_label, uid_tier, player_name, world_level_wire, max_unlocked_world_level_wire,
             scene_id, channel_id, channel_label, last_login_utc)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(id).bind(label).bind(tier).bind(profile.name()).bind(profile.world_level.get())
            .bind(profile.world_level.get()).bind(profile.scene.0).bind(channel).bind(channel).bind(utc)
            .execute(&mut *self.0).await.map_err(backend)?;
        Ok(true)
    }

    async fn claim(
        &mut self,
        player: PlayerId,
        key: &str,
        command: &str,
        payload: &[u8],
    ) -> Result<MutationEffect, StoreError> {
        let inserted = sqlx::query(
            "INSERT INTO applied_commands (player_id, request_key, command, payload, recorded_at_utc)
            VALUES (?, ?, ?, ?, datetime('now')) ON CONFLICT (player_id, request_key) DO NOTHING",
        )
        .bind(player.0)
        .bind(key)
        .bind(command)
        .bind(payload)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if inserted.rows_affected() == 1 {
            return Ok(MutationEffect::Applied);
        }
        let (stored_command, stored_payload): (String, Vec<u8>) = sqlx::query_as(
            "SELECT command, payload FROM applied_commands WHERE player_id = ? AND request_key = ?",
        )
        .bind(player.0)
        .bind(key)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if stored_command == command && stored_payload == payload {
            Ok(MutationEffect::AlreadyApplied)
        } else {
            Err(StoreError::IdempotencyConflict)
        }
    }

    async fn update_sign(&mut self, player: PlayerId, sign: &Sign) -> Result<(), StoreError> {
        let result =
            sqlx::query("UPDATE players SET sign = ?, revision = revision + 1 WHERE player_id = ?")
                .bind(sign.as_str())
                .bind(player.0)
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
        if result.rows_affected() != 1 {
            return Err(StoreError::MissingPlayer);
        }
        Ok(())
    }

    async fn edit_layout(
        &mut self,
        player: PlayerId,
        key: &str,
        edit: lh_application::layout::LayoutEdit,
        rules: &dyn lh_application::layout::FurnitureRules,
    ) -> Result<lh_application::layout::LayoutChange, StoreError> {
        self.change_layout(player, key, edit, rules).await
    }

    async fn replay_hand_id(&mut self, player: PlayerId, key: &str) -> Result<i64, StoreError> {
        sqlx::query_scalar(
            "SELECT garden_hand_id FROM applied_commands WHERE player_id=? AND request_key=?",
        )
        .bind(player.0)
        .bind(key)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn commit(self) -> Result<(), StoreError> {
        // A handler that spends one of these has to call `progress_engine::consume` before it
        // commits, or the quests and achievements about spending miss it.
        debug_assert!(self.1.is_empty(), "spent but not counted: {:?}", self.1);
        self.0.commit().await.map_err(backend)
    }
    async fn rollback(self) -> Result<(), StoreError> {
        self.0.rollback().await.map_err(backend)
    }
}

fn backend(error: impl std::error::Error + Send + Sync + 'static) -> StoreError {
    StoreError::Backend(Box::new(error))
}

async fn validate_schema_compatibility(
    pool: &SqlitePool,
    require_existing_v3: bool,
) -> Result<(), StoreError> {
    let known_versions: BTreeSet<i64> = MIGRATIONS.iter().map(|m| m.version).collect();
    let max_supported = known_versions.iter().copied().max().unwrap_or(0);
    let table_exists = |name: &'static str| async move {
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?)",
        )
        .bind(name)
        .fetch_one(pool)
        .await
        .map_err(backend)
    };
    let has_metadata = table_exists("save_metadata").await?;
    let has_migrations = table_exists("schema_migrations").await?;

    let mut applied_versions = Vec::new();
    if has_migrations {
        let min_readers: BTreeMap<i64, i64> = if table_exists("schema_compatibility").await? {
            sqlx::query_as("SELECT version, min_reader_version FROM schema_compatibility")
                .fetch_all(pool)
                .await
                .map_err(backend)?
                .into_iter()
                .collect()
        } else {
            BTreeMap::new()
        };
        let rows: Vec<(i64, bool)> =
            sqlx::query_as("SELECT version, success FROM schema_migrations ORDER BY version")
                .fetch_all(pool)
                .await
                .map_err(backend)?;
        for (version, success) in rows {
            if !success {
                return Err(backend(io::Error::other(format!(
                    "incompatible save database: incomplete or failed schema migration version {version}"
                ))));
            }
            if !known_versions.contains(&version) {
                if version > max_supported
                    && min_readers
                        .get(&version)
                        .is_some_and(|min_reader| *min_reader <= max_supported)
                {
                    applied_versions.push(version);
                    continue;
                }
                let msg = if version > max_supported {
                    format!(
                        "unsupported newer schema migration version {version} (binary supports up to {max_supported})"
                    )
                } else {
                    format!("incompatible unknown schema migration version {version}")
                };
                return Err(backend(io::Error::other(msg)));
            }
            applied_versions.push(version);
        }
    } else if require_existing_v3 {
        return Err(backend(io::Error::other(
            "incompatible save database: missing schema_migrations table",
        )));
    }

    if require_existing_v3 && !applied_versions.contains(&3) {
        return Err(backend(io::Error::other(
            "incompatible save database: missing v3 baseline migration",
        )));
    }

    if has_metadata {
        let schema_version: Option<i64> =
            sqlx::query_scalar("SELECT schema_version FROM save_metadata WHERE singleton = 1")
                .fetch_optional(pool)
                .await
                .map_err(backend)?;
        match schema_version {
            Some(3) => {}
            Some(other) => {
                return Err(backend(io::Error::other(format!(
                    "incompatible save schema_version {other} (expected 3)"
                ))));
            }
            None if require_existing_v3 => {
                return Err(backend(io::Error::other(
                    "incompatible save database: missing save_metadata row",
                )));
            }
            None => {}
        }
    } else if require_existing_v3 {
        return Err(backend(io::Error::other(
            "incompatible save database: missing save_metadata table",
        )));
    }

    Ok(())
}

fn sidecar_path(base: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(base.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

async fn vacuum_into(pool: &SqlitePool, snapshot: &Path) -> Result<(), StoreError> {
    let target = snapshot
        .to_str()
        .ok_or_else(|| backend(io::Error::other("non-UTF-8 disposable snapshot path")))?;
    sqlx::query("VACUUM INTO ?")
        .bind(target)
        .execute(pool)
        .await
        .map_err(backend)?;
    Ok(())
}

async fn snapshot_source_to_disposable(source: &Path, dir: &Path) -> Result<PathBuf, StoreError> {
    let meta = fs::metadata(source).map_err(backend)?;
    if !meta.is_file() {
        return Err(backend(io::Error::other(
            "source database path is not a regular file",
        )));
    }
    let wal = sidecar_path(source, "-wal");
    let shm = sidecar_path(source, "-shm");
    let journal = sidecar_path(source, "-journal");
    let has_wal = wal.exists();
    let has_shm = shm.exists();
    let has_journal = journal.exists();
    let snapshot = dir.join("preflight.sqlite3");

    if !has_wal && !has_journal {
        let options = SqliteConnectOptions::new()
            .filename(source)
            .read_only(true)
            .immutable(true)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(backend)?;
        let res = vacuum_into(&pool, &snapshot).await;
        pool.close().await;
        res?;
    } else if has_wal && has_shm && !has_journal {
        let options = SqliteConnectOptions::new()
            .filename(source)
            .read_only(true)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(backend)?;
        let res = vacuum_into(&pool, &snapshot).await;
        pool.close().await;
        res?;
    } else {
        let staged = dir.join("staged.sqlite3");
        fs::copy(source, &staged).map_err(backend)?;
        if has_wal {
            fs::copy(&wal, sidecar_path(&staged, "-wal")).map_err(backend)?;
        }
        if has_journal {
            fs::copy(&journal, sidecar_path(&staged, "-journal")).map_err(backend)?;
        }
        let options = SqliteConnectOptions::new()
            .filename(&staged)
            .create_if_missing(false)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(backend)?;
        let res = vacuum_into(&pool, &snapshot).await;
        pool.close().await;
        for file in [
            staged.clone(),
            sidecar_path(&staged, "-wal"),
            sidecar_path(&staged, "-shm"),
            sidecar_path(&staged, "-journal"),
        ] {
            let _ = fs::remove_file(file);
        }
        res?;
    }

    Ok(snapshot)
}

async fn open_disposable_preflight_in(
    path: &Path,
    scratch_parent: &Path,
) -> Result<DisposablePreflightStore, StoreError> {
    let dir = tempfile::Builder::new()
        .prefix("lh-preflight-")
        .tempdir_in(scratch_parent)
        .map_err(backend)?;
    let snapshot = match snapshot_source_to_disposable(path, dir.path()).await {
        Ok(snapshot) => snapshot,
        Err(err) => {
            let _ = dir.close();
            return Err(err);
        }
    };
    let options = SqliteConnectOptions::new()
        .filename(&snapshot)
        .create_if_missing(false)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Delete)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(10));
    let pool = match SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
    {
        Ok(pool) => pool,
        Err(err) => {
            let _ = dir.close();
            return Err(backend(err));
        }
    };
    let init = async {
        validate_schema_compatibility(&pool, true).await?;
        MIGRATIONS.run(&pool).await.map_err(backend)?;
        let mut conn = pool.acquire().await.map_err(backend)?;
        check_integrity(&mut conn).await
    }
    .await;
    if let Err(err) = init {
        pool.close().await;
        let _ = dir.close();
        return Err(err);
    }
    Ok(DisposablePreflightStore {
        store: SqliteStore { pool },
        dir,
    })
}

async fn check_integrity(conn: &mut sqlx::SqliteConnection) -> Result<(), StoreError> {
    let integrity = sqlx::query_scalar::<_, String>("PRAGMA integrity_check")
        .fetch_all(&mut *conn)
        .await
        .map_err(backend)?;
    let violation = sqlx::query("PRAGMA foreign_key_check")
        .fetch_optional(conn)
        .await
        .map_err(backend)?;
    if integrity != ["ok"] || violation.is_some() {
        return Err(backend(std::io::Error::other(
            "SQLite integrity or foreign key check failed",
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
