use crate::{SqliteRepository, backend};
use lh_application::{
    handlers::item_ops::{BatchInventoryRepository, NewCharacter, NewGear},
    ports::StoreError,
    treasure_maps::TreasureMap,
};
use lh_types::PlayerId;
use std::collections::BTreeMap;

pub(crate) async fn load_treasure_maps(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<Vec<TreasureMap>, StoreError> {
    let rows: Vec<(u32, u32, u32, u32)> = sqlx::query_as(
        "SELECT instance_id, item_id, scene_id, point_index FROM player_treasure_maps
         WHERE player_id = ? ORDER BY instance_id",
    )
    .bind(player.0)
    .fetch_all(conn)
    .await
    .map_err(backend)?;
    Ok(rows
        .into_iter()
        .map(
            |(instance_id, item_id, scene_id, point_index)| TreasureMap {
                instance_id,
                item_id,
                scene_id,
                point_index,
            },
        )
        .collect())
}

impl BatchInventoryRepository for SqliteRepository {
    async fn owns_reward_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM player_items_instanced WHERE player_id=?1 AND config_id=?2)
                OR EXISTS(SELECT 1 FROM player_items_stackable WHERE player_id=?1 AND item_id=?2 AND count>0)
                OR EXISTS(SELECT 1 FROM player_owned_fashions WHERE player_id=?1 AND fashion_id=?2)",
        ).bind(player.0).bind(item_id).fetch_one(&mut *self.0).await.map_err(backend)
    }

    async fn stackable_balance(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<i64, StoreError> {
        let count: Option<i64> = sqlx::query_scalar(
            "SELECT count FROM player_items_stackable WHERE player_id = ? AND item_id = ?",
        )
        .bind(player.0)
        .bind(item_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count.unwrap_or(0))
    }

    async fn furniture_in_use(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<i64, StoreError> {
        sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM garden_placed_furniture
                     WHERE player_id = ?1 AND furniture_item_id = ?2)
                  + (SELECT count(*) FROM player_handing_furniture
                     WHERE player_id = ?1 AND item_id = ?2 AND debited = 1)",
        )
        .bind(player.0)
        .bind(item_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn adjust_stackable(
        &mut self,
        player: PlayerId,
        item_id: u32,
        bag_tab: u32,
        delta: i64,
    ) -> Result<Option<i64>, StoreError> {
        let conn = &mut *self.0;
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT count FROM player_items_stackable WHERE player_id = ? AND item_id = ?",
        )
        .bind(player.0)
        .bind(item_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
        let cur_val = current.unwrap_or(0);
        let Some(next) = cur_val.checked_add(delta) else {
            return Ok(None);
        };
        if next < 0 {
            return Ok(None);
        }
        sqlx::query(
            "INSERT INTO player_items_stackable (player_id, item_id, bag_tab, count)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, item_id) DO UPDATE SET count = excluded.count",
        )
        .bind(player.0)
        .bind(item_id)
        .bind(bag_tab)
        .bind(next)
        .execute(conn)
        .await
        .map_err(backend)?;
        Ok(Some(next))
    }

    async fn treasure_maps(&mut self, player: PlayerId) -> Result<Vec<TreasureMap>, StoreError> {
        load_treasure_maps(&mut self.0, player).await
    }

    async fn add_treasure_map(
        &mut self,
        player: PlayerId,
        item_id: u32,
        scene_id: u32,
        point_index: u32,
    ) -> Result<TreasureMap, StoreError> {
        let instance_id = sqlx::query_scalar(
            "INSERT INTO player_treasure_maps (player_id, item_id, scene_id, point_index)
             VALUES (?, ?, ?, ?) RETURNING instance_id",
        )
        .bind(player.0)
        .bind(item_id)
        .bind(scene_id)
        .bind(point_index)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(TreasureMap {
            instance_id,
            item_id,
            scene_id,
            point_index,
        })
    }

    async fn remove_treasure_map(
        &mut self,
        player: PlayerId,
        instance_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM player_treasure_maps WHERE player_id = ? AND instance_id = ?")
            .bind(player.0)
            .bind(instance_id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn quest_statuses(&mut self, player: PlayerId) -> Result<BTreeMap<u32, i32>, StoreError> {
        let rows: Vec<(u32, i32)> =
            sqlx::query_as("SELECT quest_id, status FROM player_quests WHERE player_id = ?")
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    fn note_spent(&mut self, player: PlayerId, item_id: u32, amount: i64) {
        let spent = self.1.entry((player, item_id)).or_default();
        *spent = spent.saturating_add(amount);
    }

    fn take_spent(&mut self, player: PlayerId) -> Vec<(u32, i64)> {
        self.1
            .extract_if((player, 0)..=(player, u32::MAX), |_, _| true)
            .map(|((_, item), amount)| (item, amount))
            .collect()
    }

    async fn player_level_and_exp(&mut self, player: PlayerId) -> Result<(u32, u32), StoreError> {
        sqlx::query_as("SELECT level, exp FROM players WHERE player_id = ?")
            .bind(player.0)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?
            .ok_or(StoreError::MissingPlayer)
    }

    async fn set_player_level_and_exp(
        &mut self,
        player: PlayerId,
        level: u32,
        exp: u32,
    ) -> Result<(), StoreError> {
        let res = sqlx::query(
            "UPDATE players SET level = ?, exp = ?, revision = revision + 1 WHERE player_id = ?",
        )
        .bind(level)
        .bind(exp)
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if res.rows_affected() != 1 {
            return Err(StoreError::MissingPlayer);
        }
        Ok(())
    }

    async fn insert_instanced_gear(
        &mut self,
        player: PlayerId,
        gear: &NewGear,
    ) -> Result<u32, StoreError> {
        let conn = &mut *self.0;
        let max_id: Option<u32> = sqlx::query_scalar(
            "SELECT MAX(instance_id) FROM player_items_instanced WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_one(&mut *conn)
        .await
        .map_err(backend)?;
        let instance_id = max_id.unwrap_or(0).saturating_add(1);
        sqlx::query(
            "INSERT INTO player_items_instanced
             (player_id, instance_id, gear_category, config_id, level, rank, locked, equipped_character_id, main_stats_json, sub_stats_json)
             VALUES (?, ?, ?, ?, ?, ?, FALSE, NULL, ?, ?)",
        )
        .bind(player.0)
        .bind(instance_id)
        .bind(&gear.gear_category)
        .bind(gear.config_id)
        .bind(gear.level)
        .bind(gear.rank)
        .bind(gear.main_stats.to_string())
        .bind(gear.sub_stats.to_string())
        .execute(conn)
        .await
        .map_err(backend)?;
        Ok(instance_id)
    }

    async fn owns_fashion(
        &mut self,
        player: PlayerId,
        fashion_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_owned_fashions WHERE player_id = ? AND fashion_id = ?)",
        )
        .bind(player.0)
        .bind(fashion_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn outfit_dye_plans(
        &mut self,
        player: PlayerId,
        outfit: u32,
    ) -> Result<
        Vec<lh_application::handlers::fashion_and_appearance::FashionDyeSchemeRow>,
        StoreError,
    > {
        use lh_application::handlers::fashion_and_appearance::FashionAppearanceRepository;
        self.load_dye_schemes(player, outfit).await
    }

    async fn grant_fashion(
        &mut self,
        player: PlayerId,
        fashion_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_owned_fashions (player_id, fashion_id) VALUES (?, ?)
             ON CONFLICT (player_id, fashion_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(fashion_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() == 1)
    }

    async fn grant_head(&mut self, player: PlayerId, head_id: u32) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_unlocked_heads (player_id, head_id) VALUES (?, ?)
             ON CONFLICT (player_id, head_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(head_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() == 1)
    }

    async fn grant_unlock_function(
        &mut self,
        player: PlayerId,
        function_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_unlock_functions (player_id, function_id) VALUES (?, ?)
             ON CONFLICT (player_id, function_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(function_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() == 1)
    }

    async fn grant_character(
        &mut self,
        player: PlayerId,
        character: &NewCharacter<'_>,
    ) -> Result<bool, StoreError> {
        let character_id = character.character_id;
        let max_level = character.max_level.max(20) as i64;
        let conn = &mut *self.0;
        let res = sqlx::query(
            "INSERT INTO player_characters (player_id, character_id, level, max_level, exp, star)
             VALUES (?, ?, 1, ?, 0, 0)
             ON CONFLICT (player_id, character_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(character_id)
        .bind(max_level)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        if res.rows_affected() == 0 {
            return Ok(false);
        }
        for preset_index in 0..3_i64 {
            sqlx::query(
                "INSERT INTO character_outfit_presets (player_id, character_id, preset_index, hat, hair, clothes, ornament)
                 VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT (player_id, character_id, preset_index) DO NOTHING",
            )
            .bind(player.0)
            .bind(character_id)
            .bind(preset_index)
            .bind(character.hat)
            .bind(character.hair)
            .bind(character.clothes)
            .bind(character.orn)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
            sqlx::query(
                "INSERT INTO character_equipment_presets (player_id, character_id, preset_index)
                 VALUES (?, ?, ?) ON CONFLICT (player_id, character_id, preset_index) DO NOTHING",
            )
            .bind(player.0)
            .bind(character_id)
            .bind(preset_index)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        }
        for fashion_id in [
            character.hat,
            character.hair,
            character.clothes,
            character.orn,
        ] {
            if fashion_id > 0 {
                sqlx::query(
                    "INSERT INTO player_owned_fashions (player_id, fashion_id) VALUES (?, ?)
                     ON CONFLICT (player_id, fashion_id) DO NOTHING",
                )
                .bind(player.0)
                .bind(fashion_id)
                .execute(&mut *conn)
                .await
                .map_err(backend)?;
            }
        }
        // Umbrella defaults to 0 (no hardcoded 4050 placeholder).
        sqlx::query(
            "INSERT INTO character_appearances (player_id, character_id, badge, umbrella_id)
             VALUES (?, ?, 0, 0) ON CONFLICT (player_id, character_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(character_id)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        for &skill_id in character.skills {
            sqlx::query(
                "INSERT INTO character_skills (player_id, character_id, skill_id, level)
                 VALUES (?, ?, ?, 1) ON CONFLICT (player_id, character_id, skill_id) DO NOTHING",
            )
            .bind(player.0)
            .bind(character_id)
            .bind(skill_id)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        }
        Ok(true)
    }

    async fn grant_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
    ) -> Result<(u32, u32), StoreError> {
        sqlx::query(
            "INSERT INTO player_weapon_inscriptions (player_id, inscription_id, level, weapon_instance_id)
             VALUES (?, ?, 1, NULL)
             ON CONFLICT (player_id, inscription_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(inscription_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        let (level, weapon_instance_id): (u32, u32) = sqlx::query_as(
            "SELECT level, COALESCE(weapon_instance_id, 0)
             FROM player_weapon_inscriptions
             WHERE player_id = ? AND inscription_id = ?",
        )
        .bind(player.0)
        .bind(inscription_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok((level.max(1), weapon_instance_id))
    }
}
