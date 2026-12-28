use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    handlers::combat_and_dungeon::{
        AbyssEntryRow, AbyssRankPlayer, ActiveDungeonRow, BossRushStageRecord, BossRushStateRow,
        CombatDungeonReader, CombatDungeonRepository, DungeonRow, EncounterRow, FlagBattleRow,
    },
    ports::StoreError,
};
use lh_domain::scene::ScenePose;
use lh_types::PlayerId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as j};
use sqlx::sqlite::SqliteRow;
use std::collections::BTreeSet;

pub(crate) async fn player_scene_id(
    tx: &mut SqliteRepository,
    player: PlayerId,
) -> Result<u32, StoreError> {
    let scene_id: Option<u32> =
        sqlx::query_scalar("SELECT scene_id FROM players WHERE player_id = ?")
            .bind(player.0)
            .fetch_optional(&mut *tx.0)
            .await
            .map_err(backend)?;
    scene_id.ok_or(StoreError::MissingPlayer)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct CombatAnchorBlob {
    clock_id: u64,
    millis: u64,
}

impl From<lh_types::CombatTick> for CombatAnchorBlob {
    fn from(tick: lh_types::CombatTick) -> Self {
        Self {
            clock_id: tick.clock_id,
            millis: tick.millis,
        }
    }
}

impl From<CombatAnchorBlob> for lh_types::CombatTick {
    fn from(tick: CombatAnchorBlob) -> Self {
        Self {
            clock_id: tick.clock_id,
            millis: tick.millis,
        }
    }
}

fn default_reward_rate() -> u32 {
    1
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ActiveRuntimeBlob {
    #[serde(default)]
    anchor: Option<CombatAnchorBlob>,
    #[serde(default)]
    return_point: Option<lh_application::handlers::combat_and_dungeon::DungeonReturnPoint>,
    #[serde(default)]
    elapsed_ms: u64,
    #[serde(default)]
    phase: lh_domain::combat::DungeonPhase,
    #[serde(default)]
    part: u8,
    #[serde(default)]
    bonus_type: i32,
    #[serde(default)]
    season_id: u32,
    #[serde(default)]
    finished: bool,
    #[serde(default)]
    alt_team: [u32; 3],
    #[serde(default = "default_reward_rate")]
    reward_rate: u32,
    #[serde(default)]
    dungeon_finish_granted_pool: Option<u32>,
}

fn opt_vec4_from_json(r: &SqliteRow, name: &str) -> Result<Option<[i32; 4]>, StoreError> {
    let raw: String = col(r, name)?;
    Ok(serde_json::from_str::<[i32; 4]>(&raw).ok())
}

impl SqliteStore {
    pub async fn active_dungeon_multi(
        &self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<Option<u32>, StoreError> {
        Ok(self
            .active_dungeon_state(player)
            .await?
            .filter(|row| row.dungeon_id == dungeon_id)
            .map(|row| row.reward_rate.clamp(1, 3)))
    }

    pub async fn clear_stale_dungeon_multi_if_idle(
        &self,
        player: PlayerId,
    ) -> Result<(), StoreError> {
        use lh_application::ports::{Repository, UnitOfWork};
        let mut tx = self.begin().await?;
        if tx.load_active_dungeon(player).await?.is_none() {
            tx.clear_dungeon_multi(player).await?;
        }
        tx.commit().await
    }

    pub async fn active_dungeon_state(
        &self,
        player: PlayerId,
    ) -> Result<Option<ActiveDungeonRow>, StoreError> {
        let row = sqlx::query("SELECT * FROM player_active_dungeon WHERE player_id=?")
            .bind(player.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(backend)?;
        row.map(active_dungeon_from_row).transpose()
    }
}

fn active_dungeon_from_row(r: SqliteRow) -> Result<ActiveDungeonRow, StoreError> {
    let rt_raw: String = col(&r, "runtime_json")?;
    let rt: ActiveRuntimeBlob = serde_json::from_str(&rt_raw).map_err(backend)?;
    Ok(ActiveDungeonRow {
        run_id: col(&r, "run_id")?,
        chest_fee_paid: col(&r, "chest_fee_paid")?,
        dungeon_id: col(&r, "dungeon_id")?,
        started_at: col(&r, "started_at")?,
        start_operate_at: col(&r, "start_operate_at")?,
        char1: col(&r, "char1")?,
        char2: col(&r, "char2")?,
        char3: col(&r, "char3")?,
        dead_chars: json(&r, "dead_chars_json")?,
        pending_drops: json(&r, "pending_drops_json")?,
        anchor: rt.anchor.map(Into::into),
        elapsed_ms: lh_types::DurationMs(rt.elapsed_ms),
        phase: if rt.finished {
            lh_domain::combat::DungeonPhase::Cleared
        } else {
            rt.phase
        },
        return_point: rt.return_point,
        part: rt.part,
        bonus_type: rt.bonus_type,
        season_id: rt.season_id,
        alt_team: rt.alt_team,
        reward_rate: rt.reward_rate.clamp(1, 3),
        dungeon_finish_granted_pool: rt.dungeon_finish_granted_pool,
    })
}

fn dungeon_from_row(r: &SqliteRow) -> Result<DungeonRow, StoreError> {
    Ok(DungeonRow {
        dungeon_id: col(r, "dungeon_id")?,
        all_task_finished: col(r, "all_task_finished")?,
        enter_times: col(r, "enter_times")?,
        exit_times: col(r, "exit_times")?,
        finish_times: col(r, "finish_times")?,
        last_finish_time: col(r, "last_finish_time")?,
        last_duration_ms: col::<Option<i64>>(r, "last_duration_ms")?
            .map(|n| lh_types::DurationMs(n as u64)),
        best_duration_ms: col::<Option<i64>>(r, "best_duration_ms")?
            .map(|n| lh_types::DurationMs(n as u64)),
        last_enter_time: col(r, "last_enter_time")?,
        task_finish_reward: col(r, "task_finish_reward")?,
        star_reward: col(r, "star_reward")?,
        best_star: col(r, "best_star")?,
        coins: json(r, "coins_json")?,
        monsters: json(r, "monsters_json")?,
        char1: col(r, "char1")?,
        char2: col(r, "char2")?,
        char3: col(r, "char3")?,
        pos: opt_vec4_from_json(r, "pos_json")?,
        rot: opt_vec4_from_json(r, "rot_json")?,
        is_open_secret_box: col(r, "is_open_secret_box")?,
    })
}

fn abyss_from_row(r: &SqliteRow) -> Result<AbyssEntryRow, StoreError> {
    let state_val: Value = json(r, "state_json")?;
    let team1 = state_val
        .get("team1")
        .and_then(|v| serde_json::from_value::<[u32; 3]>(v.clone()).ok())
        .unwrap_or([0, 0, 0]);
    Ok(AbyssEntryRow {
        season_id: col(r, "season_id")?,
        bonus_type: col(r, "bonus_type")?,
        dungeon_id: col(r, "dungeon_id")?,
        team_index: col(r, "team_index")?,
        char1: col(r, "char1")?,
        char2: col(r, "char2")?,
        char3: col(r, "char3")?,
        alt_char1: team1[0],
        alt_char2: team1[1],
        alt_char3: team1[2],
        best_star: col::<i64>(r, "best_star")?.max(0) as u32,
        finish_time: col::<i64>(r, "best_time")?.max(0) as u32,
        is_challenge: state_val
            .get("is_challenge")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn parse_stage_records(raw: &str) -> Result<Vec<BossRushStageRecord>, StoreError> {
    let items: Vec<Value> = serde_json::from_str(raw).map_err(backend)?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let mut chars: Vec<u32> = item
            .get("characters")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        if chars.is_empty()
            && let Some(first_team) = item
                .get("teams")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|t| t.get("characters"))
                .and_then(|c| serde_json::from_value::<Vec<u32>>(c.clone()).ok())
        {
            chars = first_team;
        }
        let teams: Vec<lh_application::handlers::combat_and_dungeon::BossRushTeamRecord> =
            if let Some(raw_teams) = item.get("teams") {
                serde_json::from_value(raw_teams.clone()).map_err(backend)?
            } else if chars.is_empty() {
                Vec::new()
            } else {
                vec![
                    lh_application::handlers::combat_and_dungeon::BossRushTeamRecord {
                        characters: chars.clone(),
                        total_damage_hp: item["total_damage_hp"].as_u64().unwrap_or_default(),
                        total_consume_time: item["total_consume_time"].as_i64().unwrap_or_default(),
                    },
                ]
            };
        out.push(BossRushStageRecord {
            teams,
            stage_index: i32::try_from(
                item.get("stage_index").and_then(Value::as_i64).unwrap_or(0),
            )
            .unwrap_or(0),
            best_score: item.get("best_score").and_then(Value::as_u64).unwrap_or(0),
            is_passed: item
                .get("is_passed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            total_score: item.get("total_score").and_then(Value::as_u64).unwrap_or(0),
            total_damage_hp: item
                .get("total_damage_hp")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            total_consume_time: item
                .get("total_consume_time")
                .and_then(Value::as_i64)
                .unwrap_or(0),
            characters: chars,
        });
    }
    Ok(out)
}

impl CombatDungeonReader for SqliteStore {
    async fn abyss_rank_candidates(
        &self,
        season: u32,
    ) -> Result<Vec<(AbyssRankPlayer, Vec<AbyssEntryRow>)>, StoreError> {
        let ids: Vec<u32> = sqlx::query_scalar(
            "SELECT DISTINCT player_id FROM player_abyss_state
            WHERE season_id=?1 AND best_time>0 ORDER BY player_id",
        )
        .bind(season)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut ranks = Vec::new();
        for id in ids {
            let player = self.player(PlayerId(id)).await?;
            ranks.push((
                AbyssRankPlayer {
                    id: PlayerId(id),
                    name: player.name,
                    level: player.level,
                    head: player.head_id,
                    hides_rank: player.hide_value.bits() & lh_domain::HideFlags::ABYSS_RANK != 0,
                },
                self.load_abyss_season(PlayerId(id), season).await?,
            ));
        }
        Ok(ranks)
    }

    async fn load_encounters(
        &self,
        player: PlayerId,
        ids: &[u32],
    ) -> Result<Vec<EncounterRow>, StoreError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let wanted: BTreeSet<u32> = ids.iter().copied().collect();
        let rows = sqlx::query(
            "SELECT encounter_id, state, box_id FROM player_encounters WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut out = Vec::new();
        for r in rows {
            let encounter_id: u32 = col(&r, "encounter_id")?;
            if wanted.contains(&encounter_id) {
                out.push(EncounterRow {
                    encounter_id,
                    state: col(&r, "state")?,
                    box_id: col(&r, "box_id")?,
                });
            }
        }
        Ok(out)
    }

    async fn load_dungeon(
        &self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<Option<DungeonRow>, StoreError> {
        let row =
            sqlx::query("SELECT * FROM player_dungeons WHERE player_id = ? AND dungeon_id = ?")
                .bind(player.0)
                .bind(dungeon_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(backend)?;
        row.as_ref().map(dungeon_from_row).transpose()
    }

    async fn load_all_dungeons(&self, player: PlayerId) -> Result<Vec<DungeonRow>, StoreError> {
        let rows =
            sqlx::query("SELECT * FROM player_dungeons WHERE player_id = ? ORDER BY dungeon_id")
                .bind(player.0)
                .fetch_all(&self.pool)
                .await
                .map_err(backend)?;
        rows.iter().map(dungeon_from_row).collect()
    }

    async fn load_achieve_progress(
        &self,
        player: PlayerId,
        ids: &[u32],
    ) -> Result<Vec<(u32, u64, bool, bool)>, StoreError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let wanted: BTreeSet<u32> = ids.iter().copied().collect();
        let rows = sqlx::query(
            "SELECT achieve_id, count, finished, rewarded FROM player_achievements WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut out = Vec::new();
        for r in rows {
            let achieve_id: u32 = col(&r, "achieve_id")?;
            if wanted.contains(&achieve_id) {
                let count = col::<i64>(&r, "count")?.max(0) as u64;
                out.push((
                    achieve_id,
                    count,
                    col(&r, "finished")?,
                    col(&r, "rewarded")?,
                ));
            }
        }
        Ok(out)
    }

    async fn load_abyss_season(
        &self,
        player: PlayerId,
        season_id: u32,
    ) -> Result<Vec<AbyssEntryRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_abyss_state WHERE player_id = ? AND season_id = ? ORDER BY bonus_type, dungeon_id",
        )
        .bind(player.0)
        .bind(season_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.iter().map(abyss_from_row).collect()
    }

    async fn load_abyss_claimed_conditions_for_season(
        &self,
        player: PlayerId,
        season_id: u32,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let rows: Vec<u32> = sqlx::query_scalar(
            "SELECT condition_id FROM player_abyss_claims WHERE player_id = ? AND season_id = ?",
        )
        .bind(player.0)
        .bind(season_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn load_abyss_claimed_conditions_in_seasons(
        &self,
        player: PlayerId,
        seasons: &[u32],
    ) -> Result<BTreeSet<u32>, StoreError> {
        let mut out = BTreeSet::new();
        for &season_id in seasons {
            let rows: Vec<u32> = sqlx::query_scalar(
                "SELECT condition_id FROM player_abyss_claims WHERE player_id = ? AND season_id = ?",
            )
            .bind(player.0)
            .bind(season_id)
            .fetch_all(&self.pool)
            .await
            .map_err(backend)?;
            out.extend(rows);
        }
        Ok(out)
    }
}

impl CombatDungeonRepository for SqliteRepository {
    async fn owned_character_ids(&mut self, player: PlayerId) -> Result<BTreeSet<u32>, StoreError> {
        let ids: Vec<u32> =
            sqlx::query_scalar("SELECT character_id FROM player_characters WHERE player_id = ?")
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(ids.into_iter().collect())
    }

    async fn player_scene_id(&mut self, player: PlayerId) -> Result<u32, StoreError> {
        player_scene_id(self, player).await
    }

    async fn reset_dungeon_treasure_boxes(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM dungeon_chest_views WHERE player_id=?")
            .bind(player.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query(
            "DELETE FROM player_treasure_boxes
             WHERE player_id = ? AND scope_id = ? AND loc_type = 1",
        )
        .bind(player.0)
        .bind(dungeon_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_flag_battle(
        &mut self,
        player: PlayerId,
        battle_id: u32,
    ) -> Result<Option<FlagBattleRow>, StoreError> {
        let row = sqlx::query(
            "SELECT battle_id, mission_type, state, finish_times, voice_id
             FROM player_flags WHERE player_id = ? AND battle_id = ?",
        )
        .bind(player.0)
        .bind(battle_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(FlagBattleRow {
                battle_id: col(&r, "battle_id")?,
                mission_type: col(&r, "mission_type")?,
                state: col(&r, "state")?,
                finish_times: col(&r, "finish_times")?,
                voice_id: col(&r, "voice_id")?,
            })
        })
        .transpose()
    }

    async fn upsert_flag_battle(
        &mut self,
        player: PlayerId,
        row: &FlagBattleRow,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_flags (player_id, battle_id, mission_type, state, finish_times, voice_id, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, battle_id) DO UPDATE SET
                mission_type = excluded.mission_type,
                state = excluded.state,
                finish_times = excluded.finish_times,
                voice_id = excluded.voice_id,
                updated_at = excluded.updated_at",
        )
        .bind(player.0)
        .bind(row.battle_id)
        .bind(row.mission_type)
        .bind(row.state)
        .bind(row.finish_times)
        .bind(row.voice_id)
        .bind(now_secs)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_encounter_tx(
        &mut self,
        player: PlayerId,
        encounter_id: u32,
    ) -> Result<Option<EncounterRow>, StoreError> {
        let row = sqlx::query(
            "SELECT encounter_id, state, box_id FROM player_encounters WHERE player_id = ? AND encounter_id = ?",
        )
        .bind(player.0)
        .bind(encounter_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(EncounterRow {
                encounter_id: col(&r, "encounter_id")?,
                state: col(&r, "state")?,
                box_id: col(&r, "box_id")?,
            })
        })
        .transpose()
    }

    async fn upsert_encounter(
        &mut self,
        player: PlayerId,
        row: &EncounterRow,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_encounters (player_id, encounter_id, state, box_id, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (player_id, encounter_id) DO UPDATE SET
                state = excluded.state,
                box_id = excluded.box_id,
                updated_at = excluded.updated_at",
        )
        .bind(player.0)
        .bind(row.encounter_id)
        .bind(row.state)
        .bind(row.box_id)
        .bind(now_secs)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_dungeon_tx(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<Option<DungeonRow>, StoreError> {
        let row =
            sqlx::query("SELECT * FROM player_dungeons WHERE player_id = ? AND dungeon_id = ?")
                .bind(player.0)
                .bind(dungeon_id)
                .fetch_optional(&mut *self.0)
                .await
                .map_err(backend)?;
        row.as_ref().map(dungeon_from_row).transpose()
    }

    async fn upsert_dungeon(
        &mut self,
        player: PlayerId,
        row: &DungeonRow,
    ) -> Result<(), StoreError> {
        let pos_json = row
            .pos
            .map(|p| serde_json::to_string(&p))
            .transpose()
            .map_err(backend)?
            .unwrap_or_else(|| "{}".to_owned());
        let rot_json = row
            .rot
            .map(|r| serde_json::to_string(&r))
            .transpose()
            .map_err(backend)?
            .unwrap_or_else(|| "{}".to_owned());
        sqlx::query(
            "INSERT INTO player_dungeons (
                player_id, dungeon_id, all_task_finished, enter_times, exit_times, finish_times,
                last_finish_time, last_enter_time, task_finish_reward, star_reward, best_star,
                coins_json, monsters_json, char1, char2, char3, pos_json, rot_json, is_open_secret_box,
                last_duration_ms, best_duration_ms
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, dungeon_id) DO UPDATE SET
                all_task_finished = excluded.all_task_finished,
                enter_times = excluded.enter_times,
                exit_times = excluded.exit_times,
                finish_times = excluded.finish_times,
                last_finish_time = excluded.last_finish_time,
                last_enter_time = excluded.last_enter_time,
                task_finish_reward = excluded.task_finish_reward,
                star_reward = excluded.star_reward,
                best_star = excluded.best_star,
                coins_json = excluded.coins_json,
                monsters_json = excluded.monsters_json,
                char1 = excluded.char1,
                char2 = excluded.char2,
                char3 = excluded.char3,
                pos_json = excluded.pos_json,
                rot_json = excluded.rot_json,
                is_open_secret_box = excluded.is_open_secret_box,
                last_duration_ms = excluded.last_duration_ms,
                best_duration_ms = excluded.best_duration_ms",
        )
        .bind(player.0)
        .bind(row.dungeon_id)
        .bind(row.all_task_finished)
        .bind(row.enter_times)
        .bind(row.exit_times)
        .bind(row.finish_times)
        .bind(row.last_finish_time)
        .bind(row.last_enter_time)
        .bind(row.task_finish_reward)
        .bind(row.star_reward)
        .bind(row.best_star)
        .bind(serde_json::to_string(&row.coins).map_err(backend)?)
        .bind(serde_json::to_string(&row.monsters).map_err(backend)?)
        .bind(row.char1)
        .bind(row.char2)
        .bind(row.char3)
        .bind(pos_json)
        .bind(rot_json)
        .bind(row.is_open_secret_box)
        .bind(row.last_duration_ms.map(|time| i64::try_from(time.0).unwrap_or(i64::MAX)))
        .bind(row.best_duration_ms.map(|time| i64::try_from(time.0).unwrap_or(i64::MAX)))
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_active_dungeon(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<ActiveDungeonRow>, StoreError> {
        let row = sqlx::query("SELECT * FROM player_active_dungeon WHERE player_id = ?")
            .bind(player.0)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?;
        row.map(active_dungeon_from_row).transpose()
    }

    async fn upsert_active_dungeon(
        &mut self,
        player: PlayerId,
        row: &ActiveDungeonRow,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        let runtime_json = serde_json::to_string(&ActiveRuntimeBlob {
            anchor: row.anchor.map(Into::into),
            return_point: row.return_point,
            elapsed_ms: row.elapsed_ms.0,
            phase: row.phase,
            part: row.part,
            bonus_type: row.bonus_type,
            season_id: row.season_id,
            finished: row.phase == lh_domain::combat::DungeonPhase::Cleared,
            alt_team: row.alt_team,
            reward_rate: row.reward_rate.clamp(1, 3),
            dungeon_finish_granted_pool: row.dungeon_finish_granted_pool,
        })
        .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_active_dungeon (
                player_id, dungeon_id, started_at, start_operate_at,
                char1, char2, char3, dead_chars_json, pending_drops_json, updated_at, runtime_json, run_id, chest_fee_paid
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                dungeon_id = excluded.dungeon_id,
                started_at = excluded.started_at,
                start_operate_at = excluded.start_operate_at,
                char1 = excluded.char1,
                char2 = excluded.char2,
                char3 = excluded.char3,
                dead_chars_json = excluded.dead_chars_json,
                pending_drops_json = excluded.pending_drops_json,
                updated_at = excluded.updated_at,
                runtime_json = excluded.runtime_json,
                run_id = excluded.run_id,
                chest_fee_paid = excluded.chest_fee_paid",
        )
        .bind(player.0)
        .bind(row.dungeon_id)
        .bind(row.started_at)
        .bind(row.start_operate_at)
        .bind(row.char1)
        .bind(row.char2)
        .bind(row.char3)
        .bind(serde_json::to_string(&row.dead_chars).map_err(backend)?)
        .bind(serde_json::to_string(&row.pending_drops).map_err(backend)?)
        .bind(now_secs)
        .bind(runtime_json)
        .bind(&row.run_id)
        .bind(row.chest_fee_paid)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn take_dungeon_multi(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<Option<u32>, StoreError> {
        let key = format!("dungeon_multi:{dungeon_id}");
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT value FROM player_archive_kv WHERE player_id = ? AND key = ?",
        )
        .bind(player.0)
        .bind(&key)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        self.clear_dungeon_multi(player).await?;
        Ok(raw
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|&r| (1..=3).contains(&r)))
    }

    async fn clear_dungeon_multi(&mut self, player: PlayerId) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM player_archive_kv WHERE player_id = ? AND key LIKE 'dungeon_multi:%'",
        )
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn is_achieve_finished(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        let finished: Option<bool> = sqlx::query_scalar(
            "SELECT finished FROM player_achievements WHERE player_id = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(achieve_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(finished.unwrap_or(false))
    }

    async fn clear_active_dungeon(&mut self, player: PlayerId) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM dungeon_chest_views WHERE player_id=?")
            .bind(player.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        sqlx::query("DELETE FROM player_active_dungeon WHERE player_id = ?")
            .bind(player.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn load_abyss_season_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> Result<Vec<AbyssEntryRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_abyss_state WHERE player_id = ? AND season_id = ? ORDER BY bonus_type, dungeon_id",
        )
        .bind(player.0)
        .bind(season_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.iter().map(abyss_from_row).collect()
    }

    async fn load_abyss_entry_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
        bonus_type: i32,
        dungeon_id: u32,
    ) -> Result<Option<AbyssEntryRow>, StoreError> {
        let row = sqlx::query(
            "SELECT * FROM player_abyss_state WHERE player_id = ? AND season_id = ? AND bonus_type = ? AND dungeon_id = ?",
        )
        .bind(player.0)
        .bind(season_id)
        .bind(bonus_type)
        .bind(dungeon_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.as_ref().map(abyss_from_row).transpose()
    }

    async fn upsert_abyss_entry(
        &mut self,
        player: PlayerId,
        row: &AbyssEntryRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_abyss_state (
                player_id, season_id, bonus_type, dungeon_id, team_index,
                char1, char2, char3, best_star, best_time, state_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, season_id, bonus_type, dungeon_id) DO UPDATE SET
                team_index = excluded.team_index,
                char1 = excluded.char1,
                char2 = excluded.char2,
                char3 = excluded.char3,
                best_star = excluded.best_star,
                best_time = excluded.best_time,
                state_json = excluded.state_json",
        )
        .bind(player.0)
        .bind(row.season_id)
        .bind(row.bonus_type)
        .bind(row.dungeon_id)
        .bind(row.team_index)
        .bind(row.char1)
        .bind(row.char2)
        .bind(row.char3)
        .bind(row.best_star)
        .bind(row.finish_time)
        .bind(
            j!({
                "is_challenge": row.is_challenge,
                "team1": [row.alt_char1, row.alt_char2, row.alt_char3]
            })
            .to_string(),
        )
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn save_overworld_pose_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        pos: [f64; 3],
        yaw: Option<f64>,
    ) -> Result<(), StoreError> {
        let Some(pose) = ScenePose::new(Some(pos), yaw) else {
            return Err(StoreError::InvalidSceneRequest);
        };
        sqlx::query(
            "UPDATE players SET pos_x = ?, pos_y = ?, pos_z = ?, rot_y = COALESCE(?, rot_y)
             WHERE player_id = ? AND scene_id = ?",
        )
        .bind(pos[0])
        .bind(pos[1])
        .bind(pos[2])
        .bind(yaw)
        .bind(player.0)
        .bind(scene_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        crate::scene::upsert_record(&mut self.0, player, scene_id, pose, None).await
    }

    async fn claim_abyss_quest(
        &mut self,
        player: PlayerId,
        season_id: u32,
        condition_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_abyss_claims (player_id, season_id, condition_id)
             VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(player.0)
        .bind(season_id)
        .bind(condition_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn load_abyss_claimed_conditions(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> Result<BTreeSet<u32>, StoreError> {
        let rows: Vec<u32> = sqlx::query_scalar(
            "SELECT condition_id FROM player_abyss_claims WHERE player_id = ? AND season_id = ?",
        )
        .bind(player.0)
        .bind(season_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn load_boss_rush_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> Result<BossRushStateRow, StoreError> {
        let row = sqlx::query(
            "SELECT * FROM player_boss_rush_state WHERE player_id = ? AND season_id = ?",
        )
        .bind(player.0)
        .bind(season_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        let Some(r) = row else {
            return Ok(BossRushStateRow {
                season_id,
                current_stage_index: -1,
                ..Default::default()
            });
        };
        let stage_raw: String = col(&r, "stage_infos_json")?;
        let attempt: lh_application::handlers::combat_and_dungeon::BossRushAttempt =
            json(&r, "active_battle_json")?;
        Ok(BossRushStateRow {
            season_id,
            best_total_score: col::<i64>(&r, "best_total_score")?.max(0) as u64,
            total_rank_ratio: col(&r, "total_rank_ratio")?,
            current_stage_index: col(&r, "current_stage_index")?,
            battle_start_time: col(&r, "battle_start_time")?,
            stages: parse_stage_records(&stage_raw)?,
            used_characters: json(&r, "used_characters_json")?,
            attempt,
        })
    }

    async fn save_boss_rush(
        &mut self,
        player: PlayerId,
        row: &BossRushStateRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_boss_rush_state (
                player_id, season_id, best_total_score, total_rank_ratio, current_stage_index,
                battle_start_time, stage_infos_json, used_characters_json, active_battle_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, season_id) DO UPDATE SET
                best_total_score = excluded.best_total_score,
                total_rank_ratio = excluded.total_rank_ratio,
                current_stage_index = excluded.current_stage_index,
                battle_start_time = excluded.battle_start_time,
                stage_infos_json = excluded.stage_infos_json,
                used_characters_json = excluded.used_characters_json,
                active_battle_json = excluded.active_battle_json",
        )
        .bind(player.0)
        .bind(row.season_id)
        .bind(i64::try_from(row.best_total_score).unwrap_or(i64::MAX))
        .bind(row.total_rank_ratio)
        .bind(row.current_stage_index)
        .bind(row.battle_start_time)
        .bind(serde_json::to_string(&row.stages).map_err(backend)?)
        .bind(serde_json::to_string(&row.used_characters).map_err(backend)?)
        .bind(serde_json::to_string(&row.attempt).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn claim_boss_rush_achieve(
        &mut self,
        player: PlayerId,
        season_id: u32,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_boss_rush_claims (player_id, season_id, achieve_id)
             VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(player.0)
        .bind(season_id)
        .bind(achieve_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }
}
