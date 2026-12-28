use crate::{SqliteRepository, SqliteStore, backend};
use lh_application::{
    ServiceError,
    ports::StoreError,
    state::{
        Account, Character, Cosmetic, Equipment, Garden, GardenAccess, Gear, Inventory,
        MainDataExtras, Player, Skill, Snapshot, Stackable, StateChange, StateEffect,
        StateRepository, Team,
    },
};
use lh_domain::{
    Appearance, HideFlags, Outfit, OutfitVisibility, Placement, PlayerTags, WorldProgress,
};
use lh_types::{
    FurnitureInstanceId, ItemTemplateId, PlayerId, PlayerLabel, WorldLevelDb, WorldLevelWire,
};
use sqlx::{Decode, Row, Sqlite, SqliteConnection, Type, sqlite::SqliteRow};

pub(crate) fn col<'r, T: Decode<'r, Sqlite> + Type<Sqlite>>(
    row: &'r SqliteRow,
    name: &str,
) -> Result<T, StoreError> {
    row.try_get(name).map_err(backend)
}

pub(crate) fn json<T: serde::de::DeserializeOwned>(
    row: &SqliteRow,
    column: &str,
) -> Result<T, StoreError> {
    serde_json::from_str(col::<&str>(row, column)?).map_err(backend)
}

impl SqliteStore {
    pub async fn cn_year(&self) -> Result<u32, StoreError> {
        sqlx::query_scalar("SELECT CAST(strftime('%Y', 'now', '+8 hours') AS INTEGER)")
            .fetch_one(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn account_identity(
        &self,
        label: PlayerLabel,
    ) -> Result<Option<(PlayerId, u32, String)>, StoreError> {
        let row: Option<(u32, u32, String)> = sqlx::query_as(
            "SELECT player_id, account_type, sdk_uid FROM accounts WHERE player_label = ?",
        )
        .bind(label.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        Ok(row.map(|(id, kind, uid)| (PlayerId(id), kind, uid)))
    }

    pub async fn garden_access(
        &self,
        label: PlayerLabel,
    ) -> Result<Option<GardenAccess>, StoreError> {
        let row: Option<(u32, bool, String, i64)> = sqlx::query_as(
            "SELECT g.player_id, g.is_open, g.password_hash, g.password_expire_time
             FROM player_gardens g JOIN players p ON p.player_id = g.player_id WHERE p.player_label = ?",
        ).bind(label.0).fetch_optional(&self.pool).await.map_err(backend)?;
        Ok(row.map(
            |(id, is_open, password_hash, password_expire_time)| GardenAccess {
                owner: PlayerId(id),
                is_open,
                password_hash,
                password_expire_time,
            },
        ))
    }

    pub async fn utc_now(&self) -> Result<String, StoreError> {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')")
            .fetch_one(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn account(
        &self,
        account_type: u32,
        sdk_uid: &str,
    ) -> Result<Option<Account>, StoreError> {
        let row: Option<(u32, bool, i64)> = sqlx::query_as(
            "SELECT player_id, is_banned, ban_end_time FROM accounts WHERE account_type = ? AND sdk_uid = ?",
        ).bind(account_type).bind(sdk_uid).fetch_optional(&self.pool).await.map_err(backend)?;
        Ok(row.map(|(id, banned, ban_end_time)| Account {
            player: PlayerId(id),
            banned,
            ban_end_time,
        }))
    }

    pub async fn player(&self, id: PlayerId) -> Result<Player, StoreError> {
        player(&mut *self.pool.acquire().await.map_err(backend)?, id).await
    }

    pub async fn snapshot(&self, id: PlayerId) -> Result<Snapshot, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let player = player(&mut tx, id).await?;
        let characters = characters(&mut tx, id).await?;
        let active_team = sqlx::query(
            "SELECT team_index, character_ids_json FROM player_teams WHERE player_id = ? AND is_active = TRUE ORDER BY team_index LIMIT 1",
        ).bind(id.0).fetch_optional(&mut *tx).await.map_err(backend)?.map(|row| {
            Ok::<_, StoreError>(Team {
                team_index: col(&row, "team_index")?, is_active: true, character_ids: json(&row, "character_ids_json")?,
            })
        }).transpose()?;
        let unlock_function_ids = sqlx::query_scalar(
            "SELECT function_id FROM player_unlock_functions WHERE player_id = ? ORDER BY function_id",
        ).bind(id.0).fetch_all(&mut *tx).await.map_err(backend)?;
        let garden = read_garden(&mut tx, id).await?;
        tx.commit().await.map_err(backend)?;
        Ok(Snapshot {
            player,
            characters,
            active_team,
            unlock_function_ids,
            garden,
        })
    }

    pub async fn inventory(&self, id: PlayerId) -> Result<Inventory, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let stackables = sqlx::query("SELECT item_id, bag_tab, count FROM player_items_stackable WHERE player_id = ? ORDER BY item_id")
            .bind(id.0).fetch_all(&mut *tx).await.map_err(backend)?.into_iter().map(|row| {
                Ok(Stackable { item_id: col(&row, "item_id")?, bag_tab: col(&row, "bag_tab")?, count: col(&row, "count")? })
            }).collect::<Result<_, StoreError>>()?;
        let gear = sqlx::query(
            "SELECT * FROM player_items_instanced WHERE player_id = ? ORDER BY instance_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?
        .into_iter()
        .map(|row| {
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
        })
        .collect::<Result<_, StoreError>>()?;
        tx.commit().await.map_err(backend)?;
        Ok(Inventory { stackables, gear })
    }

    pub async fn garden(&self, id: PlayerId) -> Result<Option<Garden>, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let result = read_garden(&mut tx, id).await?;
        tx.commit().await.map_err(backend)?;
        Ok(result)
    }

    pub async fn main_data_extras(&self, id: PlayerId) -> Result<MainDataExtras, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let quests =
            sqlx::query("SELECT * FROM player_quests WHERE player_id = ? ORDER BY quest_id")
                .bind(id.0)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?
                .iter()
                .map(crate::progression::quest_row)
                .collect::<Result<_, _>>()?;
        let mut rewarded_stories: Vec<u32> = sqlx::query_scalar(
            "SELECT story.value FROM canonical_retained_sections s,
                    json_each(s.body_json, '$.rewarded_stories') story
             WHERE s.player_id = ? AND s.section = 'canonical_dmp_v3.quests_and_story'
               AND story.type = 'integer' AND story.value > 0
             UNION
             SELECT story_id FROM player_rewarded_stories WHERE player_id = ?",
        )
        .bind(id.0)
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        rewarded_stories.sort_unstable();
        rewarded_stories.dedup();
        let unlocked_actions = sqlx::query_scalar(
            "SELECT action_id FROM player_unlocked_actions WHERE player_id = ? ORDER BY action_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let chat_emotions = sqlx::query_scalar(
            "SELECT DISTINCT emotion.value FROM canonical_retained_sections s,
                    json_each(s.body_json, '$.chat_emotion_ids') emotion
             WHERE s.player_id = ? AND s.section = 'canonical_dmp_v3.player_model_extras'
               AND emotion.type = 'integer' AND emotion.value > 0 ORDER BY emotion.value",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let reward_levels: Vec<u32> = sqlx::query_scalar(
            "SELECT level FROM player_level_rewards WHERE player_id = ? ORDER BY level",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let unsaved = crate::fashion::load_unsaved_dye_conn(&mut tx, id).await?;
        let total_guarantee_dye_num = unsaved.total_guarantee_dye_num;
        let unsaved_dye = unsaved.has_unsaved.then_some(unsaved);
        let month_card: Option<(i64, u32)> = sqlx::query_as(
            "SELECT month_card_overdue_time, month_card_reward_days
             FROM player_energy_vitality WHERE player_id = ?",
        )
        .bind(id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(backend)?;
        let (month_card_overdue_time, month_card_reward_days) = month_card.unwrap_or((0, 0));
        let daily_row = sqlx::query("SELECT * FROM player_daily_tasks WHERE player_id = ?")
            .bind(id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?;
        let daily_task = daily_row
            .map(|r| {
                Ok::<_, StoreError>(lh_application::handlers::progression::DailyTaskState {
                    reset_day: col(&r, "reset_day")?,
                    tasks: json(&r, "tasks_json")?,
                    today_converted: col(&r, "today_converted")?,
                    exchange_times_left: col(&r, "exchange_times_left")?,
                    progress: col(&r, "progress")?,
                })
            })
            .transpose()?;
        let avatar_frame: Option<u32> =
            sqlx::query_scalar("SELECT avatar_frame_id FROM players WHERE player_id = ?")
                .bind(id.0)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?
                .flatten();
        let pendant: Option<u32> = sqlx::query_scalar(
            "SELECT pendant_id FROM player_appearance_extras WHERE player_id = ?",
        )
        .bind(id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(backend)?;
        let claim_rows: Vec<(u32, String, u32)> = sqlx::query_as(
            "SELECT character_id, claim_kind, claim_id FROM player_character_achieve_claims
             WHERE player_id = ? ORDER BY character_id, claim_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let mut character_achieve_claims: std::collections::BTreeMap<u32, (Vec<u32>, Vec<u32>)> =
            std::collections::BTreeMap::new();
        for (cid, kind, claim_id) in claim_rows {
            let entry = character_achieve_claims.entry(cid).or_default();
            if kind == "reward_index" {
                entry.0.push(claim_id);
            } else {
                entry.1.push(claim_id);
            }
        }
        let fashion_dye_schemes = load_fashion_dye_schemes(&mut tx, id).await?;
        let inscriptions = sqlx::query_as::<_, (u32, u32, Option<u32>)>(
            "SELECT inscription_id, level, weapon_instance_id
             FROM player_weapon_inscriptions WHERE player_id = ? ORDER BY inscription_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?
        .into_iter()
        .map(|(inscription_id, level, weapon_instance_id)| {
            lh_application::state::WeaponInscription {
                inscription_id,
                level,
                weapon_instance_id,
            }
        })
        .collect();
        let temp_pack = crate::economy::load_temp_pack_with_conn(&mut tx, id).await?;
        let pets = crate::companions::list_all_pets_conn(&mut tx, id).await?;
        let (active_pet_instance_id, active_pet) =
            crate::companions::load_active_pet_conn(&mut *tx, id).await?;
        let placed_characters: Vec<u32> = sqlx::query_scalar(
            "SELECT character_id FROM garden_character_seats WHERE player_id = ? ORDER BY character_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let furniture_in_use: Vec<(u32, i64)> = sqlx::query_as(
            "SELECT item_id, count(*) FROM (
                 SELECT furniture_item_id AS item_id FROM garden_placed_furniture WHERE player_id = ?1
                 UNION ALL
                 SELECT item_id FROM player_handing_furniture WHERE player_id = ?1 AND debited = 1
             ) GROUP BY item_id",
        )
        .bind(id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?;
        let treasure_maps = crate::item_ops::load_treasure_maps(&mut tx, id).await?;
        let onboarding_origin: Option<String> =
            sqlx::query_scalar("SELECT origin FROM player_onboarding WHERE player_id = ?")
                .bind(id.0)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
        tx.commit().await.map_err(backend)?;
        Ok(MainDataExtras {
            quests,
            rewarded_stories,
            unlocked_actions,
            chat_emotions,
            reward_levels,
            unsaved_dye,
            total_guarantee_dye_num,
            month_card_overdue_time,
            month_card_reward_days,
            daily_task,
            avatar_frame: avatar_frame.unwrap_or(0),
            pendant: pendant.unwrap_or(0),
            character_achieve_claims,
            fashion_dye_schemes,
            inscriptions,
            temp_pack,
            active_pet_instance_id,
            active_pet,
            pets,
            placed_characters,
            furniture_in_use: furniture_in_use.into_iter().collect(),
            onboarding_origin,
            treasure_maps,
        })
    }

    pub async fn fashion_dye_schemes(
        &self,
        id: PlayerId,
    ) -> Result<lh_application::state::FashionDyeSchemes, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        load_fashion_dye_schemes(&mut conn, id).await
    }
}

async fn load_fashion_dye_schemes(
    conn: &mut SqliteConnection,
    id: PlayerId,
) -> Result<lh_application::state::FashionDyeSchemes, StoreError> {
    use lh_application::handlers::fashion_and_appearance::FashionDyeSchemeRow;
    let rows = sqlx::query(
        "SELECT outfit_id, scheme_index, is_unlocked, colors_json
         FROM player_fashion_dye_schemes WHERE player_id = ?1
         UNION ALL
         SELECT f.fashion_id, 0, 1, '[]'
         FROM player_owned_fashions f
         WHERE f.player_id = ?1 AND NOT EXISTS (
             SELECT 1 FROM player_fashion_dye_schemes s
             WHERE s.player_id = f.player_id AND s.outfit_id = f.fashion_id AND s.scheme_index = 0
         )
         ORDER BY outfit_id, scheme_index",
    )
    .bind(id.0)
    .fetch_all(conn)
    .await
    .map_err(backend)?;
    let mut schemes = lh_application::state::FashionDyeSchemes::new();
    for row in rows {
        schemes
            .entry(col(&row, "outfit_id")?)
            .or_default()
            .push(FashionDyeSchemeRow {
                scheme_index: col(&row, "scheme_index")?,
                is_unlocked: col(&row, "is_unlocked")?,
                colors: json(&row, "colors_json")?,
            });
    }
    Ok(schemes)
}

async fn player(conn: &mut SqliteConnection, id: PlayerId) -> Result<Player, StoreError> {
    let row = sqlx::query(
        "SELECT p.*, COALESCE(p.nickname, p.player_name) AS display_name, a.account_type, p.world_level_wire + 1 AS current_display,
         p.max_unlocked_world_level_wire + 1 AS unlocked_display
         FROM players p JOIN accounts a ON a.player_id = p.player_id WHERE p.player_id = ?",
    )
    .bind(id.0)
    .fetch_optional(conn)
    .await
    .map_err(backend)?
    .ok_or(StoreError::MissingPlayer)?;
    let world = WorldProgress::new(
        WorldLevelDb::try_from(col::<u32>(&row, "current_display")?).map_err(backend)?,
        WorldLevelDb::try_from(col::<u32>(&row, "unlocked_display")?).map_err(backend)?,
    )
    .map_err(backend)?;
    Ok(Player {
        id,
        world,
        label: PlayerLabel(col(&row, "player_label")?),
        name: col(&row, "display_name")?,
        account_type: col(&row, "account_type")?,
        scene: col(&row, "scene_id")?,
        channel_id: col(&row, "channel_id")?,
        channel_label: col(&row, "channel_label")?,
        level: col(&row, "level")?,
        exp: col(&row, "exp")?,
        sex: col(&row, "sex")?,
        sign: col(&row, "sign")?,
        head_id: col(&row, "head_id")?,
        phone_background_id: col(&row, "phone_background_id")?,
        phone_case_id: col(&row, "phone_case_id")?,
        birthday: col(&row, "birthday")?,
        is_hide_birthday: col(&row, "is_hide_birthday")?,
        hide_value: HideFlags::from_bits(col(&row, "hide_value")?),
        tags: PlayerTags::from_bits(col(&row, "tags")?),
        create_time_epoch: col(&row, "create_time_epoch")?,
    })
}

async fn characters(
    conn: &mut SqliteConnection,
    id: PlayerId,
) -> Result<Vec<Character>, StoreError> {
    let character_ids: Vec<u32> = sqlx::query_scalar(
        "SELECT character_id FROM player_characters WHERE player_id = ? ORDER BY character_id",
    )
    .bind(id.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let mut result = Vec::with_capacity(character_ids.len());
    for character_id in character_ids {
        if let Some(character) = load_one_character(&mut *conn, id, character_id).await? {
            result.push(character);
        }
    }
    Ok(result)
}

pub(crate) async fn load_one_character(
    conn: &mut SqliteConnection,
    id: PlayerId,
    character_id: u32,
) -> Result<Option<Character>, StoreError> {
    let row =
        sqlx::query("SELECT * FROM player_characters WHERE player_id = ? AND character_id = ?")
            .bind(id.0)
            .bind(character_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(backend)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let select = |sql| sqlx::query(sql).bind(id.0).bind(character_id);
    let outfits = select("SELECT * FROM character_outfit_presets WHERE player_id = ? AND character_id = ? ORDER BY preset_index")
        .fetch_all(&mut *conn).await.map_err(backend)?.into_iter().map(outfit).collect::<Result<_, _>>()?;
    let equipment = select("SELECT * FROM character_equipment_presets WHERE player_id = ? AND character_id = ? ORDER BY preset_index")
        .fetch_all(&mut *conn).await.map_err(backend)?.into_iter().map(|row| {
            Ok(Equipment { preset_index: col(&row, "preset_index")?, weapon_instance_id: col(&row, "weapon_instance_id")?,
                armor_instance_ids: json(&row, "armor_instance_ids_json")?, poster_instance_ids: json(&row, "poster_instance_ids_json")? })
        }).collect::<Result<_, StoreError>>()?;
    let appearance =
        select("SELECT * FROM character_appearances WHERE player_id = ? AND character_id = ?")
            .fetch_optional(&mut *conn)
            .await
            .map_err(backend)?
            .map(appearance)
            .transpose()?;
    let skills = select("SELECT skill_id, level FROM character_skills WHERE player_id = ? AND character_id = ? ORDER BY skill_id")
        .fetch_all(&mut *conn).await.map_err(backend)?.into_iter().map(|row| {
            Ok(Skill { skill_id: col(&row, "skill_id")?, level: col(&row, "level")? })
        }).collect::<Result<_, StoreError>>()?;
    Ok(Some(Character {
        character_id,
        outfits,
        equipment,
        appearance,
        skills,
        level: col(&row, "level")?,
        max_level: col(&row, "max_level")?,
        exp: col(&row, "exp")?,
        star: col(&row, "star")?,
        in_use_equipment_preset_idx: col(&row, "in_use_equipment_preset_idx")?,
        in_use_outfit_preset_idx: col(&row, "in_use_outfit_preset_idx")?,
        gather_weapon: col(&row, "gather_weapon")?,
        mp_game_weapon: col(&row, "mp_game_weapon")?,
        is_unlock_payment: col(&row, "is_unlock_payment")?,
    }))
}

pub(crate) async fn read_garden(
    conn: &mut SqliteConnection,
    id: PlayerId,
) -> Result<Option<Garden>, StoreError> {
    let row = sqlx::query("SELECT * FROM player_gardens WHERE player_id = ?")
        .bind(id.0)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
    let Some(row) = row else { return Ok(None) };
    let furniture = sqlx::query(
        "SELECT * FROM garden_placed_furniture WHERE player_id = ? ORDER BY furniture_instance_id",
    )
    .bind(id.0)
    .fetch_all(conn)
    .await
    .map_err(backend)?
    .into_iter()
    .map(|r| {
        Placement::new(
            FurnitureInstanceId(col(&r, "furniture_instance_id")?),
            ItemTemplateId(col(&r, "furniture_item_id")?),
            [col(&r, "pos_x")?, col(&r, "pos_y")?, col(&r, "pos_z")?],
            [col(&r, "rot_x")?, col(&r, "rot_y")?, col(&r, "rot_z")?],
            col(&r, "layer_num")?,
        )
        .map_err(backend)
    })
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Garden {
        name: col(&row, "garden_name")?,
        furniture,
        is_open: col(&row, "is_open")?,
        like_num: col(&row, "like_num")?,
        access_num: col(&row, "access_num")?,
        furniture_num: col(&row, "furniture_num")?,
        furniture_limit_num: col(&row, "furniture_limit_num")?,
        password_expire_time: col(&row, "password_expire_time")?,
    }))
}

async fn require_character(
    conn: &mut SqliteConnection,
    player: PlayerId,
    character: u32,
) -> Result<(), StoreError> {
    sqlx::query_scalar::<_, u32>(
        "SELECT character_id FROM player_characters WHERE player_id = ? AND character_id = ?",
    )
    .bind(player.0)
    .bind(character)
    .fetch_optional(conn)
    .await
    .map_err(backend)?
    .ok_or(StoreError::MissingConfig)?;
    Ok(())
}

impl StateRepository for SqliteRepository {
    async fn nickname(&mut self, player: PlayerId) -> Result<Option<String>, StoreError> {
        // A new account starts with the name of its profile, and the game still asks for one.
        sqlx::query_scalar(
            "SELECT COALESCE(nickname, CASE WHEN EXISTS (
                 SELECT 1 FROM player_onboarding o
                 WHERE o.player_id = p.player_id AND o.origin = 'new_day0'
             ) THEN NULL ELSE player_name END)
             FROM players p WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?
        .ok_or(StoreError::MissingPlayer)
    }

    async fn mutate_state(
        &mut self,
        id: PlayerId,
        change: StateChange,
    ) -> Result<StateEffect, ServiceError> {
        let conn = &mut *self.0;
        match change {
            StateChange::Cosmetic(kind, value) => {
                let sql = match kind {
                    Cosmetic::Head => {
                        "UPDATE players SET head_id = ?, revision = revision + 1 WHERE player_id = ?"
                    }
                    Cosmetic::PhoneBackground => {
                        "UPDATE players SET phone_background_id = ?, revision = revision + 1 WHERE player_id = ?"
                    }
                    Cosmetic::PhoneCase => {
                        "UPDATE players SET phone_case_id = ?, revision = revision + 1 WHERE player_id = ?"
                    }
                };
                let result = sqlx::query(sql)
                    .bind(value)
                    .bind(id.0)
                    .execute(conn)
                    .await
                    .map_err(backend)?;
                if result.rows_affected() != 1 {
                    return Err(StoreError::MissingPlayer.into());
                }
                Ok(StateEffect::Updated)
            }
            StateChange::World {
                requested,
                unlock,
                required_achieves,
                required_flags,
            } => {
                let current = player(conn, id).await?;
                let mut world = current.world;
                let selected = if unlock {
                    let mut eligible = !required_achieves.is_empty() || !required_flags.is_empty();
                    if eligible {
                        for achieve_id in required_achieves {
                            let done: bool = sqlx::query_scalar(
                                "SELECT EXISTS (SELECT 1 FROM player_achievements WHERE player_id = ? AND achieve_id = ? AND finished = TRUE)",
                            )
                            .bind(id.0)
                            .bind(achieve_id)
                            .fetch_one(&mut *conn)
                            .await
                            .map_err(backend)?;
                            if !done {
                                eligible = false;
                                break;
                            }
                        }
                    }
                    if eligible {
                        for flag_id in required_flags {
                            let done: bool = sqlx::query_scalar(
                                "SELECT EXISTS (SELECT 1 FROM player_manual_flags WHERE player_id = ? AND flag_id = ?)",
                            )
                            .bind(id.0)
                            .bind(flag_id)
                            .fetch_one(&mut *conn)
                            .await
                            .map_err(backend)?;
                            if !done {
                                eligible = false;
                                break;
                            }
                        }
                    }
                    world.unlock(requested, eligible)?
                } else {
                    world.change(requested)?
                };
                sqlx::query("UPDATE players SET world_level_wire = ?, max_unlocked_world_level_wire = ?, revision = revision + 1 WHERE player_id = ?")
                    .bind(WorldLevelWire::from(world.current).get()).bind(WorldLevelWire::from(world.unlocked).get())
                    .bind(id.0).execute(conn).await.map_err(backend)?;
                Ok(StateEffect::World(selected))
            }
            StateChange::Rename { nickname, birthday } => {
                sqlx::query_scalar::<_, u32>(
                    "UPDATE players SET nickname = ?, birthday = COALESCE(?, birthday),
                    revision = revision + 1 WHERE player_id = ? RETURNING player_id",
                )
                .bind(nickname)
                .bind(birthday.as_ref().map(lh_domain::Birthday::as_str))
                .bind(id.0)
                .fetch_optional(conn)
                .await
                .map_err(backend)?
                .ok_or(StoreError::MissingPlayer)?;
                Ok(StateEffect::Updated)
            }
            StateChange::ToggleHide(flag) => {
                let flags = player(conn, id).await?.hide_value.toggle(flag)?;
                sqlx::query("UPDATE players SET hide_value = ?, revision = revision + 1 WHERE player_id = ?")
                    .bind(flags.bits()).bind(id.0).execute(conn).await.map_err(backend)?;
                Ok(StateEffect::Hide(flags))
            }
            StateChange::ToggleBirthdayVisibility => {
                sqlx::query_scalar::<_, u32>(
                    "UPDATE players SET is_hide_birthday = NOT is_hide_birthday,
                    revision = revision + 1 WHERE player_id = ? RETURNING player_id",
                )
                .bind(id.0)
                .fetch_optional(conn)
                .await
                .map_err(backend)?
                .ok_or(StoreError::MissingPlayer)?;
                Ok(StateEffect::Updated)
            }
            StateChange::Outfit {
                character_id,
                outfit,
            } => {
                require_character(conn, id, character_id).await?;
                save_outfit(conn, id, character_id, &outfit).await?;
                Ok(StateEffect::Updated)
            }
            StateChange::SwitchOutfit {
                character_id,
                preset_index,
            } => {
                let changed = sqlx::query("UPDATE player_characters SET in_use_outfit_preset_idx = ?
                    WHERE player_id = ? AND character_id = ?
                    AND EXISTS (SELECT 1 FROM character_outfit_presets o
                        WHERE o.player_id = player_characters.player_id AND o.character_id = player_characters.character_id AND o.preset_index = ?)")
                    .bind(preset_index).bind(id.0).bind(character_id).bind(preset_index)
                    .execute(conn).await.map_err(backend)?;
                if changed.rows_affected() != 1 {
                    return Err(StoreError::MissingConfig.into());
                }
                Ok(StateEffect::Updated)
            }
            StateChange::HideOutfit {
                character_id,
                visibility,
            } => {
                let changed = sqlx::query("UPDATE character_outfit_presets SET hide_orn = ?, hide_braid = ?
                    WHERE player_id = ? AND character_id = ? AND preset_index =
                    (SELECT in_use_outfit_preset_idx FROM player_characters WHERE player_id = ? AND character_id = ?)")
                    .bind(visibility.hide_orn).bind(visibility.hide_braid).bind(id.0).bind(character_id)
                    .bind(id.0).bind(character_id).execute(conn).await.map_err(backend)?;
                if changed.rows_affected() != 1 {
                    return Err(StoreError::MissingConfig.into());
                }
                Ok(StateEffect::Updated)
            }
            StateChange::Appearance {
                character_id,
                appearance,
                ownership,
            } => {
                require_character(conn, id, character_id).await?;
                for item in ownership {
                    use lh_application::state::AppearanceOwnership::*;
                    let owned = match item {
                        Stackable(item_id) => sqlx::query_scalar::<_,bool>("SELECT EXISTS (
                            SELECT 1 FROM player_items_stackable WHERE player_id = ? AND item_id = ? AND count > 0)")
                            .bind(id.0).bind(item_id).fetch_one(&mut *conn).await.map_err(backend)?,
                        Instanced {instance_id,templates} => sqlx::query_scalar::<_, u32>(
                            "SELECT config_id FROM player_items_instanced WHERE player_id = ? AND instance_id = ?
                            AND lower(gear_category) = 'weapon'
                            AND (equipped_character_id IS NULL OR equipped_character_id = ?)")
                            .bind(id.0).bind(instance_id).bind(character_id).fetch_optional(&mut *conn)
                            .await.map_err(backend)?.is_some_and(|config| templates.contains(&config)),
                    };
                    if !owned {
                        return Err(lh_domain::DomainError::AppearanceIneligible.into());
                    }
                }
                let (mut badge_changed, mut umbrella_changed) = (false, false);
                let saved = if appearance.has_mutations() {
                    let mut current = sqlx::query("SELECT * FROM character_appearances WHERE player_id = ? AND character_id = ?")
                        .bind(id.0).bind(character_id).fetch_optional(&mut *conn).await.map_err(backend)?
                        .map(self::appearance).transpose()?.unwrap_or_default();
                    let (badge, umbrella) = (current.badge, current.umbrella_id);
                    let echo = current.apply_delta_or_clear(&appearance);
                    badge_changed = current.badge != badge;
                    umbrella_changed = current.umbrella_id != umbrella;
                    save_appearance(conn, id, character_id, &current).await?;
                    echo
                } else {
                    appearance
                };
                Ok(StateEffect::Appearance {
                    saved,
                    badge_changed,
                    umbrella_changed,
                })
            }
        }
    }
}

pub(crate) async fn save_outfit(
    conn: &mut SqliteConnection,
    player: PlayerId,
    character: u32,
    value: &Outfit,
) -> Result<(), StoreError> {
    sqlx::query("INSERT INTO character_outfit_presets (
         player_id, character_id, preset_index, hide_orn, hide_braid, hat, hat_dye, hair, hair_dye, 
         clothes, clothes_dye, ornament, ornament_dye, pend_top, pend_top_dye, pend_chest, 
         pend_chest_dye, pend_pelvis, pend_pelvis_dye, pend_up_face, pend_up_face_dye, pend_down_face, 
         pend_down_face_dye, pend_left_hand, pend_left_hand_dye, pend_right_hand, pend_right_hand_dye, 
         pend_left_foot, pend_left_foot_dye, pend_right_foot, pend_right_foot_dye)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (player_id, character_id, preset_index) DO UPDATE SET
         hide_orn = excluded.hide_orn, hide_braid = excluded.hide_braid, hat = excluded.hat, 
         hat_dye = excluded.hat_dye, hair = excluded.hair, hair_dye = excluded.hair_dye, 
         clothes = excluded.clothes, clothes_dye = excluded.clothes_dye, ornament = excluded.ornament, 
         ornament_dye = excluded.ornament_dye, pend_top = excluded.pend_top, 
         pend_top_dye = excluded.pend_top_dye, pend_chest = excluded.pend_chest, 
         pend_chest_dye = excluded.pend_chest_dye, pend_pelvis = excluded.pend_pelvis, 
         pend_pelvis_dye = excluded.pend_pelvis_dye, pend_up_face = excluded.pend_up_face, 
         pend_up_face_dye = excluded.pend_up_face_dye, pend_down_face = excluded.pend_down_face, 
         pend_down_face_dye = excluded.pend_down_face_dye, pend_left_hand = excluded.pend_left_hand, 
         pend_left_hand_dye = excluded.pend_left_hand_dye, pend_right_hand = excluded.pend_right_hand, 
         pend_right_hand_dye = excluded.pend_right_hand_dye, pend_left_foot = excluded.pend_left_foot, 
         pend_left_foot_dye = excluded.pend_left_foot_dye, pend_right_foot = excluded.pend_right_foot, 
         pend_right_foot_dye = excluded.pend_right_foot_dye")
        .bind(player.0).bind(character)
        .bind(value.preset_index)
        .bind(value.visibility.hide_orn)
        .bind(value.visibility.hide_braid)
        .bind(value.hat)
        .bind(value.hat_dye)
        .bind(value.hair)
        .bind(value.hair_dye)
        .bind(value.clothes)
        .bind(value.clothes_dye)
        .bind(value.ornament)
        .bind(value.ornament_dye)
        .bind(value.pend_top)
        .bind(value.pend_top_dye)
        .bind(value.pend_chest)
        .bind(value.pend_chest_dye)
        .bind(value.pend_pelvis)
        .bind(value.pend_pelvis_dye)
        .bind(value.pend_up_face)
        .bind(value.pend_up_face_dye)
        .bind(value.pend_down_face)
        .bind(value.pend_down_face_dye)
        .bind(value.pend_left_hand)
        .bind(value.pend_left_hand_dye)
        .bind(value.pend_right_hand)
        .bind(value.pend_right_hand_dye)
        .bind(value.pend_left_foot)
        .bind(value.pend_left_foot_dye)
        .bind(value.pend_right_foot)
        .bind(value.pend_right_foot_dye)
        .execute(conn).await.map_err(backend)?;
    Ok(())
}

fn outfit(row: SqliteRow) -> Result<Outfit, StoreError> {
    Ok(Outfit {
        visibility: OutfitVisibility {
            hide_orn: col(&row, "hide_orn")?,
            hide_braid: col(&row, "hide_braid")?,
        },
        preset_index: col(&row, "preset_index")?,
        hat: col(&row, "hat")?,
        hat_dye: col(&row, "hat_dye")?,
        hair: col(&row, "hair")?,
        hair_dye: col(&row, "hair_dye")?,
        clothes: col(&row, "clothes")?,
        clothes_dye: col(&row, "clothes_dye")?,
        ornament: col(&row, "ornament")?,
        ornament_dye: col(&row, "ornament_dye")?,
        pend_top: col(&row, "pend_top")?,
        pend_top_dye: col(&row, "pend_top_dye")?,
        pend_chest: col(&row, "pend_chest")?,
        pend_chest_dye: col(&row, "pend_chest_dye")?,
        pend_pelvis: col(&row, "pend_pelvis")?,
        pend_pelvis_dye: col(&row, "pend_pelvis_dye")?,
        pend_up_face: col(&row, "pend_up_face")?,
        pend_up_face_dye: col(&row, "pend_up_face_dye")?,
        pend_down_face: col(&row, "pend_down_face")?,
        pend_down_face_dye: col(&row, "pend_down_face_dye")?,
        pend_left_hand: col(&row, "pend_left_hand")?,
        pend_left_hand_dye: col(&row, "pend_left_hand_dye")?,
        pend_right_hand: col(&row, "pend_right_hand")?,
        pend_right_hand_dye: col(&row, "pend_right_hand_dye")?,
        pend_left_foot: col(&row, "pend_left_foot")?,
        pend_left_foot_dye: col(&row, "pend_left_foot_dye")?,
        pend_right_foot: col(&row, "pend_right_foot")?,
        pend_right_foot_dye: col(&row, "pend_right_foot_dye")?,
    })
}

pub(crate) async fn save_appearance(
    conn: &mut SqliteConnection,
    player: PlayerId,
    character: u32,
    value: &Appearance,
) -> Result<Appearance, StoreError> {
    let row = sqlx::query("INSERT INTO character_appearances (
         player_id, character_id, badge, umbrella_id, insect_net_instance_id, logging_axe_instance_id, 
         water_bottle_instance_id, mining_hammer_instance_id, collection_gloves_instance_id, 
         fishing_rod_instance_id, vehicle_instance_id, shovel_instance_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (player_id, character_id) DO UPDATE SET
         badge = excluded.badge, umbrella_id = excluded.umbrella_id, 
         insect_net_instance_id = excluded.insect_net_instance_id, 
         logging_axe_instance_id = excluded.logging_axe_instance_id, 
         water_bottle_instance_id = excluded.water_bottle_instance_id, 
         mining_hammer_instance_id = excluded.mining_hammer_instance_id, 
         collection_gloves_instance_id = excluded.collection_gloves_instance_id, 
         fishing_rod_instance_id = excluded.fishing_rod_instance_id, 
         vehicle_instance_id = excluded.vehicle_instance_id, 
         shovel_instance_id = excluded.shovel_instance_id RETURNING *")
        .bind(player.0).bind(character)
        .bind(value.badge)
        .bind(value.umbrella_id)
        .bind((value.insect_net_instance_id != 0).then_some(value.insect_net_instance_id))
        .bind((value.logging_axe_instance_id != 0).then_some(value.logging_axe_instance_id))
        .bind((value.water_bottle_instance_id != 0).then_some(value.water_bottle_instance_id))
        .bind((value.mining_hammer_instance_id != 0).then_some(value.mining_hammer_instance_id))
        .bind((value.collection_gloves_instance_id != 0).then_some(value.collection_gloves_instance_id))
        .bind((value.fishing_rod_instance_id != 0).then_some(value.fishing_rod_instance_id))
        .bind((value.vehicle_instance_id != 0).then_some(value.vehicle_instance_id))
        .bind((value.shovel_instance_id != 0).then_some(value.shovel_instance_id))
        .fetch_one(conn).await.map_err(backend)?;
    appearance(row)
}

fn appearance(row: SqliteRow) -> Result<Appearance, StoreError> {
    Ok(Appearance {
        badge: col(&row, "badge")?,
        umbrella_id: col(&row, "umbrella_id")?,
        insect_net_instance_id: col::<Option<u32>>(&row, "insect_net_instance_id")?
            .unwrap_or_default(),
        logging_axe_instance_id: col::<Option<u32>>(&row, "logging_axe_instance_id")?
            .unwrap_or_default(),
        water_bottle_instance_id: col::<Option<u32>>(&row, "water_bottle_instance_id")?
            .unwrap_or_default(),
        mining_hammer_instance_id: col::<Option<u32>>(&row, "mining_hammer_instance_id")?
            .unwrap_or_default(),
        collection_gloves_instance_id: col::<Option<u32>>(&row, "collection_gloves_instance_id")?
            .unwrap_or_default(),
        fishing_rod_instance_id: col::<Option<u32>>(&row, "fishing_rod_instance_id")?
            .unwrap_or_default(),
        vehicle_instance_id: col::<Option<u32>>(&row, "vehicle_instance_id")?.unwrap_or_default(),
        shovel_instance_id: col::<Option<u32>>(&row, "shovel_instance_id")?.unwrap_or_default(),
    })
}
