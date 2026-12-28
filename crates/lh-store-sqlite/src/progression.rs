use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    handlers::progression::{
        AchieveRow, CharacterGrowth, DailyTaskState, EventSlotRow, GrowthCount, ProgressionReader,
        ProgressionRepository, QuestRow,
    },
    ports::StoreError,
};
use lh_types::PlayerId;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn quest_row(r: &sqlx::sqlite::SqliteRow) -> Result<QuestRow, StoreError> {
    Ok(QuestRow {
        quest_id: col(r, "quest_id")?,
        quest_type: col(r, "quest_type")?,
        status: col(r, "status")?,
        complete_count: col(r, "complete_count")?,
        bonus_times: col(r, "bonus_times")?,
        activity_id: col(r, "activity_id")?,
        conditions: json(r, "conditions_json")?,
    })
}

impl ProgressionReader for SqliteStore {
    async fn rewarded_achieve_groups(&self, player: PlayerId) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT group_id FROM player_achievement_groups WHERE player_id = ? AND rewarded = TRUE ORDER BY group_id",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }
}

pub(crate) async fn upsert_quest_with_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
    quest: &QuestRow,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO player_quests (player_id, quest_id, quest_type, status, complete_count, bonus_times, activity_id, conditions_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (player_id, quest_id) DO UPDATE SET
            quest_type = excluded.quest_type,
            status = excluded.status,
            complete_count = excluded.complete_count,
            bonus_times = excluded.bonus_times,
            activity_id = excluded.activity_id,
            conditions_json = excluded.conditions_json",
    )
    .bind(player.0)
    .bind(quest.quest_id)
    .bind(quest.quest_type)
    .bind(quest.status)
    .bind(quest.complete_count)
    .bind(quest.bonus_times)
    .bind(quest.activity_id)
    .bind(serde_json::to_string(&quest.conditions).map_err(backend)?)
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}

impl ProgressionRepository for SqliteRepository {
    async fn is_level_reward_claimed(
        &mut self,
        player: PlayerId,
        level: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_level_rewards WHERE player_id = ? AND level = ?)",
        )
        .bind(player.0)
        .bind(level)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn mark_level_reward_claimed(
        &mut self,
        player: PlayerId,
        level: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_level_rewards (player_id, level) VALUES (?, ?)")
            .bind(player.0)
            .bind(level)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn record_tutorial(
        &mut self,
        player: PlayerId,
        tutorial_id: u32,
        tutorial_name: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_tutorials (player_id, tutorial_id, tutorial_name) VALUES (?, ?, ?)
             ON CONFLICT (player_id, tutorial_id) DO UPDATE SET tutorial_name = excluded.tutorial_name",
        )
        .bind(player.0)
        .bind(tutorial_id)
        .bind(tutorial_name)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn event_history(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<(u32, i32, u32, u32)>, StoreError> {
        // Imported captures store quest_type=0. Classify using Quest.json.
        sqlx::query_as("SELECT quest_id, status, complete_count, bonus_times FROM player_quests WHERE player_id = ?")
            .bind(player.0).fetch_all(&mut *self.0).await.map_err(backend)
    }

    async fn list_event_slots(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<EventSlotRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT scope, slot, generation, quest_id, period
             FROM event_slots WHERE player_id = ? ORDER BY scope, slot",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(EventSlotRow {
                    scope: col(&r, "scope")?,
                    slot: col(&r, "slot")?,
                    generation: col::<i64>(&r, "generation")?.max(1) as u64,
                    quest_id: col(&r, "quest_id")?,
                    period: col(&r, "period")?,
                })
            })
            .collect()
    }

    async fn upsert_event_slot(
        &mut self,
        player: PlayerId,
        slot: &EventSlotRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO event_slots (player_id, scope, slot, generation, quest_id, period)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, scope, slot) DO UPDATE SET
                generation = excluded.generation,
                quest_id = excluded.quest_id,
                period = excluded.period",
        )
        .bind(player.0)
        .bind(slot.scope)
        .bind(slot.slot)
        .bind(i64::try_from(slot.generation).unwrap_or(i64::MAX))
        .bind(slot.quest_id)
        .bind(slot.period)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn delete_event_slot(
        &mut self,
        player: PlayerId,
        scope: u32,
        slot: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM event_slots WHERE player_id = ? AND scope = ? AND slot = ?")
            .bind(player.0)
            .bind(scope)
            .bind(slot)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn rearm_event_battle(
        &mut self,
        player: PlayerId,
        battle: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_flags SET state = ? WHERE player_id = ? AND battle_id = ? AND state = ?",
        )
        .bind(lh_domain::combat::BATTLE_STATE_RESET)
        .bind(player.0)
        .bind(battle)
        .bind(lh_domain::combat::BATTLE_STATE_FINISH)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn progress_quests(&mut self, player: PlayerId) -> Result<Vec<QuestRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_quests WHERE player_id=? AND status=1 ORDER BY quest_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.iter().map(quest_row).collect()
    }

    async fn mark_progress_action(
        &mut self,
        player: PlayerId,
        key: &str,
    ) -> Result<bool, StoreError> {
        let row =
            sqlx::query("INSERT INTO player_progress_actions VALUES(?,?) ON CONFLICT DO NOTHING")
                .bind(player.0)
                .bind(key)
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(row.rows_affected() == 1)
    }

    async fn bp_progress(
        &mut self,
        player: PlayerId,
        scope: lh_application::progress_engine::PassScope,
        achieve: u32,
    ) -> Result<u64, StoreError> {
        let count: Option<i64> = sqlx::query_scalar(
            "SELECT count FROM player_bp_progress WHERE player_id=? AND pass_id=? AND activity_id=? AND achieve_id=? AND period_key=?")
            .bind(player.0).bind(scope.pass).bind(scope.activity).bind(achieve).bind(scope.key)
            .fetch_optional(&mut *self.0).await.map_err(backend)?;
        Ok(count.unwrap_or(0).max(0) as u64)
    }

    async fn add_bp_progress(
        &mut self,
        player: PlayerId,
        scope: lh_application::progress_engine::PassScope,
        achieve: u32,
        count: u64,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_bp_progress VALUES(?,?,?,?,?,?) ON CONFLICT DO UPDATE SET count=count+excluded.count")
            .bind(player.0).bind(scope.pass).bind(scope.activity).bind(achieve).bind(scope.key)
            .bind(i64::try_from(count).map_err(backend)?).execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn mark_bp_claim(
        &mut self,
        player: PlayerId,
        scope: lh_application::progress_engine::PassScope,
        achieve: u32,
    ) -> Result<bool, StoreError> {
        let row = sqlx::query(
            "INSERT INTO player_bp_quest_claims VALUES(?,?,?,?,?) ON CONFLICT DO NOTHING",
        )
        .bind(player.0)
        .bind(scope.pass)
        .bind(scope.activity)
        .bind(achieve)
        .bind(scope.key)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(row.rows_affected() == 1)
    }

    async fn load_bp_selector_tx(
        &mut self,
        player: PlayerId,
    ) -> Result<lh_application::handlers::events_and_activities::BattlePassSelectorRow, StoreError>
    {
        crate::activities::load_bp_selector_conn(&mut self.0, player).await
    }

    async fn login_days(
        &mut self,
        player: PlayerId,
        start: i64,
        end: i64,
    ) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_login_days WHERE player_id=? AND day BETWEEN ? AND ?",
        )
        .bind(player.0)
        .bind(start)
        .bind(end)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count as u64)
    }

    async fn record_login_day_tx(&mut self, player: PlayerId, day: i64) -> Result<(), StoreError> {
        sqlx::query("INSERT OR IGNORE INTO player_login_days (player_id, day) VALUES (?, ?)")
            .bind(player.0)
            .bind(day)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn activity_achieve_claimed_at(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        achieve_id: u32,
    ) -> Result<Vec<(String, i64)>, StoreError> {
        let quest_key = format!("quest:{achieve_id}");
        let regular_like = format!("regular:%:{achieve_id}");
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT sub_key, updated_at FROM player_activities
             WHERE player_id = ?1 AND activity_id = ?2 AND claimed = TRUE
               AND (sub_key = ?3 OR sub_key LIKE ?4)",
        )
        .bind(player.0)
        .bind(activity_id)
        .bind(&quest_key)
        .bind(&regular_like)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows
            .into_iter()
            .filter(|(k, _)| {
                k == &quest_key
                    || k.strip_prefix("regular:")
                        .and_then(|rest| rest.split_once(':'))
                        .is_some_and(|(pt, aid)| {
                            pt.parse::<u32>().is_ok() && aid.parse::<u32>() == Ok(achieve_id)
                        })
            })
            .collect())
    }

    async fn count_characters_at_least(
        &mut self,
        player: PlayerId,
        min_level: u32,
        min_star: u32,
    ) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_characters WHERE player_id = ? AND level >= ? AND star >= ?",
        )
        .bind(player.0)
        .bind(min_level)
        .bind(min_star)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count as u64)
    }

    async fn collected_item_ids(&mut self, player: PlayerId) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT item_id FROM player_collected_items WHERE player_id = ?1
             UNION SELECT item_id FROM player_collections WHERE player_id = ?1",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids
            .into_iter()
            .filter_map(|id| u32::try_from(id).ok())
            .collect())
    }

    async fn collected_item_ids_of_type(
        &mut self,
        player: PlayerId,
        collection_type: u32,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT item_id FROM player_collections WHERE player_id = ?1 AND collection_type = ?2",
        )
        .bind(player.0)
        .bind(collection_type)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids
            .into_iter()
            .filter_map(|id| u32::try_from(id).ok())
            .collect())
    }

    async fn completed_scenic_ids(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT battle_id FROM player_flags
             WHERE player_id = ? AND mission_type = 1 AND (state = 1 OR finish_times > 0)",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids
            .into_iter()
            .filter_map(|id| u32::try_from(id).ok())
            .collect())
    }

    async fn completed_challenge_ids(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT entry_id FROM player_riddles_and_challenges
             WHERE player_id = ? AND kind = 'challenge'
               AND (state = 1 OR star > 0 OR best_time_ms IS NOT NULL OR is_win = TRUE)",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids
            .into_iter()
            .filter_map(|id| u32::try_from(id).ok())
            .collect())
    }

    async fn completed_riddle_ids(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<i64> = sqlx::query_scalar(
            "SELECT entry_id FROM player_riddles_and_challenges
             WHERE player_id = ? AND kind = 'riddle' AND is_win = TRUE",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids
            .into_iter()
            .filter_map(|id| u32::try_from(id).ok())
            .collect())
    }

    async fn area_level_up_total(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(CASE WHEN level > 1 THEN level - 1 ELSE 0 END), 0)
             FROM player_areas WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(total.max(0) as u64)
    }

    async fn count_unlocked_areas(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_areas WHERE player_id = ? AND state = 1",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn count_opened_treasure_boxes(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_treasure_boxes WHERE player_id = ? AND opened = TRUE",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn ability_node_level_sum(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(level), 0) FROM player_ability_nodes WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(total.max(0) as u64)
    }

    async fn growth_count(
        &mut self,
        player: PlayerId,
        kind: GrowthCount,
    ) -> Result<u64, StoreError> {
        let query = match kind {
            GrowthCount::WeaponStrength => {
                "SELECT COALESCE(SUM(json_extract(main_stats_json, '$.strength_level')), 0)
                 FROM player_items_instanced WHERE player_id = ? AND lower(gear_category) = 'weapon'"
            }
            GrowthCount::ArmorStrength => {
                "SELECT COALESCE(SUM(json_extract(main_stats_json, '$.strength_level')), 0)
                 FROM player_items_instanced WHERE player_id = ? AND lower(gear_category) = 'armor'"
            }
            GrowthCount::RaisedPosters => {
                "SELECT COUNT(*) FROM player_items_instanced
                 WHERE player_id = ? AND lower(gear_category) = 'poster' AND rank > 1"
            }
            GrowthCount::PosterRewards => {
                "SELECT COUNT(*) FROM player_poster_illustration_claims WHERE player_id = ?"
            }
            GrowthCount::StarSymbols => {
                "SELECT COALESCE(SUM(json_array_length(active_box_ids_json)), 0)
                 FROM player_ability_badge_pages WHERE player_id = ?"
            }
            GrowthCount::LifeSkillLevels => {
                "SELECT COALESCE(SUM(level), 0) FROM player_life_skills WHERE player_id = ?"
            }
            GrowthCount::TeamMembers => {
                "SELECT COALESCE(MAX(json_array_length(character_ids_json)), 0)
                 FROM player_teams WHERE player_id = ? AND is_active = TRUE"
            }
        };
        let count: i64 = sqlx::query_scalar(query)
            .bind(player.0)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn imported_star_tree_counts(
        &mut self,
        player: PlayerId,
    ) -> Result<BTreeMap<u32, u64>, StoreError> {
        let rows: Vec<(u32, i64)> = sqlx::query_as(
            "SELECT json_extract(entry.value, '$.achieveId'), json_extract(entry.value, '$.count')
             FROM canonical_retained_sections s, json_each(s.body_json, '$.abilityBadgeAchieves') entry
             WHERE s.player_id = ? AND s.section = 'm1_boot_v1_2.ability_badges'",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows
            .into_iter()
            .map(|(id, count)| (id, u64::try_from(count).unwrap_or(0)))
            .collect())
    }

    async fn character_growth(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<CharacterGrowth>, StoreError> {
        let rows: Vec<(u32, u32, u32, u32)> = sqlx::query_as(
            "SELECT character_id, level, max_level, star FROM player_characters WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows
            .into_iter()
            .map(|(character_id, level, max_level, star)| CharacterGrowth {
                character_id,
                level,
                max_level,
                star,
            })
            .collect())
    }

    async fn active_team(&mut self, player: PlayerId) -> Result<Vec<u32>, StoreError> {
        let ids: Vec<u32> = sqlx::query_scalar(
            "SELECT member.value FROM player_teams t, json_each(t.character_ids_json) member
             WHERE t.player_id = ? AND t.is_active = TRUE ORDER BY t.team_index, member.key",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(ids.into_iter().filter(|&id| id != 0).collect())
    }

    async fn character_skill_levels(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<(u32, u32)>, StoreError> {
        sqlx::query_as("SELECT skill_id, level FROM character_skills WHERE player_id = ?")
            .bind(player.0)
            .fetch_all(&mut *self.0)
            .await
            .map_err(backend)
    }

    async fn count_gacha_records(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM player_gacha_records WHERE player_id = ?")
                .bind(player.0)
                .fetch_one(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn dungeon_finish_counts(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<(u32, u64)>, StoreError> {
        let rows: Vec<(i64, i64)> = sqlx::query_as(
            "SELECT dungeon_id, finish_times FROM player_dungeons
             WHERE player_id = ? AND finish_times > 0",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, n)| Some((u32::try_from(id).ok()?, n.max(0) as u64)))
            .collect())
    }

    async fn count_won_encounters(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_encounters WHERE player_id = ? AND state = 1",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn garden_furniture_count(&mut self, player: PlayerId) -> Result<u64, StoreError> {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM garden_placed_furniture WHERE player_id = ?")
                .bind(player.0)
                .fetch_one(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(count.max(0) as u64)
    }

    async fn get_quest(
        &mut self,
        player: PlayerId,
        quest_id: u32,
    ) -> Result<Option<QuestRow>, StoreError> {
        let row = sqlx::query("SELECT * FROM player_quests WHERE player_id = ? AND quest_id = ?")
            .bind(player.0)
            .bind(quest_id)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?;
        row.as_ref().map(quest_row).transpose()
    }

    async fn upsert_quest(&mut self, player: PlayerId, quest: &QuestRow) -> Result<(), StoreError> {
        upsert_quest_with_conn(&mut self.0, player, quest).await
    }

    async fn get_achieve(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<Option<AchieveRow>, StoreError> {
        let row =
            sqlx::query("SELECT * FROM player_achievements WHERE player_id = ? AND achieve_id = ?")
                .bind(player.0)
                .bind(achieve_id)
                .fetch_optional(&mut *self.0)
                .await
                .map_err(backend)?;
        row.map(|r| {
            Ok(AchieveRow {
                achieve_id: col(&r, "achieve_id")?,
                count: col::<i64>(&r, "count")?.max(0) as u64,
                finished: col(&r, "finished")?,
                finish_time: col(&r, "finish_time")?,
                rewarded: col(&r, "rewarded")?,
            })
        })
        .transpose()
    }

    async fn upsert_achieve(
        &mut self,
        player: PlayerId,
        achieve: &AchieveRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, achieve_id) DO UPDATE SET
                count = excluded.count,
                finished = excluded.finished,
                finish_time = excluded.finish_time,
                rewarded = excluded.rewarded",
        )
        .bind(player.0)
        .bind(achieve.achieve_id)
        .bind(i64::try_from(achieve.count).unwrap_or(i64::MAX))
        .bind(achieve.finished)
        .bind(achieve.finish_time)
        .bind(achieve.rewarded)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn mark_achieve_rewarded(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_achievements SET rewarded = TRUE WHERE player_id = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(achieve_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn is_achieve_claimed_anywhere(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM player_achievements WHERE player_id = ?1 AND achieve_id = ?2 AND rewarded = TRUE
            ) OR EXISTS (
                SELECT 1 FROM player_character_achieve_claims WHERE player_id = ?1 AND claim_kind = 'badge' AND claim_id = ?2
            ) OR EXISTS (
                SELECT 1 FROM player_ability_badge_achieves WHERE player_id = ?1 AND achieve_id = ?2 AND rewarded = TRUE
            )",
        )
        .bind(player.0)
        .bind(achieve_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn is_achieve_group_rewarded(
        &mut self,
        player: PlayerId,
        group_id: u32,
    ) -> Result<bool, StoreError> {
        let rewarded: Option<bool> = sqlx::query_scalar(
            "SELECT rewarded FROM player_achievement_groups WHERE player_id = ? AND group_id = ?",
        )
        .bind(player.0)
        .bind(group_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rewarded.unwrap_or(false))
    }

    async fn count_finished_achieves(
        &mut self,
        player: PlayerId,
        achieve_ids: &[u32],
    ) -> Result<usize, StoreError> {
        let mut count = 0_usize;
        for &id in achieve_ids {
            let done: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM player_achievements WHERE player_id = ? AND achieve_id = ? AND finished = TRUE)",
            )
            .bind(player.0)
            .bind(id)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
            if done {
                count += 1;
            }
        }
        Ok(count)
    }

    async fn mark_achieve_group_rewarded(
        &mut self,
        player: PlayerId,
        group_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_achievement_groups (player_id, group_id, rewarded) VALUES (?, ?, TRUE)
             ON CONFLICT (player_id, group_id) DO UPDATE SET rewarded = TRUE",
        )
        .bind(player.0)
        .bind(group_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn get_manual_flag(
        &mut self,
        player: PlayerId,
        flag_id: u32,
    ) -> Result<Option<(i32, Option<u32>)>, StoreError> {
        let row: Option<(i32, Option<u32>)> = sqlx::query_as(
            "SELECT status, dungeon_task_finish_num FROM player_manual_flags WHERE player_id = ? AND flag_id = ?",
        )
        .bind(player.0)
        .bind(flag_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(row)
    }

    async fn upsert_manual_flag(
        &mut self,
        player: PlayerId,
        flag_id: u32,
        status: i32,
        dungeon_task_finish_num: Option<u32>,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_manual_flags (player_id, flag_id, status, dungeon_task_finish_num)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, flag_id) DO UPDATE SET
                status = excluded.status,
                dungeon_task_finish_num = excluded.dungeon_task_finish_num",
        )
        .bind(player.0)
        .bind(flag_id)
        .bind(status)
        .bind(dungeon_task_finish_num)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn daily_task_for_update(
        &mut self,
        player: PlayerId,
        today: i64,
    ) -> Result<DailyTaskState, StoreError> {
        let row = sqlx::query("SELECT * FROM player_daily_tasks WHERE player_id = ?")
            .bind(player.0)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?;
        if let Some(r) = row {
            let reset_day: i64 = col(&r, "reset_day")?;
            if reset_day >= today {
                return Ok(DailyTaskState {
                    reset_day,
                    tasks: json(&r, "tasks_json")?,
                    today_converted: col(&r, "today_converted")?,
                    exchange_times_left: col(&r, "exchange_times_left")?,
                    progress: col(&r, "progress")?,
                });
            }
        }
        Ok(DailyTaskState {
            reset_day: today,
            tasks: BTreeMap::new(),
            today_converted: 0,
            exchange_times_left: 5,
            progress: 0,
        })
    }

    async fn save_daily_task(
        &mut self,
        player: PlayerId,
        state: &DailyTaskState,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_daily_tasks (player_id, reset_day, tasks_json, today_converted, exchange_times_left, progress)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                reset_day = excluded.reset_day,
                tasks_json = excluded.tasks_json,
                today_converted = excluded.today_converted,
                exchange_times_left = excluded.exchange_times_left,
                progress = excluded.progress",
        )
        .bind(player.0)
        .bind(state.reset_day)
        .bind(serde_json::to_string(&state.tasks).map_err(backend)?)
        .bind(state.today_converted)
        .bind(state.exchange_times_left)
        .bind(state.progress)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_onboarding(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<lh_application::onboarding::OnboardingRow>, StoreError> {
        load_onboarding_conn(&mut self.0, player).await
    }

    async fn upsert_onboarding(
        &mut self,
        row: &lh_application::onboarding::OnboardingRow,
    ) -> Result<(), StoreError> {
        let utc: String = sqlx::query_scalar("SELECT datetime('now')")
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_onboarding (player_id, origin, flow_version, phase, last_checkpoint, updated_utc)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                origin = excluded.origin,
                flow_version = excluded.flow_version,
                phase = excluded.phase,
                last_checkpoint = excluded.last_checkpoint,
                updated_utc = excluded.updated_utc",
        )
        .bind(row.player_id.0)
        .bind(&row.origin)
        .bind(row.flow_version)
        .bind(&row.phase)
        .bind(row.last_checkpoint)
        .bind(&utc)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn has_onboarding_effect(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_onboarding_effects WHERE player_id = ? AND flow_version = ? AND effect_key = ?)",
        )
        .bind(player.0)
        .bind(flow_version)
        .bind(effect_key)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn claim_onboarding_effect(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
        receipt_json: &str,
    ) -> Result<bool, StoreError> {
        let utc: String = sqlx::query_scalar("SELECT datetime('now')")
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
        let res = sqlx::query(
            "INSERT INTO player_onboarding_effects (player_id, flow_version, effect_key, receipt_json, applied_utc)
             VALUES (?, ?, ?, ?, ?) ON CONFLICT (player_id, flow_version, effect_key) DO NOTHING",
        )
        .bind(player.0)
        .bind(flow_version)
        .bind(effect_key)
        .bind(receipt_json)
        .bind(&utc)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() == 1)
    }

    async fn read_onboarding_effect_receipt(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
    ) -> Result<Option<String>, StoreError> {
        sqlx::query_scalar(
            "SELECT receipt_json FROM player_onboarding_effects WHERE player_id = ? AND flow_version = ? AND effect_key = ?",
        )
        .bind(player.0)
        .bind(flow_version)
        .bind(effect_key)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn count_onboarding_effects_with_prefix(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        prefix: &str,
    ) -> Result<u32, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_onboarding_effects WHERE player_id = ? AND flow_version = ? AND effect_key LIKE ? || '%'",
        )
        .bind(player.0)
        .bind(flow_version)
        .bind(prefix)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(u32::try_from(count.max(0)).unwrap_or(u32::MAX))
    }

    async fn exploration_snapshot(
        &mut self,
        player: PlayerId,
    ) -> Result<lh_application::boot::UnifiedExplorationSnapshot, StoreError> {
        crate::exploration::load_unified_exploration_with_conn(&mut self.0, player).await
    }

    async fn is_story_rewarded(
        &mut self,
        player: PlayerId,
        story_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_rewarded_stories WHERE player_id = ? AND story_id = ?)
             OR EXISTS (
                SELECT 1 FROM canonical_retained_sections s, json_each(s.body_json, '$.rewarded_stories') story
                WHERE s.player_id = ? AND s.section = 'canonical_dmp_v3.quests_and_story'
                  AND story.type = 'integer' AND story.value = ?
             )",
        )
        .bind(player.0)
        .bind(story_id)
        .bind(player.0)
        .bind(story_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn mark_story_rewarded(
        &mut self,
        player: PlayerId,
        story_id: u32,
    ) -> Result<(), StoreError> {
        let utc: String = sqlx::query_scalar("SELECT datetime('now')")
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_rewarded_stories (player_id, story_id, rewarded_utc)
             VALUES (?, ?, ?) ON CONFLICT (player_id, story_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(story_id)
        .bind(&utc)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn has_unlock_function(
        &mut self,
        player: PlayerId,
        function_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM player_unlock_functions WHERE player_id = ? AND function_id = ?)
             OR EXISTS (SELECT 1 FROM player_items_stackable WHERE player_id = ? AND item_id = ? AND count > 0)",
        )
        .bind(player.0)
        .bind(function_id)
        .bind(player.0)
        .bind(function_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn has_any_character(&mut self, player: PlayerId) -> Result<bool, StoreError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM player_characters WHERE player_id = ?)")
            .bind(player.0)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)
    }

    async fn create_player_garden_if_absent(
        &mut self,
        player: PlayerId,
        name: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_gardens (player_id, garden_name) VALUES (?, ?)
             ON CONFLICT (player_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(name)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn set_player_scene_pose(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        channel_label: u32,
        pos: [f64; 3],
        yaw: f64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE players SET scene_id = ?, channel_id = ?, channel_label = ?,
             pos_x = ?, pos_y = ?, pos_z = ?, rot_y = ? WHERE player_id = ?",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(channel_label)
        .bind(pos[0])
        .bind(pos[1])
        .bind(pos[2])
        .bind(yaw)
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_scene_states (player_id, scene_id, pos_x, pos_y, pos_z, rot_y)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, scene_id) DO UPDATE SET
                pos_x = excluded.pos_x,
                pos_y = excluded.pos_y,
                pos_z = excluded.pos_z,
                rot_y = excluded.rot_y",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(pos[0])
        .bind(pos[1])
        .bind(pos[2])
        .bind(yaw)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn insert_retained_sections_if_absent(
        &mut self,
        player: PlayerId,
        sections: &BTreeMap<String, String>,
    ) -> Result<(), StoreError> {
        for (section, body_json) in sections {
            sqlx::query(
                "INSERT INTO canonical_retained_sections (player_id, section, body_json)
                 VALUES (?, ?, ?) ON CONFLICT (player_id, section) DO NOTHING",
            )
            .bind(player.0)
            .bind(section)
            .bind(body_json)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }

    async fn read_retained_section(
        &mut self,
        player: PlayerId,
        section: &str,
    ) -> Result<Option<String>, StoreError> {
        sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = ? AND section = ?",
        )
        .bind(player.0)
        .bind(section)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn has_import_receipt(
        &mut self,
        player: PlayerId,
        section: &str,
        mapping_version: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM import_section_receipts WHERE player_id = ? AND section = ? AND mapping_version = ?)",
        )
        .bind(player.0)
        .bind(section)
        .bind(mapping_version)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn record_section_import_receipt(
        &mut self,
        player: PlayerId,
        section: &str,
        mapping_version: u32,
        receipt: &lh_application::handlers::gacha::GachaImportReceipt,
    ) -> Result<(), StoreError> {
        let applied =
            receipt.history_rows + receipt.boot_rows + receipt.legacy_rows - receipt.already_equal;
        sqlx::query(
            "INSERT INTO import_section_receipts
            (player_id, section, mapping_version, history_rows, boot_rows, legacy_rows, applied,
             already_equal, source_sha256, catalog_sha256, normalized_sha256)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT (player_id, section, mapping_version) DO NOTHING",
        )
        .bind(player.0)
        .bind(section)
        .bind(mapping_version)
        .bind(receipt.history_rows)
        .bind(receipt.boot_rows)
        .bind(receipt.legacy_rows)
        .bind(applied)
        .bind(receipt.already_equal)
        .bind(&receipt.source_sha256)
        .bind(&receipt.catalog_sha256)
        .bind(&receipt.normalized_sha256)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn upsert_archive_kv_if_absent(
        &mut self,
        player: PlayerId,
        key: &str,
        value: &str,
    ) -> Result<(), StoreError> {
        let utc: String = sqlx::query_scalar("SELECT datetime('now')")
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_archive_kv (player_id, key, value, updated_utc)
             VALUES (?, ?, ?, ?) ON CONFLICT (player_id, key) DO NOTHING",
        )
        .bind(player.0)
        .bind(key)
        .bind(value)
        .bind(&utc)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn record_tutorial_if_absent(
        &mut self,
        player: PlayerId,
        tutorial_id: u32,
        tutorial_name: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_tutorials (player_id, tutorial_id, tutorial_name) VALUES (?, ?, ?)
             ON CONFLICT (player_id, tutorial_id) DO NOTHING",
        )
        .bind(player.0)
        .bind(tutorial_id)
        .bind(tutorial_name)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn upsert_quest_monotonic(
        &mut self,
        player: PlayerId,
        quest: &QuestRow,
    ) -> Result<bool, StoreError> {
        let existing: Option<(i32, u32)> = sqlx::query_as(
            "SELECT status, complete_count FROM player_quests WHERE player_id = ? AND quest_id = ?",
        )
        .bind(player.0)
        .bind(quest.quest_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        if let Some((cur_status, cur_complete)) = existing {
            if cur_status >= quest.status && cur_complete >= quest.complete_count {
                return Ok(false);
            }
            let merged = QuestRow {
                quest_id: quest.quest_id,
                quest_type: quest.quest_type,
                status: cur_status.max(quest.status),
                complete_count: cur_complete.max(quest.complete_count),
                bonus_times: quest.bonus_times,
                activity_id: quest.activity_id,
                conditions: quest.conditions.clone(),
            };
            upsert_quest_with_conn(&mut self.0, player, &merged).await?;
            return Ok(true);
        }
        upsert_quest_with_conn(&mut self.0, player, quest).await?;
        Ok(true)
    }
}

pub(crate) async fn load_onboarding_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<Option<lh_application::onboarding::OnboardingRow>, StoreError> {
    let row = sqlx::query(
        "SELECT player_id, origin, flow_version, phase, last_checkpoint
         FROM player_onboarding WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_optional(conn)
    .await
    .map_err(backend)?;
    row.map(|r| {
        Ok(lh_application::onboarding::OnboardingRow {
            player_id: PlayerId(col(&r, "player_id")?),
            origin: col(&r, "origin")?,
            flow_version: col(&r, "flow_version")?,
            phase: col(&r, "phase")?,
            last_checkpoint: col(&r, "last_checkpoint")?,
        })
    })
    .transpose()
}
