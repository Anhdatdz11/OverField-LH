use crate::{
    SqliteRepository, backend, check_integrity,
    state::{save_appearance, save_outfit},
};
use lh_application::{
    canonical::{CanonicalImport, ImportRepository},
    ports::StoreError,
};
use lh_types::PlayerId;

impl ImportRepository for SqliteRepository {
    async fn import_metadata(
        &mut self,
        manifest: &str,
        fingerprint: &str,
        utc: &str,
    ) -> Result<(), StoreError> {
        let result = sqlx::query("INSERT INTO save_metadata VALUES (1, 3, ?, ?, ?, ?) ON CONFLICT (singleton) DO NOTHING")
            .bind(manifest).bind(fingerprint).bind(utc).bind(utc)
            .execute(&mut *self.0).await.map_err(backend)?;
        if result.rows_affected() != 1 {
            return Err(StoreError::AlreadyImported);
        }
        Ok(())
    }

    async fn create_garden(&mut self, player: PlayerId, name: &str) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_gardens (player_id, garden_name) VALUES (?, ?)")
            .bind(player.0)
            .bind(name)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn insert_canonical(&mut self, data: &CanonicalImport) -> Result<(), StoreError> {
        let id = data.profile.id();
        let conn = &mut *self.0;
        sqlx::query(
            "UPDATE players SET level = ?, exp = ?, sex = ?, sign = ?, head_id = ?,
             phone_background_id = ?, phone_case_id = ?, birthday = ?, is_hide_birthday = ?,
             hide_value = ?, tags = ? WHERE player_id = ?",
        )
        .bind(data.level)
        .bind(data.exp)
        .bind(data.sex)
        .bind(data.sign.as_str())
        .bind(data.head_id)
        .bind(data.phone_background_id)
        .bind(data.phone_case_id)
        .bind(&data.birthday)
        .bind(data.is_hide_birthday)
        .bind(data.hide_value.bits())
        .bind(data.tags.bits())
        .bind(id.0)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        for character in &data.characters {
            sqlx::query(
                "INSERT INTO player_characters (player_id, character_id, level, max_level,
                 exp, star, in_use_equipment_preset_idx, in_use_outfit_preset_idx,
                 gather_weapon, mp_game_weapon, is_unlock_payment) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ).bind(id.0).bind(character.character_id).bind(character.level).bind(character.max_level)
                .bind(character.exp).bind(character.star).bind(character.in_use_equipment_preset_idx)
                .bind(character.in_use_outfit_preset_idx).bind(character.gather_weapon)
                .bind(character.mp_game_weapon).bind(character.is_unlock_payment)
                .execute(&mut *conn).await.map_err(backend)?;
            for skill in &character.skills {
                sqlx::query("INSERT INTO character_skills (player_id, character_id, skill_id, level) VALUES (?, ?, ?, ?)")
                    .bind(id.0).bind(character.character_id).bind(skill.skill_id).bind(skill.level)
                    .execute(&mut *conn).await.map_err(backend)?;
            }
            for outfit in &character.outfits {
                save_outfit(conn, id, character.character_id, outfit).await?;
            }
            if let Some(appearance) = &character.appearance {
                save_appearance(conn, id, character.character_id, appearance).await?;
            }
        }
        for gear in &data.gear {
            sqlx::query(
                "INSERT INTO player_items_instanced (player_id, instance_id, gear_category, config_id, level, rank, locked,
                 equipped_character_id, main_stats_json, sub_stats_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ).bind(id.0).bind(gear.instance_id).bind(&gear.gear_category).bind(gear.config_id)
                .bind(gear.level).bind(gear.rank).bind(gear.locked).bind(gear.equipped_character_id)
                .bind(gear.main_stats.to_string()).bind(gear.sub_stats.to_string())
                .execute(&mut *conn).await.map_err(backend)?;
        }
        for c in &data.characters {
            for equipment in &c.equipment {
                sqlx::query(
                    "INSERT INTO character_equipment_presets (player_id, character_id, preset_index, weapon_instance_id,
                     armor_instance_ids_json, poster_instance_ids_json) VALUES (?, ?, ?, ?, ?, ?)",
                ).bind(id.0).bind(c.character_id).bind(equipment.preset_index).bind(equipment.weapon_instance_id)
                    .bind(serde_json::to_string(&equipment.armor_instance_ids).map_err(backend)?)
                    .bind(serde_json::to_string(&equipment.poster_instance_ids).map_err(backend)?)
                    .execute(&mut *conn).await.map_err(backend)?;
            }
        }
        for item in &data.stackables {
            sqlx::query("INSERT INTO player_items_stackable (player_id, item_id, bag_tab, count) VALUES (?, ?, ?, ?)")
                .bind(id.0).bind(item.item_id).bind(item.bag_tab).bind(item.count)
                .execute(&mut *conn).await.map_err(backend)?;
        }
        for (sql, values) in [
            (
                "INSERT INTO player_unlock_functions (player_id, function_id) VALUES (?, ?)",
                &data.unlock_function_ids,
            ),
            (
                "INSERT INTO player_owned_fashions (player_id, fashion_id) VALUES (?, ?)",
                &data.owned_fashion_ids,
            ),
            (
                "INSERT INTO player_unlocked_heads (player_id, head_id) VALUES (?, ?)",
                &data.unlocked_head_ids,
            ),
        ] {
            for value in values {
                sqlx::query(sql)
                    .bind(id.0)
                    .bind(value)
                    .execute(&mut *conn)
                    .await
                    .map_err(backend)?;
            }
        }
        for team in &data.teams {
            sqlx::query("INSERT INTO player_teams (player_id, team_index, is_active, character_ids_json) VALUES (?, ?, ?, ?)")
                .bind(id.0).bind(team.team_index).bind(team.is_active)
                .bind(serde_json::to_string(&team.character_ids).map_err(backend)?)
                .execute(&mut *conn).await.map_err(backend)?;
        }
        for node in &data.ability_nodes {
            sqlx::query(
                "INSERT INTO player_ability_nodes (player_id, node_id, level) VALUES (?, ?, ?)",
            )
            .bind(id.0)
            .bind(node.node_id)
            .bind(node.level)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        }
        for node in &data.bless_nodes {
            sqlx::query("INSERT INTO player_bless_nodes (player_id, def_id, level, unlocked) VALUES (?, ?, ?, ?)")
                .bind(id.0).bind(node.def_id).bind(node.level).bind(node.unlocked)
                .execute(&mut *conn).await.map_err(backend)?;
        }
        let garden = &data.garden;
        sqlx::query(
            "INSERT INTO player_gardens (player_id, garden_name, is_open, like_num, access_num,
             furniture_num, furniture_limit_num, password_hash, password_expire_time) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ).bind(id.0).bind(&garden.name).bind(garden.is_open).bind(garden.like_num).bind(garden.access_num)
            .bind(garden.furniture_num).bind(garden.furniture_limit_num).bind(&data.garden_password_hash)
            .bind(garden.password_expire_time).execute(&mut *conn).await.map_err(backend)?;
        for p in &garden.furniture {
            let [x, y, z] = p.position();
            let [rx, ry, rz] = p.rotation();
            sqlx::query(
                "INSERT INTO garden_placed_furniture (player_id, furniture_instance_id, furniture_item_id,
                 pos_x, pos_y, pos_z, rot_x, rot_y, rot_z, layer_num) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            ).bind(id.0).bind(p.id().0).bind(p.item().0).bind(x).bind(y).bind(z).bind(rx).bind(ry).bind(rz).bind(p.layer())
                .execute(&mut *conn).await.map_err(backend)?;
        }
        self.insert_retained(id, &data.retained).await
    }

    async fn insert_retained(
        &mut self,
        id: PlayerId,
        rows: &lh_application::state::RetainedSections,
    ) -> Result<(), StoreError> {
        for (name, value) in rows {
            sqlx::query("INSERT INTO canonical_retained_sections (player_id, section, body_json) VALUES (?, ?, ?)")
                .bind(id.0).bind(name).bind(value.to_string()).execute(&mut *self.0).await.map_err(backend)?;
        }
        Ok(())
    }

    async fn verify_import(&mut self, data: &CanonicalImport) -> Result<(), StoreError> {
        let conn = &mut *self.0;
        check_integrity(conn).await?;
        let id = data.profile.id().0;
        macro_rules! check {
            ($table:literal, $expected:expr) => {
                (
                    $table,
                    concat!("SELECT count(*) FROM ", $table, " WHERE player_id = ?"),
                    $expected,
                )
            };
        }
        for (table, sql, expected) in [
            check!("accounts", 1),
            check!("players", 1),
            check!("player_gardens", 1),
            check!("player_characters", data.characters.len()),
            check!(
                "character_skills",
                data.characters.iter().map(|c| c.skills.len()).sum()
            ),
            check!(
                "character_outfit_presets",
                data.characters.iter().map(|c| c.outfits.len()).sum()
            ),
            check!(
                "character_equipment_presets",
                data.characters.iter().map(|c| c.equipment.len()).sum()
            ),
            check!(
                "character_appearances",
                data.characters
                    .iter()
                    .filter(|c| c.appearance.is_some())
                    .count()
            ),
            check!("player_items_stackable", data.stackables.len()),
            check!("player_items_instanced", data.gear.len()),
            check!("player_unlock_functions", data.unlock_function_ids.len()),
            check!("player_owned_fashions", data.owned_fashion_ids.len()),
            check!("player_unlocked_heads", data.unlocked_head_ids.len()),
            check!("player_teams", data.teams.len()),
            check!("player_ability_nodes", data.ability_nodes.len()),
            check!("player_bless_nodes", data.bless_nodes.len()),
            check!("garden_placed_furniture", data.garden.furniture.len()),
            check!("canonical_retained_sections", data.retained.len()),
        ] {
            let observed = sqlx::query_scalar::<_, i64>(sql)
                .bind(id)
                .fetch_one(&mut *conn)
                .await
                .map_err(backend)?;
            if usize::try_from(observed).ok() != Some(expected) {
                return Err(backend(std::io::Error::other(format!(
                    "canonical import row count mismatch in {table}"
                ))));
            }
        }
        Ok(())
    }
}
