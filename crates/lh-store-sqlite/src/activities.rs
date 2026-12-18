use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    handlers::events_and_activities::{
        ActivitiesReader, ActivitiesRepository, ActivityRecordRow, ActivityStateRow, BattlePassRow,
        BattlePassSelectorRow,
    },
    ports::StoreError,
};
use lh_types::PlayerId;
use sqlx::Row;

impl ActivitiesReader for SqliteStore {
    async fn list_turntable_records_page(
        &self,
        player: PlayerId,
        activity_id: u32,
        offset: u32,
        limit: u32,
    ) -> Result<(u32, Vec<ActivityRecordRow>), StoreError> {
        let total: u32 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_activity_records WHERE player_id = ? AND activity_id = ?",
        )
        .bind(player.0)
        .bind(activity_id)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)?;
        let rows = sqlx::query(
            "SELECT record_index, item_id, item_num, draw_time
             FROM player_activity_records
             WHERE player_id = ? AND activity_id = ?
             ORDER BY record_id DESC LIMIT ? OFFSET ?",
        )
        .bind(player.0)
        .bind(activity_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let items = rows
            .into_iter()
            .map(|r| {
                Ok(ActivityRecordRow {
                    index: col(&r, "record_index")?,
                    item_id: col(&r, "item_id")?,
                    item_num: col(&r, "item_num")?,
                    draw_time: col(&r, "draw_time")?,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        Ok((total, items))
    }

    async fn load_activity_state(
        &self,
        player: PlayerId,
        activity_id: u32,
        sub_key: &str,
    ) -> Result<Option<ActivityStateRow>, StoreError> {
        load_activity_conn(&self.pool, player, activity_id, sub_key).await
    }

    async fn list_activity_states(
        &self,
        player: PlayerId,
        activity_id: u32,
    ) -> Result<Vec<ActivityStateRow>, StoreError> {
        list_activities_conn(&self.pool, player, activity_id).await
    }

    async fn list_battle_pass_rows(
        &self,
        player: PlayerId,
    ) -> Result<Vec<BattlePassRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT bp_id, level, current_exp, total_exp, week_exp, is_paid,
                    claimed_free_json, claimed_paid_json, claimed_quests_json
             FROM player_battle_pass WHERE player_id = ? ORDER BY bp_id",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter().map(row_to_battle_pass).collect()
    }

    async fn list_bp_progress(
        &self,
        player: PlayerId,
        pass_id: u32,
        activity_id: u32,
        day_key: i64,
        week_key: i64,
    ) -> Result<(Vec<(u32, i64, u64)>, u64), StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        list_bp_progress_conn(&mut conn, player, pass_id, activity_id, day_key, week_key).await
    }

    async fn load_bp_selector(
        &self,
        player: PlayerId,
    ) -> Result<BattlePassSelectorRow, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        load_bp_selector_conn(&mut conn, player).await
    }
}

impl ActivitiesRepository for SqliteRepository {
    async fn latest_sign_in(
        &mut self,
        player: PlayerId,
        activity_id: u32,
    ) -> Result<Option<i64>, StoreError> {
        sqlx::query_scalar(
            "SELECT MAX(updated_at) FROM player_activities
             WHERE player_id = ? AND activity_id = ? AND sub_key GLOB 'sign:[0-9]*' AND claimed",
        )
        .bind(player.0)
        .bind(activity_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn load_activity_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        sub_key: &str,
    ) -> Result<Option<ActivityStateRow>, StoreError> {
        load_activity_conn(&mut *self.0, player, activity_id, sub_key).await
    }

    async fn list_activity_states_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
    ) -> Result<Vec<ActivityStateRow>, StoreError> {
        list_activities_conn(&mut *self.0, player, activity_id).await
    }

    async fn save_activity_tx(
        &mut self,
        player: PlayerId,
        row: &ActivityStateRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_activities (
                 player_id, activity_id, sub_key, progress, claimed, data_json, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, activity_id, sub_key) DO UPDATE SET
                 progress = excluded.progress,
                 claimed = excluded.claimed,
                 data_json = excluded.data_json,
                 updated_at = excluded.updated_at",
        )
        .bind(player.0)
        .bind(row.activity_id)
        .bind(&row.sub_key)
        .bind(row.progress)
        .bind(row.claimed)
        .bind(&row.data_json)
        .bind(row.updated_at)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_battle_pass_tx(
        &mut self,
        player: PlayerId,
        bp_id: u32,
    ) -> Result<BattlePassRow, StoreError> {
        let row = sqlx::query(
            "SELECT bp_id, level, current_exp, total_exp, week_exp, is_paid,
                    claimed_free_json, claimed_paid_json, claimed_quests_json
             FROM player_battle_pass WHERE player_id = ? AND bp_id = ?",
        )
        .bind(player.0)
        .bind(bp_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(match row {
            Some(r) => row_to_battle_pass(r)?,
            None => BattlePassRow {
                bp_id,
                level: 1,
                current_exp: 0,
                total_exp: 0,
                week_exp: 0,
                is_paid: false,
                claimed_free: Vec::new(),
                claimed_paid: Vec::new(),
                claimed_quests: Vec::new(),
            },
        })
    }

    async fn list_bp_progress_tx(
        &mut self,
        player: PlayerId,
        pass_id: u32,
        activity_id: u32,
        day_key: i64,
        week_key: i64,
    ) -> Result<(Vec<(u32, i64, u64)>, u64), StoreError> {
        list_bp_progress_conn(&mut self.0, player, pass_id, activity_id, day_key, week_key).await
    }

    async fn save_bp_selector_tx(
        &mut self,
        player: PlayerId,
        row: &BattlePassSelectorRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_battle_pass_selector (
                 player_id, selected_bp_id, rotation_mode, anchor_ym, revision, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                 selected_bp_id = excluded.selected_bp_id,
                 rotation_mode = excluded.rotation_mode,
                 anchor_ym = excluded.anchor_ym,
                 revision = excluded.revision,
                 updated_at = excluded.updated_at",
        )
        .bind(player.0)
        .bind(row.selected_bp_id)
        .bind(&row.rotation_mode)
        .bind(row.anchor_ym)
        .bind(row.revision)
        .bind(row.updated_at)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn save_battle_pass_tx(
        &mut self,
        player: PlayerId,
        row: &BattlePassRow,
    ) -> Result<(), StoreError> {
        let free_j = serde_json::to_string(&row.claimed_free).map_err(backend)?;
        let paid_j = serde_json::to_string(&row.claimed_paid).map_err(backend)?;
        let quests_j = serde_json::to_string(&row.claimed_quests).map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_battle_pass (
                 player_id, bp_id, level, current_exp, total_exp, week_exp, is_paid,
                 claimed_free_json, claimed_paid_json, claimed_quests_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, bp_id) DO UPDATE SET
                 level = excluded.level,
                 current_exp = excluded.current_exp,
                 total_exp = excluded.total_exp,
                 week_exp = excluded.week_exp,
                 is_paid = excluded.is_paid,
                 claimed_free_json = excluded.claimed_free_json,
                 claimed_paid_json = excluded.claimed_paid_json,
                 claimed_quests_json = excluded.claimed_quests_json",
        )
        .bind(player.0)
        .bind(row.bp_id)
        .bind(row.level)
        .bind(row.current_exp)
        .bind(row.total_exp)
        .bind(row.week_exp)
        .bind(row.is_paid)
        .bind(free_j)
        .bind(paid_j)
        .bind(quests_j)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn activity_record_counts_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
    ) -> Result<std::collections::BTreeMap<u32, u32>, StoreError> {
        let counts: Vec<(u32, u32)> = sqlx::query_as(
            "SELECT record_index, COUNT(*) FROM player_activity_records
             WHERE player_id=? AND activity_id=? GROUP BY record_index",
        )
        .bind(player.0)
        .bind(activity_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(counts.into_iter().collect())
    }

    async fn insert_activity_record_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        row: &ActivityRecordRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_activity_records (
                 player_id, activity_id, record_index, item_id, item_num, draw_time
             ) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(player.0)
        .bind(activity_id)
        .bind(row.index)
        .bind(row.item_id)
        .bind(row.item_num)
        .bind(row.draw_time)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }
}

fn row_to_activity(r: sqlx::sqlite::SqliteRow) -> Result<ActivityStateRow, StoreError> {
    Ok(ActivityStateRow {
        activity_id: col(&r, "activity_id")?,
        sub_key: r.try_get("sub_key").map_err(backend)?,
        progress: col(&r, "progress")?,
        claimed: r.try_get("claimed").map_err(backend)?,
        data_json: r.try_get("data_json").map_err(backend)?,
        updated_at: col(&r, "updated_at")?,
    })
}

fn row_to_battle_pass(r: sqlx::sqlite::SqliteRow) -> Result<BattlePassRow, StoreError> {
    Ok(BattlePassRow {
        bp_id: col(&r, "bp_id")?,
        level: col(&r, "level")?,
        current_exp: col(&r, "current_exp")?,
        total_exp: col(&r, "total_exp")?,
        week_exp: col(&r, "week_exp")?,
        is_paid: r.try_get("is_paid").map_err(backend)?,
        claimed_free: json(&r, "claimed_free_json")?,
        claimed_paid: json(&r, "claimed_paid_json")?,
        claimed_quests: json(&r, "claimed_quests_json")?,
    })
}

async fn load_activity_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
    activity_id: u32,
    sub_key: &str,
) -> Result<Option<ActivityStateRow>, StoreError> {
    let row = sqlx::query(
        "SELECT activity_id, sub_key, progress, claimed, data_json, updated_at
         FROM player_activities WHERE player_id = ? AND activity_id = ? AND sub_key = ?",
    )
    .bind(player.0)
    .bind(activity_id)
    .bind(sub_key)
    .fetch_optional(exec)
    .await
    .map_err(backend)?;
    row.map(row_to_activity).transpose()
}

async fn list_activities_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
    activity_id: u32,
) -> Result<Vec<ActivityStateRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT activity_id, sub_key, progress, claimed, data_json, updated_at
         FROM player_activities WHERE player_id = ? AND activity_id = ? ORDER BY sub_key",
    )
    .bind(player.0)
    .bind(activity_id)
    .fetch_all(exec)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_activity).collect()
}

async fn list_bp_progress_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
    pass_id: u32,
    activity_id: u32,
    day_key: i64,
    week_key: i64,
) -> Result<(Vec<(u32, i64, u64)>, u64), StoreError> {
    let rows: Vec<(u32, i64, i64)> = sqlx::query_as(
        "SELECT achieve_id, period_key, count FROM player_bp_progress
         WHERE player_id = ? AND pass_id = ? AND activity_id = ? AND period_key IN (0, ?, ?)",
    )
    .bind(player.0)
    .bind(pass_id)
    .bind(activity_id)
    .bind(day_key)
    .bind(week_key)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let login_today: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM player_login_days WHERE player_id = ? AND day = ?",
    )
    .bind(player.0)
    .bind(day_key)
    .fetch_one(&mut *conn)
    .await
    .map_err(backend)?;
    Ok((
        rows.into_iter()
            .map(|(id, pk, c)| (id, pk, c.max(0) as u64))
            .collect(),
        login_today.max(0) as u64,
    ))
}

pub(crate) async fn load_bp_selector_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<BattlePassSelectorRow, StoreError> {
    let row = sqlx::query(
        "SELECT selected_bp_id, rotation_mode, anchor_ym, revision, updated_at
         FROM player_battle_pass_selector WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_optional(&mut *conn)
    .await
    .map_err(backend)?;
    let Some(r) = row else {
        return Ok(BattlePassSelectorRow::default());
    };
    let selected_bp_id: Option<i64> = r.try_get("selected_bp_id").map_err(backend)?;
    let rotation_mode: String = r.try_get("rotation_mode").map_err(backend)?;
    let anchor_ym: i32 = col(&r, "anchor_ym")?;
    let revision: u32 = col(&r, "revision")?;
    let updated_at: i64 = col(&r, "updated_at")?;
    Ok(BattlePassSelectorRow {
        selected_bp_id: selected_bp_id.and_then(|v| u32::try_from(v).ok()),
        rotation_mode,
        anchor_ym,
        revision: revision.max(1),
        updated_at,
    })
}
