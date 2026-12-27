use crate::{SqliteRepository, SqliteStore, backend};
use lh_application::ports::StoreError;
use lh_types::PlayerId;

const LAST_SEEN_KEY: &str = "lh:last_seen_ms";

impl SqliteStore {
    /// When the player was last online, if this server has seen them before. The timeline is only
    /// written while the player acts, so the end of the session is kept on its own.
    pub async fn last_seen_ms(&self, player: PlayerId) -> Result<Option<i64>, StoreError> {
        sqlx::query_scalar(
            "SELECT MAX(ms) FROM (
                SELECT observed_ms AS ms FROM player_timeline WHERE player_id = ?1
                UNION ALL
                SELECT CAST(value AS INTEGER) FROM player_archive_kv
                WHERE player_id = ?1 AND key = ?2)",
        )
        .bind(player.0)
        .bind(LAST_SEEN_KEY)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)
    }

    pub async fn mark_seen(&self, player: PlayerId, now_ms: i64) -> Result<(), StoreError> {
        use lh_application::handlers::world_and_scene::SceneRepository;
        use lh_application::ports::{Repository, UnitOfWork};
        let mut tx = self.begin().await?;
        tx.set_archive(player, LAST_SEEN_KEY, &now_ms.to_string(), now_ms)
            .await?;
        tx.commit().await
    }
}

impl SqliteRepository {
    pub async fn timeline_checkpoint(
        &mut self,
        player: PlayerId,
        host_ms: i64,
        inherit_saved_login: bool,
    ) -> Result<(i64, i64), StoreError> {
        let previous: Option<i64> =
            sqlx::query_scalar("SELECT observed_ms FROM player_timeline WHERE player_id = ?")
                .bind(player.0)
                .fetch_optional(&mut *self.0)
                .await
                .map_err(backend)?;
        let mut baseline = previous.unwrap_or(host_ms);
        if previous.is_none() && inherit_saved_login {
            let login: Option<i64> = sqlx::query_scalar(
                "SELECT unixepoch(last_login_utc) * 1000 FROM players WHERE player_id = ?",
            )
            .bind(player.0)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
            baseline = login.filter(|v| *v > 0).unwrap_or(host_ms);
        }
        let now = host_ms.max(baseline);
        if now > 0 && previous.is_none_or(|ms| lh_domain::economy::timeline_due(ms, now, true)) {
            sqlx::query(
                "INSERT INTO player_timeline (player_id, observed_ms) VALUES (?, ?)
                 ON CONFLICT (player_id) DO UPDATE SET observed_ms = excluded.observed_ms",
            )
            .bind(player.0)
            .bind(now)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok((baseline, now))
    }

    pub async fn reset_daily_quests(
        &mut self,
        player: PlayerId,
        is_daily: impl Fn(u32) -> bool,
    ) -> Result<Vec<u32>, StoreError> {
        let ids: Vec<u32> = sqlx::query_scalar(
            "SELECT quest_id FROM player_quests WHERE player_id = ? AND status != 0 ORDER BY quest_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        let daily: Vec<_> = ids.into_iter().filter(|&id| is_daily(id)).collect();
        for id in &daily {
            sqlx::query(
                "UPDATE player_quests SET status = 0, complete_count = 0, bonus_times = 0,
                    conditions_json = '[]' WHERE player_id = ? AND quest_id = ?",
            )
            .bind(player.0)
            .bind(id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(daily)
    }

    pub async fn battle_pass_ids(&mut self, player: PlayerId) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar("SELECT bp_id FROM player_battle_pass WHERE player_id = ?")
            .bind(player.0)
            .fetch_all(&mut *self.0)
            .await
            .map_err(backend)
    }
}

impl SqliteStore {
    pub async fn next_study_finish(&self, player: PlayerId) -> Result<Option<i64>, StoreError> {
        sqlx::query_scalar(
            "SELECT min(study_finish_time) FROM player_life_skills
             WHERE player_id = ? AND studying_level > 0 AND study_finish_time > 0",
        )
        .bind(player.0)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)
    }

    pub async fn record_login_day(&self, player: PlayerId, day: i64) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_login_days VALUES(?,?) ON CONFLICT DO NOTHING")
            .bind(player.0)
            .bind(day)
            .execute(&self.pool)
            .await
            .map_err(backend)?;
        Ok(())
    }
}
