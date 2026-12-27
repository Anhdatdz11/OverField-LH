use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    handlers::character_and_equipment::{
        CharacterAchieveClaimState, CharacterEquipmentReader, CharacterEquipmentRepository,
    },
    ports::StoreError,
    state::{Character, Equipment, EquipmentItem, Gear},
};
use lh_types::PlayerId;
use serde_json::Value;
use sqlx::sqlite::SqliteRow;
use std::collections::{BTreeMap, BTreeSet};

impl CharacterEquipmentReader for SqliteStore {
    async fn list_gear_by_category(
        &self,
        player: PlayerId,
        category: &str,
    ) -> Result<Vec<Gear>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_items_instanced
             WHERE player_id = ? AND lower(gear_category) = lower(?)
             ORDER BY instance_id",
        )
        .bind(player.0)
        .bind(category)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter().map(gear_row).collect()
    }

    async fn list_equipped_gear(&self, player: PlayerId) -> Result<Vec<Gear>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_items_instanced
             WHERE player_id = ? AND equipped_character_id IS NOT NULL
             ORDER BY instance_id",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter().map(gear_row).collect()
    }

    async fn character_achieve_state(
        &self,
        player: PlayerId,
        character_id: u32,
        achieve_ids: &[u32],
    ) -> Result<CharacterAchieveClaimState, StoreError> {
        let is_unlocked_payment: Option<bool> = sqlx::query_scalar(
            "SELECT is_unlock_payment FROM player_characters WHERE player_id = ? AND character_id = ?",
        )
        .bind(player.0)
        .bind(character_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        let Some(is_unlocked_payment) = is_unlocked_payment else {
            return Err(StoreError::MissingConfig);
        };
        let rewarded_indices: Vec<u32> = sqlx::query_scalar(
            "SELECT claim_id FROM player_character_achieve_claims
             WHERE player_id = ? AND character_id = ? AND claim_kind = 'reward_index'
             ORDER BY claim_id",
        )
        .bind(player.0)
        .bind(character_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let rewarded_badges: Vec<u32> = sqlx::query_scalar(
            "SELECT claim_id FROM player_character_achieve_claims
             WHERE player_id = ? AND character_id = ? AND claim_kind = 'badge'
             ORDER BY claim_id",
        )
        .bind(player.0)
        .bind(character_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut achieves = Vec::new();
        for &aid in achieve_ids {
            let row: Option<(i64, bool)> = sqlx::query_as(
                "SELECT count, finished FROM player_achievements WHERE player_id = ? AND achieve_id = ?",
            )
            .bind(player.0)
            .bind(aid)
            .fetch_optional(&self.pool)
            .await
            .map_err(backend)?;
            if let Some((count, finished)) = row {
                achieves.push((aid, count.max(0) as u64, finished));
            }
        }
        Ok(CharacterAchieveClaimState {
            is_unlocked_payment,
            rewarded_indices,
            rewarded_badges,
            achieves,
        })
    }
}

impl CharacterEquipmentRepository for SqliteRepository {
    async fn load_character(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> Result<Option<Character>, StoreError> {
        crate::state::load_one_character(&mut self.0, player, character_id).await
    }

    async fn list_owned_character_ids(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<u32> =
            sqlx::query_scalar("SELECT character_id FROM player_characters WHERE player_id = ?")
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(ids.into_iter().collect())
    }

    async fn update_character_level(
        &mut self,
        player: PlayerId,
        character_id: u32,
        level: u32,
        exp: u32,
        max_level: u32,
        star: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_characters SET level = ?, exp = ?, max_level = ?, star = ?
             WHERE player_id = ? AND character_id = ?",
        )
        .bind(level)
        .bind(exp)
        .bind(max_level)
        .bind(star)
        .bind(player.0)
        .bind(character_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn upsert_character_skill(
        &mut self,
        player: PlayerId,
        character_id: u32,
        skill_id: u32,
        level: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO character_skills (player_id, character_id, skill_id, level)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, character_id, skill_id) DO UPDATE SET level = excluded.level",
        )
        .bind(player.0)
        .bind(character_id)
        .bind(skill_id)
        .bind(level)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn set_character_gather_weapon(
        &mut self,
        player: PlayerId,
        character_id: u32,
        weapon_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_characters SET gather_weapon = ? WHERE player_id = ? AND character_id = ?",
        )
        .bind(weapon_id)
        .bind(player.0)
        .bind(character_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_all_gear_map(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeMap<u32, Gear>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_items_instanced WHERE player_id = ? ORDER BY instance_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        let mut map = BTreeMap::new();
        for row in rows {
            let g = gear_row(row)?;
            map.insert(g.instance_id, g);
        }
        Ok(map)
    }

    async fn save_equipment_preset(
        &mut self,
        player: PlayerId,
        character_id: u32,
        preset: &Equipment,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO character_equipment_presets
             (player_id, character_id, preset_index, weapon_instance_id, armor_instance_ids_json, poster_instance_ids_json)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, character_id, preset_index) DO UPDATE SET
                weapon_instance_id = excluded.weapon_instance_id,
                armor_instance_ids_json = excluded.armor_instance_ids_json,
                poster_instance_ids_json = excluded.poster_instance_ids_json",
        )
        .bind(player.0)
        .bind(character_id)
        .bind(preset.preset_index)
        .bind(preset.weapon_instance_id)
        .bind(serde_json::to_string(&preset.armor_instance_ids).map_err(backend)?)
        .bind(serde_json::to_string(&preset.poster_instance_ids).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn set_active_equipment_preset(
        &mut self,
        player: PlayerId,
        character_id: u32,
        preset_index: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_characters SET in_use_equipment_preset_idx = ?
             WHERE player_id = ? AND character_id = ?",
        )
        .bind(preset_index)
        .bind(player.0)
        .bind(character_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn set_gear_wearer(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        wearer: Option<u32>,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_items_instanced SET equipped_character_id = ?
             WHERE player_id = ? AND instance_id = ?",
        )
        .bind(wearer)
        .bind(player.0)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn clear_preset_item_references(
        &mut self,
        player: PlayerId,
        exclude_char: u32,
        instance_ids: &[u32],
    ) -> Result<(), StoreError> {
        if instance_ids.is_empty() {
            return Ok(());
        }
        let ids_set: BTreeSet<u32> = instance_ids.iter().copied().collect();
        let conn = &mut *self.0;
        let rows = sqlx::query(
            "SELECT character_id, preset_index, weapon_instance_id, armor_instance_ids_json, poster_instance_ids_json
             FROM character_equipment_presets WHERE player_id = ? AND character_id <> ?",
        )
        .bind(player.0)
        .bind(exclude_char)
        .fetch_all(&mut *conn)
        .await
        .map_err(backend)?;
        for row in rows {
            let cid: u32 = col(&row, "character_id")?;
            let pidx: u32 = col(&row, "preset_index")?;
            let mut wep: Option<u32> = col(&row, "weapon_instance_id")?;
            let mut armors: Vec<EquipmentItem> = json(&row, "armor_instance_ids_json")?;
            let mut posters: Vec<EquipmentItem> = json(&row, "poster_instance_ids_json")?;
            let mut dirty = false;
            if let Some(w) = wep
                && ids_set.contains(&w)
            {
                wep = None;
                dirty = true;
            }
            let before_a = armors.len();
            armors.retain(|item| !ids_set.contains(&equip_id(item)));
            if armors.len() != before_a {
                dirty = true;
            }
            let before_p = posters.len();
            posters.retain(|item| !ids_set.contains(&equip_id(item)));
            if posters.len() != before_p {
                dirty = true;
            }
            if dirty {
                sqlx::query(
                    "UPDATE character_equipment_presets
                     SET weapon_instance_id = ?, armor_instance_ids_json = ?, poster_instance_ids_json = ?
                     WHERE player_id = ? AND character_id = ? AND preset_index = ?",
                )
                .bind(wep)
                .bind(serde_json::to_string(&armors).map_err(backend)?)
                .bind(serde_json::to_string(&posters).map_err(backend)?)
                .bind(player.0)
                .bind(cid)
                .bind(pidx)
                .execute(&mut *conn)
                .await
                .map_err(backend)?;
            }
        }
        Ok(())
    }

    async fn update_gear_stats_and_rank(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        rank: u32,
        locked: bool,
        main_stats: &Value,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_items_instanced SET rank = ?, locked = ?, main_stats_json = ?
             WHERE player_id = ? AND instance_id = ?",
        )
        .bind(rank)
        .bind(locked)
        .bind(main_stats.to_string())
        .bind(player.0)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn delete_gear_instances(
        &mut self,
        player: PlayerId,
        instance_ids: &[u32],
    ) -> Result<(), StoreError> {
        self.clear_preset_item_references(player, 0, instance_ids)
            .await?;
        for &id in instance_ids {
            // Detach before deletion to preserve the player on the composite foreign key.
            self.clear_weapon_inscription(player, id).await?;
            // Some weapons drop only for players who have had them, so a dismantled one is remembered.
            sqlx::query(
                "INSERT OR IGNORE INTO player_collected_items (player_id, item_id)
                 SELECT player_id, config_id FROM player_items_instanced
                 WHERE player_id = ? AND instance_id = ? AND lower(gear_category) = 'weapon'",
            )
            .bind(player.0)
            .bind(id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
            sqlx::query(
                "DELETE FROM player_items_instanced WHERE player_id = ? AND instance_id = ?",
            )
            .bind(player.0)
            .bind(id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }

    async fn has_poster_illustration_claim(
        &mut self,
        player: PlayerId,
        illustration_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_poster_illustration_claims WHERE player_id = ? AND illustration_id = ?)",
        )
        .bind(player.0)
        .bind(illustration_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn insert_poster_illustration_claim(
        &mut self,
        player: PlayerId,
        illustration_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_poster_illustration_claims (player_id, illustration_id) VALUES (?, ?)",
        )
        .bind(player.0)
        .bind(illustration_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn active_captain(&mut self, player: PlayerId) -> Result<Option<u32>, StoreError> {
        let captain: Option<Option<u32>> = sqlx::query_scalar(
            "SELECT json_extract(character_ids_json, '$[0]') FROM player_teams
             WHERE player_id = ? AND is_active = TRUE ORDER BY team_index LIMIT 1",
        )
        .bind(player.0)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(captain.flatten())
    }

    async fn save_active_team(
        &mut self,
        player: PlayerId,
        character_ids: &[u32],
    ) -> Result<(), StoreError> {
        let conn = &mut *self.0;
        let json_ids = serde_json::to_string(character_ids).map_err(backend)?;
        let updated = sqlx::query(
            "UPDATE player_teams SET character_ids_json = ? WHERE player_id = ? AND is_active = TRUE",
        )
        .bind(&json_ids)
        .bind(player.0)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        if updated.rows_affected() == 0 {
            sqlx::query(
                "INSERT INTO player_teams (player_id, team_index, is_active, character_ids_json)
                 VALUES (?, 0, TRUE, ?)
                 ON CONFLICT (player_id, team_index) DO UPDATE SET
                    is_active = TRUE,
                    character_ids_json = excluded.character_ids_json",
            )
            .bind(player.0)
            .bind(&json_ids)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }

    async fn load_weapon_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
    ) -> Result<Option<(u32, Option<u32>)>, StoreError> {
        sqlx::query_as(
            "SELECT level, weapon_instance_id FROM player_weapon_inscriptions
             WHERE player_id = ? AND inscription_id = ?",
        )
        .bind(player.0)
        .bind(inscription_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn upsert_weapon_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
        level: u32,
        weapon_instance_id: Option<u32>,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_weapon_inscriptions (player_id, inscription_id, level, weapon_instance_id)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, inscription_id) DO UPDATE SET
                level = excluded.level,
                weapon_instance_id = excluded.weapon_instance_id",
        )
        .bind(player.0)
        .bind(inscription_id)
        .bind(level)
        .bind(weapon_instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn clear_weapon_inscription(
        &mut self,
        player: PlayerId,
        weapon_instance_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_weapon_inscriptions SET weapon_instance_id = NULL
             WHERE player_id = ? AND weapon_instance_id = ?",
        )
        .bind(player.0)
        .bind(weapon_instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn insert_character_achieve_claim(
        &mut self,
        player: PlayerId,
        character_id: u32,
        kind: &str,
        claim_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_character_achieve_claims (player_id, character_id, claim_kind, claim_id)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, character_id, claim_kind, claim_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(character_id)
        .bind(kind)
        .bind(claim_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if res.rows_affected() == 1 && kind == "badge" {
            sqlx::query(
                "INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
                 VALUES (?, ?, 1, TRUE, 0, TRUE)
                 ON CONFLICT (player_id, achieve_id) DO UPDATE SET rewarded = TRUE, finished = TRUE",
            )
            .bind(player.0)
            .bind(claim_id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(res.rows_affected() == 1)
    }

    async fn is_achieve_finished_tx(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_achievements WHERE player_id = ? AND achieve_id = ? AND finished = TRUE)",
        )
        .bind(player.0)
        .bind(achieve_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn character_achieve_claims_tx(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> Result<(Vec<u32>, Vec<u32>), StoreError> {
        let rows: Vec<(String, u32)> = sqlx::query_as(
            "SELECT claim_kind, claim_id FROM player_character_achieve_claims
             WHERE player_id = ? AND character_id = ? ORDER BY claim_id",
        )
        .bind(player.0)
        .bind(character_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        let mut reward_indexes = Vec::new();
        let mut achieve_ids = Vec::new();
        for (kind, claim_id) in rows {
            if kind == "reward_index" {
                reward_indexes.push(claim_id);
            } else {
                achieve_ids.push(claim_id);
            }
        }
        Ok((reward_indexes, achieve_ids))
    }

    async fn set_day0_profile_defaults(
        &mut self,
        player: PlayerId,
        head_id: u32,
        phone_background_id: u32,
        phone_case_id: u32,
        create_time_epoch: u32,
    ) -> Result<(), StoreError> {
        let res = sqlx::query(
            "UPDATE players
                SET head_id = CASE WHEN head_id = 0 THEN ?1 ELSE head_id END,
                    phone_background_id = CASE WHEN phone_background_id = 0 THEN ?2 ELSE phone_background_id END,
                    phone_case_id = CASE WHEN phone_case_id = 0 THEN ?3 ELSE phone_case_id END,
                    create_time_epoch = CASE WHEN create_time_epoch = 0 THEN ?4 ELSE create_time_epoch END,
                    revision = revision + 1
              WHERE player_id = ?5",
        )
        .bind(head_id)
        .bind(phone_background_id)
        .bind(phone_case_id)
        .bind(create_time_epoch)
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if res.rows_affected() != 1 {
            return Err(StoreError::MissingPlayer);
        }
        Ok(())
    }
}

pub(crate) fn gear_row(row: SqliteRow) -> Result<Gear, StoreError> {
    Ok(Gear {
        instance_id: col(&row, "instance_id")?,
        gear_category: col(&row, "gear_category")?,
        config_id: col(&row, "config_id")?,
        level: col(&row, "level")?,
        rank: col(&row, "rank")?,
        locked: col(&row, "locked")?,
        equipped_character_id: col(&row, "equipped_character_id")?,
        main_stats: json(&row, "main_stats_json")?,
        sub_stats: json(&row, "sub_stats_json")?,
    })
}

fn equip_id(item: &EquipmentItem) -> u32 {
    match item {
        EquipmentItem::Slotted { instance_id, .. } | EquipmentItem::Id(instance_id) => *instance_id,
    }
}
