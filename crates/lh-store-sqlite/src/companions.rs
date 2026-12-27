use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    handlers::companions_and_dispatch::{
        CompanionsReader, CompanionsRepository, ExploreDispatchRow, IntervalStateRow, PetRow,
    },
    ports::StoreError,
};
use lh_types::PlayerId;
use sqlx::{Row, SqliteConnection};

impl SqliteStore {
    pub async fn active_pet(&self, player: PlayerId) -> Result<Option<(u32, String)>, StoreError> {
        let (_, active) = load_active_pet_conn(&self.pool, player).await?;
        Ok(active)
    }
}

impl CompanionsReader for SqliteStore {
    async fn list_explore_dispatches(
        &self,
        player: PlayerId,
    ) -> Result<Vec<ExploreDispatchRow>, StoreError> {
        list_dispatches_conn(&self.pool, player).await
    }

    async fn load_interval_state(&self, player: PlayerId) -> Result<IntervalStateRow, StoreError> {
        load_interval_conn(&self.pool, player).await
    }

    async fn list_pets_range(
        &self,
        player: PlayerId,
        start_index: u32,
        end_index: u32,
    ) -> Result<(u32, Vec<PetRow>), StoreError> {
        let total: u32 = sqlx::query_scalar("SELECT COUNT(*) FROM player_pets WHERE player_id = ?")
            .bind(player.0)
            .fetch_one(&self.pool)
            .await
            .map_err(backend)?;
        let limit = if end_index > start_index {
            end_index.saturating_sub(start_index).min(200)
        } else {
            100
        };
        let rows = sqlx::query(
            "SELECT pet_instance_id, item_id, name, level, nature_id, special_color,
                    integrity_id, integrity_json, star, catch_scene_id, catch_area_id, catch_time,
                    size, weight, badge_id, badge_ids_json, is_active
             FROM player_pets WHERE player_id = ?
             ORDER BY pet_instance_id LIMIT ? OFFSET ?",
        )
        .bind(player.0)
        .bind(limit)
        .bind(start_index)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let pets = rows
            .into_iter()
            .map(row_to_pet)
            .collect::<Result<Vec<_>, _>>()?;
        Ok((total, pets))
    }
}

impl CompanionsRepository for SqliteRepository {
    async fn load_explore_dispatch_tx(
        &mut self,
        player: PlayerId,
        is_activity: bool,
        explore_id: u32,
    ) -> Result<Option<ExploreDispatchRow>, StoreError> {
        let row = sqlx::query(
            "SELECT is_activity, explore_id, times, start_time, is_quick_finish,
                    collect_items_json, collect_reward
             FROM player_explore_dispatches
             WHERE player_id = ? AND is_activity = ? AND explore_id = ?",
        )
        .bind(player.0)
        .bind(is_activity)
        .bind(explore_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(row_to_dispatch).transpose()
    }

    async fn save_explore_dispatch_tx(
        &mut self,
        player: PlayerId,
        row: &ExploreDispatchRow,
    ) -> Result<(), StoreError> {
        let items_j = serde_json::to_string(&row.collect_items).map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_explore_dispatches (
                 player_id, is_activity, explore_id, times, start_time,
                 is_quick_finish, collect_items_json, collect_reward
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, is_activity, explore_id) DO UPDATE SET
                 times = excluded.times,
                 start_time = excluded.start_time,
                 is_quick_finish = excluded.is_quick_finish,
                 collect_items_json = excluded.collect_items_json,
                 collect_reward = excluded.collect_reward",
        )
        .bind(player.0)
        .bind(row.is_activity)
        .bind(row.explore_id)
        .bind(row.times)
        .bind(row.start_time)
        .bind(row.is_quick_finish)
        .bind(items_j)
        .bind(row.collect_reward)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_explore_dispatches_tx(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<ExploreDispatchRow>, StoreError> {
        list_dispatches_conn(&mut *self.0, player).await
    }

    async fn load_interval_tx(&mut self, player: PlayerId) -> Result<IntervalStateRow, StoreError> {
        load_interval_conn(&mut *self.0, player).await
    }

    async fn save_interval_tx(
        &mut self,
        player: PlayerId,
        row: &IntervalStateRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_intervals (
                 player_id, interval_id, explore_id, start_time, end_time, is_start
             ) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                 interval_id = excluded.interval_id,
                 explore_id = excluded.explore_id,
                 start_time = excluded.start_time,
                 end_time = excluded.end_time,
                 is_start = excluded.is_start",
        )
        .bind(player.0)
        .bind(row.interval_id)
        .bind(row.explore_id)
        .bind(row.start_time)
        .bind(row.end_time)
        .bind(row.is_start)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn pet_count_tx(&mut self, player: PlayerId) -> Result<u32, StoreError> {
        sqlx::query_scalar("SELECT COUNT(*) FROM player_pets WHERE player_id = ?")
            .bind(player.0)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)
    }

    async fn insert_pet_tx(&mut self, player: PlayerId, row: &PetRow) -> Result<u32, StoreError> {
        let next_id: u32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(pet_instance_id), 0) + 1 FROM player_pets WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        let integrity_j = serde_json::to_string(&row.integrity).map_err(backend)?;
        let badge_ids_j = serde_json::to_string(&row.badge_ids).map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_pets (
                 player_id, pet_instance_id, item_id, name, level, nature_id,
                 special_color, integrity_id, integrity_json, star, catch_scene_id, catch_area_id,
                 catch_time, size, weight, badge_id, badge_ids_json, is_active
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(player.0)
        .bind(next_id)
        .bind(row.item_id)
        .bind(&row.name)
        .bind(row.level)
        .bind(row.nature_id)
        .bind(row.special_color)
        .bind(row.integrity_id)
        .bind(integrity_j)
        .bind(row.star)
        .bind(row.catch_scene_id)
        .bind(row.catch_area_id)
        .bind(row.catch_time)
        .bind(row.size)
        .bind(row.weight)
        .bind(row.badge_id)
        .bind(badge_ids_j)
        .bind(row.is_active)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(next_id)
    }

    async fn rename_pet_tx(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        name: &str,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "UPDATE player_pets SET name = ? WHERE player_id = ? AND pet_instance_id = ?",
        )
        .bind(name)
        .bind(player.0)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn delete_pets_tx(
        &mut self,
        player: PlayerId,
        instance_ids: &[u32],
    ) -> Result<Vec<(u32, u32)>, StoreError> {
        let mut removed = Vec::with_capacity(instance_ids.len());
        for &id in instance_ids {
            let row: Option<(u32, u32)> = sqlx::query_as(
                "SELECT item_id, star FROM player_pets WHERE player_id = ? AND pet_instance_id = ?",
            )
            .bind(player.0)
            .bind(id)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?;
            if let Some((iid, star)) = row {
                sqlx::query("DELETE FROM player_pets WHERE player_id = ? AND pet_instance_id = ?")
                    .bind(player.0)
                    .bind(id)
                    .execute(&mut *self.0)
                    .await
                    .map_err(backend)?;
                removed.push((iid, star));
            }
        }
        Ok(removed)
    }

    async fn clear_active_pet_tx(&mut self, player: PlayerId) -> Result<(), StoreError> {
        sqlx::query("UPDATE player_pets SET is_active = FALSE WHERE player_id = ?")
            .bind(player.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn set_active_pet_tx(
        &mut self,
        player: PlayerId,
        instance_id: u32,
    ) -> Result<bool, StoreError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM player_pets WHERE player_id = ? AND pet_instance_id = ?)",
        )
        .bind(player.0)
        .bind(instance_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if !exists {
            return Ok(false);
        }
        sqlx::query("UPDATE player_pets SET is_active = FALSE WHERE player_id = ?")
            .bind(player.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query(
            "UPDATE player_pets SET is_active = TRUE WHERE player_id = ? AND pet_instance_id = ?",
        )
        .bind(player.0)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(true)
    }
}

pub(crate) async fn list_dispatches_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
) -> Result<Vec<ExploreDispatchRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT is_activity, explore_id, times, start_time, is_quick_finish,
                collect_items_json, collect_reward
         FROM player_explore_dispatches WHERE player_id = ? ORDER BY is_activity, explore_id",
    )
    .bind(player.0)
    .fetch_all(exec)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_dispatch).collect()
}

pub(crate) async fn load_interval_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
) -> Result<IntervalStateRow, StoreError> {
    let row = sqlx::query(
        "SELECT interval_id, explore_id, start_time, end_time, is_start
         FROM player_intervals WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_optional(exec)
    .await
    .map_err(backend)?;
    Ok(match row {
        Some(r) => IntervalStateRow {
            interval_id: col(&r, "interval_id")?,
            explore_id: col(&r, "explore_id")?,
            start_time: col(&r, "start_time")?,
            end_time: col(&r, "end_time")?,
            is_start: r.try_get("is_start").map_err(backend)?,
        },
        None => IntervalStateRow::default(),
    })
}

fn row_to_dispatch(r: sqlx::sqlite::SqliteRow) -> Result<ExploreDispatchRow, StoreError> {
    Ok(ExploreDispatchRow {
        is_activity: r.try_get("is_activity").map_err(backend)?,
        explore_id: col(&r, "explore_id")?,
        times: col(&r, "times")?,
        start_time: col(&r, "start_time")?,
        is_quick_finish: r.try_get("is_quick_finish").map_err(backend)?,
        collect_items: json(&r, "collect_items_json")?,
        collect_reward: r.try_get("collect_reward").map_err(backend)?,
    })
}

pub(crate) async fn list_all_pets_conn(
    conn: &mut SqliteConnection,
    player: PlayerId,
) -> Result<Vec<PetRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT pet_instance_id, item_id, name, level, nature_id, special_color,
                integrity_id, integrity_json, star, catch_scene_id, catch_area_id, catch_time,
                size, weight, badge_id, badge_ids_json, is_active
         FROM player_pets WHERE player_id = ?
         ORDER BY pet_instance_id",
    )
    .bind(player.0)
    .fetch_all(conn)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_pet).collect()
}

pub(crate) async fn load_active_pet_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
) -> Result<(u32, Option<(u32, String)>), StoreError> {
    let row: Option<(u32, u32, String)> = sqlx::query_as(
        "SELECT pet_instance_id, item_id, name
         FROM player_pets
         WHERE player_id = ? AND is_active = TRUE
         ORDER BY pet_instance_id
         LIMIT 1",
    )
    .bind(player.0)
    .fetch_optional(exec)
    .await
    .map_err(backend)?;
    Ok(match row {
        Some((instance_id, item_id, name)) => (instance_id, Some((item_id, name))),
        None => (0, None),
    })
}

fn row_to_pet(r: sqlx::sqlite::SqliteRow) -> Result<PetRow, StoreError> {
    let bool_col = |name: &str| r.try_get::<bool, _>(name).map_err(backend);
    let str_col = |name: &str| r.try_get::<String, _>(name).map_err(backend);
    Ok(PetRow {
        instance_id: col(&r, "pet_instance_id")?,
        item_id: col(&r, "item_id")?,
        name: str_col("name")?,
        level: col(&r, "level")?,
        nature_id: col(&r, "nature_id")?,
        special_color: bool_col("special_color")?,
        integrity_id: col(&r, "integrity_id")?,
        integrity: json(&r, "integrity_json")?,
        star: col(&r, "star")?,
        catch_scene_id: col(&r, "catch_scene_id")?,
        catch_area_id: col(&r, "catch_area_id")?,
        catch_time: col(&r, "catch_time")?,
        size: col(&r, "size")?,
        weight: col(&r, "weight")?,
        badge_id: col(&r, "badge_id")?,
        badge_ids: json(&r, "badge_ids_json")?,
        is_active: bool_col("is_active")?,
    })
}
