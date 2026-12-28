use crate::{SqliteRepository, SqliteStore, backend, state::col};
use lh_application::{
    handlers::life_and_crafting::{
        LifeAchieveRow, LifeProfessionRow, LifeReader, LifeRepository, LifeSkillRow,
    },
    ports::StoreError,
};
use lh_domain::food::FoodEffect;
use lh_types::PlayerId;
use sqlx::Row;

/// Running food effects live next to the other values the server keeps for a player.
const FOOD_EFFECTS: &str = "food_effects";
const POTION_EFFECTS: &str = "potion_effects";

async fn load_effects_conn(
    source: impl sqlx::SqliteExecutor<'_>,
    player: PlayerId,
    key: &str,
) -> Result<Vec<FoodEffect>, StoreError> {
    let saved = crate::scene::load_archive(source, player, key).await?;
    // Unreadable means none: a passing effect must never stop a login.
    let rows: Vec<(u32, u32, i64)> = saved
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    Ok(rows
        .into_iter()
        .map(|(buff_id, group, ends_at)| FoodEffect {
            buff_id,
            group,
            ends_at,
        })
        .collect())
}

impl SqliteStore {
    /// Effects of eaten food that still run at `now`.
    pub async fn food_effects(
        &self,
        player: PlayerId,
        now: i64,
    ) -> Result<Vec<FoodEffect>, StoreError> {
        let mut effects = load_effects_conn(&self.pool, player, FOOD_EFFECTS).await?;
        effects.retain(|effect| effect.ends_at > now);
        Ok(effects)
    }

    /// Effects of potions that still run at `now`.
    pub async fn potion_effects(
        &self,
        player: PlayerId,
        now: i64,
    ) -> Result<Vec<FoodEffect>, StoreError> {
        let mut effects = load_effects_conn(&self.pool, player, POTION_EFFECTS).await?;
        effects.retain(|effect| effect.ends_at > now);
        Ok(effects)
    }
}

async fn save_effects(
    tx: &mut SqliteRepository,
    player: PlayerId,
    key: &str,
    effects: &[FoodEffect],
    now: i64,
) -> Result<(), StoreError> {
    use lh_application::handlers::world_and_scene::SceneRepository;
    let rows: Vec<_> = effects
        .iter()
        .map(|effect| (effect.buff_id, effect.group, effect.ends_at))
        .collect();
    let json = serde_json::to_string(&rows).map_err(backend)?;
    tx.set_archive(player, key, &json, now.saturating_mul(1_000))
        .await
}

impl LifeReader for SqliteStore {
    async fn captured_life_book_counts(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<Vec<(u32, u64)>, StoreError> {
        sqlx::query_as(
            "SELECT json_extract(book.value, '$.recipe_id'), json_extract(book.value, '$.count')
             FROM canonical_retained_sections s, json_each(s.body_json, '$.professions') prof,
                  json_each(prof.value, '$.unlocked_recipes') book
             WHERE s.player_id = ? AND s.section = 'canonical_dmp_v3.manual_and_life_skills'
               AND json_extract(prof.value, '$.life_type') = ?",
        )
        .bind(player.0)
        .bind(life_type)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }

    async fn list_life_professions(
        &self,
        player: PlayerId,
    ) -> Result<Vec<LifeProfessionRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT life_type, level, proficiency
             FROM player_life_professions WHERE player_id = ? ORDER BY life_type",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(LifeProfessionRow {
                    life_type: col(&r, "life_type")?,
                    level: col(&r, "level")?,
                    proficiency: col(&r, "proficiency")?,
                })
            })
            .collect()
    }

    async fn list_life_skills(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<Vec<LifeSkillRow>, StoreError> {
        list_skills_conn(&self.pool, player, life_type).await
    }

    async fn list_life_achieves(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<Vec<LifeAchieveRow>, StoreError> {
        list_achieves_conn(&self.pool, player, life_type).await
    }
}

impl LifeRepository for SqliteRepository {
    async fn load_food_effects(&mut self, player: PlayerId) -> Result<Vec<FoodEffect>, StoreError> {
        load_effects_conn(&mut *self.0, player, FOOD_EFFECTS).await
    }

    async fn save_food_effects(
        &mut self,
        player: PlayerId,
        effects: &[FoodEffect],
        now: i64,
    ) -> Result<(), StoreError> {
        save_effects(self, player, FOOD_EFFECTS, effects, now).await
    }

    async fn load_potion_effects(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<FoodEffect>, StoreError> {
        load_effects_conn(&mut *self.0, player, POTION_EFFECTS).await
    }

    async fn save_potion_effects(
        &mut self,
        player: PlayerId,
        effects: &[FoodEffect],
        now: i64,
    ) -> Result<(), StoreError> {
        save_effects(self, player, POTION_EFFECTS, effects, now).await
    }

    async fn knows_life_recipe(
        &mut self,
        player: PlayerId,
        life_type: u32,
        recipe_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM canonical_retained_sections s, json_each(s.body_json, '$.professions') prof,
                    json_each(prof.value, '$.unlocked_recipes') recipe
                WHERE s.player_id=?1 AND s.section='canonical_dmp_v3.manual_and_life_skills'
                    AND json_extract(prof.value, '$.life_type')=?2
                    AND json_extract(recipe.value, '$.recipe_id')=?3
            )",
        ).bind(player.0).bind(life_type).bind(recipe_id)
          .fetch_one(&mut *self.0).await.map_err(backend)
    }

    async fn load_life_profession(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<LifeProfessionRow, StoreError> {
        let row = sqlx::query(
            "SELECT life_type, level, proficiency
             FROM player_life_professions WHERE player_id = ? AND life_type = ?",
        )
        .bind(player.0)
        .bind(life_type)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(match row {
            Some(r) => LifeProfessionRow {
                life_type: col(&r, "life_type")?,
                level: col(&r, "level")?,
                proficiency: col(&r, "proficiency")?,
            },
            None => LifeProfessionRow {
                life_type,
                level: 1,
                proficiency: 0,
            },
        })
    }

    async fn save_life_profession(
        &mut self,
        player: PlayerId,
        row: &LifeProfessionRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_life_professions (player_id, life_type, level, proficiency)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, life_type) DO UPDATE SET
                 level = excluded.level,
                 proficiency = excluded.proficiency",
        )
        .bind(player.0)
        .bind(row.life_type)
        .bind(row.level)
        .bind(row.proficiency)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_life_skills_tx(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<Vec<LifeSkillRow>, StoreError> {
        list_skills_conn(&mut *self.0, player, life_type).await
    }

    async fn upsert_life_skill(
        &mut self,
        player: PlayerId,
        row: &LifeSkillRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_life_skills (
                 player_id, life_type, skill_id, level, start_study_time, studying_level, study_finish_time
             ) VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, life_type, skill_id) DO UPDATE SET
                 level = excluded.level,
                 start_study_time = excluded.start_study_time,
                 studying_level = excluded.studying_level,
                 study_finish_time = excluded.study_finish_time",
        )
        .bind(player.0)
        .bind(row.life_type)
        .bind(row.skill_id)
        .bind(row.level)
        .bind(row.start_study_time)
        .bind(row.studying_level)
        .bind(row.study_finish_time)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_all_studying_life_skills_tx(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<LifeSkillRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT life_type, skill_id, level, start_study_time, studying_level, study_finish_time
             FROM player_life_skills
             WHERE player_id = ? AND studying_level > 0
             ORDER BY life_type, skill_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.into_iter().map(row_to_skill).collect()
    }

    async fn list_life_achieves_tx(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> Result<Vec<LifeAchieveRow>, StoreError> {
        list_achieves_conn(&mut *self.0, player, life_type).await
    }

    async fn increment_life_achieve(
        &mut self,
        player: PlayerId,
        life_type: u32,
        achieve_id: u32,
        delta: u32,
    ) -> Result<LifeAchieveRow, StoreError> {
        sqlx::query(
            "INSERT INTO player_life_achieves (player_id, life_type, achieve_id, count, rewarded)
             VALUES (?, ?, ?, ?, FALSE)
             ON CONFLICT (player_id, life_type, achieve_id) DO UPDATE SET
                 count = count + excluded.count",
        )
        .bind(player.0)
        .bind(life_type)
        .bind(achieve_id)
        .bind(delta)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        let r = sqlx::query(
            "SELECT life_type, achieve_id, count, rewarded
             FROM player_life_achieves
             WHERE player_id = ? AND life_type = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(life_type)
        .bind(achieve_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        row_to_achieve(r)
    }

    async fn mark_life_achieve_rewarded(
        &mut self,
        player: PlayerId,
        life_type: u32,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        let already: Option<bool> = sqlx::query_scalar(
            "SELECT rewarded FROM player_life_achieves
             WHERE player_id = ? AND life_type = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(life_type)
        .bind(achieve_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        if already == Some(true) {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO player_life_achieves (player_id, life_type, achieve_id, count, rewarded)
             VALUES (?, ?, ?, 1, TRUE)
             ON CONFLICT (player_id, life_type, achieve_id) DO UPDATE SET rewarded = TRUE",
        )
        .bind(player.0)
        .bind(life_type)
        .bind(achieve_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(true)
    }
}

async fn list_skills_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
    life_type: u32,
) -> Result<Vec<LifeSkillRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT life_type, skill_id, level, start_study_time, studying_level, study_finish_time
         FROM player_life_skills WHERE player_id = ? AND life_type = ? ORDER BY skill_id",
    )
    .bind(player.0)
    .bind(life_type)
    .fetch_all(exec)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_skill).collect()
}

fn row_to_skill(r: sqlx::sqlite::SqliteRow) -> Result<LifeSkillRow, StoreError> {
    Ok(LifeSkillRow {
        life_type: col(&r, "life_type")?,
        skill_id: col(&r, "skill_id")?,
        level: col(&r, "level")?,
        start_study_time: col(&r, "start_study_time")?,
        studying_level: col(&r, "studying_level")?,
        study_finish_time: col(&r, "study_finish_time")?,
    })
}

pub(crate) async fn list_achieves_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
    life_type: u32,
) -> Result<Vec<LifeAchieveRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT life_type, achieve_id, count, rewarded
         FROM player_life_achieves WHERE player_id = ? AND life_type = ? ORDER BY achieve_id",
    )
    .bind(player.0)
    .bind(life_type)
    .fetch_all(exec)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_achieve).collect()
}

fn row_to_achieve(r: sqlx::sqlite::SqliteRow) -> Result<LifeAchieveRow, StoreError> {
    Ok(LifeAchieveRow {
        life_type: col(&r, "life_type")?,
        achieve_id: col(&r, "achieve_id")?,
        count: col(&r, "count")?,
        rewarded: r.try_get("rewarded").map_err(backend)?,
    })
}
