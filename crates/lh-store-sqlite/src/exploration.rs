use crate::{
    SqliteRepository, SqliteStore, backend,
    combat::player_scene_id,
    economy::{
        load_battle_bag_capacity_inputs, load_temp_pack_with_conn, upsert_temp_pack_slot_with_conn,
    },
    state::{col, json},
};
use lh_application::{
    boot::{ProvableExplorationPlan, UnifiedExplorationSnapshot},
    handlers::{
        economy_and_inventory::TempPackEntry,
        exploration::{
            AreaRow, ChallengeRiddleRow, CollectionItemRow, ExplorationReader,
            ExplorationRepository, GameplayRewardAttempt, GatherLimitRow, MoonEntryRow,
            MoonSpotRow, PendingChestItem, TreasureBoxRow,
        },
    },
    ports::StoreError,
};
use lh_domain::{combat::BATTLE_STATE_FINISH, scene::SceneRoom};
use lh_types::{ChallengeDurationMs, PlayerId};
use sqlx::sqlite::SqliteRow;
use std::collections::{BTreeMap, BTreeSet};

async fn next_overworld_drop_monster_index(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
    run: &str,
) -> Result<i64, StoreError> {
    let min_idx: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MIN(monster_index), 0) FROM player_floor_drops WHERE player_id=? AND run_id=?",
    )
    .bind(player.0)
    .bind(run)
    .fetch_one(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(min_idx.min(0) - 1)
}

const COLLECTED_ITEMS: &str = "SELECT item_id, max(rewarded) FROM (
    SELECT item_id, 0 AS rewarded FROM player_collected_items WHERE player_id = ?1
    UNION ALL SELECT item_id, rewarded FROM player_collections WHERE player_id = ?1
) GROUP BY item_id";

pub(crate) async fn archaeology_evidence(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<lh_application::archaeology::Evidence, StoreError> {
    let owned: Vec<u32> = sqlx::query_scalar(
        "SELECT item_id FROM player_collected_items WHERE player_id = ?1
         UNION SELECT item_id FROM player_collections WHERE player_id = ?1
         UNION SELECT item_id FROM player_items_stackable WHERE player_id = ?1 AND count > 0
         UNION SELECT config_id FROM player_items_instanced WHERE player_id = ?1
         UNION SELECT furniture_item_id FROM garden_placed_furniture WHERE player_id = ?1",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let stacks: Vec<(u32, i64)> = sqlx::query_as(
        "SELECT item_id, count FROM player_items_stackable WHERE player_id = ? AND count > 0",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let rows: Vec<(u32, i64)> = sqlx::query_as(
        "SELECT achieve_id, MAX(count) FROM (
           SELECT achieve_id,count FROM player_achievements WHERE player_id=?1
           UNION ALL
           SELECT json_extract(a.value,'$.achieve_id'), json_extract(a.value,'$.count')
             FROM canonical_retained_sections s, json_each(s.body_json,'$.achieves') g,
                  json_each(g.value,'$.treasure_achieve') a
             WHERE s.player_id=?1 AND s.section='m1_boot_v1_2.treasure_illustration'
               AND json_extract(s.body_json,'$.state')='known'
         ) WHERE achieve_id IS NOT NULL AND count IS NOT NULL GROUP BY achieve_id",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let claims: Vec<(i32, String, u32)> = sqlx::query_as(
        "SELECT archaeology_type,kind,entry_id FROM player_treasure_illustrations
         WHERE player_id=? ORDER BY archaeology_type,kind,entry_id",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(lh_application::archaeology::Evidence {
        owned: owned.into_iter().collect(),
        stacks: stacks
            .into_iter()
            .map(|(id, count)| (id, count.max(0) as u64))
            .collect(),
        counts: rows
            .into_iter()
            .map(|(id, count)| (id, count.max(0) as u64))
            .collect(),
        claims: claims
            .into_iter()
            .map(|(at, k, id)| {
                let k = if at == 3 && k == "treasure" {
                    "furniture".to_owned()
                } else {
                    k
                };
                (at, k, id)
            })
            .collect(),
    })
}

pub(crate) async fn load_unified_exploration_with_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<UnifiedExplorationSnapshot, StoreError> {
    let cols: Vec<(u32, bool)> = sqlx::query_as(COLLECTED_ITEMS)
        .bind(player.0)
        .fetch_all(&mut *conn)
        .await
        .map_err(backend)?;
    let collected_items = cols
        .into_iter()
        .fold(BTreeMap::new(), |mut map, (id, rewarded)| {
            let entry = map.entry(id).or_insert(false);
            *entry |= rewarded;
            map
        });
    let areas: Vec<(u32, i32, u32)> = sqlx::query_as(
        "SELECT area_id, state, MAX(level, 1) FROM player_areas WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let flags: Vec<(u32, i32, i32, u32, u32)> = sqlx::query_as(
        "SELECT battle_id, state, mission_type, finish_times, voice_id
         FROM player_flags WHERE player_id = ? ORDER BY battle_id",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let riddles_and_challenges: Vec<(String, u32, i32, u32, u32, bool)> = sqlx::query_as(
        "SELECT kind, entry_id, state, use_time, star, is_win
         FROM player_riddles_and_challenges WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let manual_flag_rows: Vec<u32> =
        sqlx::query_scalar("SELECT flag_id FROM player_manual_flags WHERE player_id = ?")
            .bind(player.0)
            .fetch_all(&mut *conn)
            .await
            .map_err(backend)?;
    let manual_flags: BTreeSet<u32> = manual_flag_rows.into_iter().collect();
    let quest_cond_rows: Vec<String> = sqlx::query_scalar(
        "SELECT conditions_json FROM player_quests WHERE player_id = ? AND status = 1",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    let mut active_quest_conditions = Vec::new();
    for raw in quest_cond_rows {
        if let Ok(conds) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
            for c in conds {
                if let Some(cid) = c
                    .get("condition_id")
                    .and_then(|v| v.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                {
                    active_quest_conditions.push(cid);
                }
            }
        }
    }
    let voice_regions: Vec<(u32, u32)> = sqlx::query_as(
        "SELECT scene_id, entry_id FROM player_moons_and_voice_regions
         WHERE player_id = ? AND kind = 'voice_region' ORDER BY entry_id",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(UnifiedExplorationSnapshot {
        collected_items,
        areas,
        flags,
        manual_flags,
        active_quest_conditions,
        voice_regions,
        riddles_and_challenges,
    })
}

/// Lucky finishes are counted in `player_gather_limits`, unused since schema 0014, so that saves
/// stay readable by older servers.
fn lucky_gather_scope(scene_id: u32, gather_type: u32) -> i64 {
    i64::from(scene_id) * 10 + i64::from(gather_type)
}

async fn lucky_gather_count(
    db: impl sqlx::Executor<'_, Database = sqlx::Sqlite>,
    player: PlayerId,
    scene_id: u32,
    gather_type: u32,
    today: i64,
) -> Result<u32, StoreError> {
    let count: Option<u32> = sqlx::query_scalar(
        "SELECT used_count FROM player_gather_limits
         WHERE player_id = ? AND scope_kind = 'group' AND scope_id = ? AND reset_day >= ?",
    )
    .bind(player.0)
    .bind(lucky_gather_scope(scene_id, gather_type))
    .bind(today)
    .fetch_optional(db)
    .await
    .map_err(backend)?;
    Ok(count.unwrap_or(0))
}

impl SqliteStore {
    pub async fn list_room_moon_spots(
        &self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<Vec<MoonSpotRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT player_id, scene_id, channel_id, spot_id, instance_id,
                    pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                    create_time, expire_time
             FROM player_moon_spots
             WHERE scene_id = ? AND channel_id = ?
               AND (expire_time = 0 OR expire_time > ?)
             ORDER BY instance_id",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.iter().map(moon_spot_from_row).collect()
    }

    pub async fn scene_dynamic_chests(
        &self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        now: i64,
    ) -> Result<
        Vec<(
            u32,
            i64,
            lh_application::handlers::exploration::WorldChestRoll,
            Vec<PendingChestItem>,
        )>,
        StoreError,
    > {
        let rows = sqlx::query(
            "SELECT box_index,next_refresh_time,dynamic_json,pending_items_json
             FROM player_treasure_boxes
             WHERE player_id=?1 AND scope_id=?2 AND loc_type=0 AND box_type=1
               AND json_extract(dynamic_json,'$.channel_id')=?3
               AND CASE json_extract(dynamic_json,'$.phase')
                        WHEN 'staged' THEN 1
                        WHEN 'collected' THEN json_extract(dynamic_json,'$.disappear_at') > ?4
                        ELSE next_refresh_time > ?4 END
             ORDER BY box_index",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.iter()
            .map(|r| {
                Ok((
                    col(r, "box_index")?,
                    col(r, "next_refresh_time")?,
                    json(r, "dynamic_json")?,
                    json(r, "pending_items_json")?,
                ))
            })
            .collect()
    }

    pub async fn scene_chest_states(
        &self,
        player: PlayerId,
        scene_id: u32,
        now: i64,
    ) -> Result<Vec<(u32, i64, Vec<PendingChestItem>)>, StoreError> {
        let rows: Vec<(u32, i64, String)> = sqlx::query_as(
            "SELECT box_index, next_refresh_time, pending_items_json FROM player_treasure_boxes
             WHERE player_id = ? AND scope_id = ? AND loc_type = 0 AND box_type IN (0, 1) AND box_index < 1000000 AND opened
               AND (next_refresh_time = 0 OR next_refresh_time > ?) ORDER BY box_index",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        Ok(rows
            .into_iter()
            .map(|(idx, deadline, raw)| {
                let pending =
                    serde_json::from_str::<Vec<PendingChestItem>>(&raw).unwrap_or_default();
                (idx, deadline, pending)
            })
            .collect())
    }

    pub async fn collected_scene_items(
        &self,
        player: PlayerId,
    ) -> Result<Vec<(u32, bool)>, StoreError> {
        sqlx::query_as(COLLECTED_ITEMS)
            .bind(player.0)
            .fetch_all(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn scene_area_states(
        &self,
        player: PlayerId,
    ) -> Result<Vec<(u32, i32, u32)>, StoreError> {
        sqlx::query_as("SELECT area_id, state, MAX(level, 1) FROM player_areas WHERE player_id = ?")
            .bind(player.0)
            .fetch_all(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn scene_challenge_states(
        &self,
        player: PlayerId,
    ) -> Result<Vec<(String, u32, i32, u32, u32, bool)>, StoreError> {
        sqlx::query_as(
            "SELECT kind, entry_id, state, use_time, star, is_win FROM player_riddles_and_challenges WHERE player_id = ?",
        )
        .bind(player.0).fetch_all(&self.pool).await.map_err(backend)
    }

    pub async fn scene_gather_usage(
        &self,
        player: PlayerId,
        scene_id: u32,
        today: i64,
    ) -> Result<BTreeMap<u32, (u32, u32)>, StoreError> {
        let rows: Vec<(u32, u32)> = sqlx::query_as(
            "SELECT gather_type, used_count FROM player_scene_gather_type_limits
             WHERE player_id = ? AND scene_id = ? AND reset_day >= ?",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(today)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut usage = BTreeMap::new();
        for (kind, used) in rows {
            let lucky = lucky_gather_count(&self.pool, player, scene_id, kind, today).await?;
            usage.insert(kind, (used, lucky));
        }
        Ok(usage)
    }

    pub async fn load_unified_exploration(
        &self,
        player: PlayerId,
    ) -> Result<UnifiedExplorationSnapshot, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        load_unified_exploration_with_conn(&mut conn, player).await
    }

    pub async fn backfill_provable_exploration(
        &self,
        player: PlayerId,
        plan: &ProvableExplorationPlan,
    ) -> Result<(), StoreError> {
        const BACKFILL_MARKER: &str = "canonical_dmp_v3.exploration_backfill_v1";
        if plan.scenes.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool.begin().await.map_err(backend)?;
        sqlx::query("UPDATE player_areas SET level = 1 WHERE player_id = ? AND level < 1")
            .bind(player.0)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM canonical_retained_sections WHERE player_id = ? AND section = ?)",
        )
        .bind(player.0)
        .bind(BACKFILL_MARKER)
        .fetch_one(&mut *tx)
        .await
        .map_err(backend)?;
        if already {
            tx.commit().await.map_err(backend)?;
            return Ok(());
        }

        let read_section = |section: &'static str| {
            let pid = player.0;
            async move {
                sqlx::query_scalar::<_, String>(
                    "SELECT body_json FROM canonical_retained_sections WHERE player_id = ? AND section = ?",
                )
                .bind(pid)
                .bind(section)
            }
        };

        let sp_raw = read_section("m1_boot_v1_2.scene_process")
            .await
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?;
        let mut saved_process = BTreeMap::<u32, u32>::new();
        if let Some(raw) = sp_raw
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(arr) = doc.get("sceneProcessList").and_then(|v| v.as_array())
        {
            for entry in arr {
                if let (Some(sid), Some(proc)) = (
                    entry
                        .get("sceneId")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u32::try_from(n).ok()),
                    entry
                        .get("process")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u32::try_from(n).ok()),
                ) {
                    saved_process.insert(sid, proc);
                }
            }
        }

        let mut collected = BTreeSet::<u32>::new();
        for (id, _) in sqlx::query_as::<_, (u32, bool)>(COLLECTED_ITEMS)
            .bind(player.0)
            .fetch_all(&mut *tx)
            .await
            .map_err(backend)?
        {
            collected.insert(id);
        }
        if let Some(raw) = read_section("m1_boot_v1_2.collected_items")
            .await
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(arr) = doc.get("itemIds").and_then(|v| v.as_array())
        {
            for v in arr {
                if let Some(id) = v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                    collected.insert(id);
                }
            }
        }

        let mut ach_counts = BTreeMap::<u32, u32>::new();
        for (aid, cnt) in sqlx::query_as::<_, (u32, i64)>(
            "SELECT achieve_id, count FROM player_achievements WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(backend)?
        {
            let e = ach_counts.entry(aid).or_insert(0);
            *e = (*e).max(u32::try_from(cnt.max(0)).unwrap_or(u32::MAX));
        }
        if let Some(raw) = read_section("m1_boot_v1_2.ability_badges")
            .await
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(arr) = doc.get("abilityBadgeAchieves").and_then(|v| v.as_array())
        {
            for entry in arr {
                if let (Some(aid), Some(cnt)) = (
                    entry
                        .get("achieveId")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u32::try_from(n).ok()),
                    entry
                        .get("count")
                        .and_then(|v| v.as_u64())
                        .and_then(|n| u32::try_from(n).ok()),
                ) {
                    let e = ach_counts.entry(aid).or_insert(0);
                    *e = (*e).max(cnt);
                }
            }
        }
        if let Some(raw) = read_section("m1_boot_v1_2.achievement_groups")
            .await
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?
            && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(groups) = doc.get("groups").and_then(|v| v.as_object())
        {
            for group in groups.values() {
                if let Some(arr) = group
                    .get("currentGroupAchieveInfo")
                    .and_then(|v| v.get("achieveLst"))
                    .and_then(|v| v.as_array())
                {
                    for entry in arr {
                        if let (Some(aid), Some(cnt)) = (
                            entry
                                .get("achieveId")
                                .and_then(|v| v.as_u64())
                                .and_then(|n| u32::try_from(n).ok()),
                            entry
                                .get("count")
                                .and_then(|v| v.as_u64())
                                .and_then(|n| u32::try_from(n).ok()),
                        ) {
                            let e = ach_counts.entry(aid).or_insert(0);
                            *e = (*e).max(cnt);
                        }
                    }
                }
            }
        }

        // Only one-time category achievements (96 = ScenicSpot discovery, 99 = Area unlock) are
        // eligible for 100%-proof inference; repeatable 101/102 challenge counters are excluded.
        let mut scene_one_time_ach = BTreeMap::<(u32, u32), u32>::new();
        for (&aid, &(sid, cond)) in &plan.one_time_achieves {
            if let Some(&cnt) = ach_counts.get(&aid) {
                let e = scene_one_time_ach.entry((sid, cond)).or_insert(0);
                *e = (*e).max(cnt);
            }
        }

        for schema in &plan.scenes {
            let scene_id = schema.scene_id;
            let have_cols = u32::try_from(
                schema
                    .collections
                    .keys()
                    .filter(|id| collected.contains(id))
                    .count(),
            )
            .unwrap_or(0);
            let non_col_total = u32::try_from(
                schema.areas.len()
                    + schema.scenics.len()
                    + schema.challenges.len()
                    + schema.riddles.len(),
            )
            .unwrap_or(0);
            let saved = saved_process.get(&scene_id).copied().unwrap_or(0);
            let full_non_col =
                non_col_total > 0 && saved >= have_cols.saturating_add(non_col_total);
            let full_areas = full_non_col
                || (!schema.areas.is_empty()
                    && scene_one_time_ach
                        .get(&(scene_id, 99))
                        .copied()
                        .unwrap_or(0)
                        >= u32::try_from(schema.areas.len()).unwrap_or(u32::MAX));
            let full_scenics = full_non_col
                || (!schema.scenics.is_empty()
                    && scene_one_time_ach
                        .get(&(scene_id, 96))
                        .copied()
                        .unwrap_or(0)
                        >= u32::try_from(schema.scenics.len()).unwrap_or(u32::MAX));

            if full_areas {
                for area_id in &schema.areas {
                    sqlx::query(
                        "INSERT INTO player_areas (player_id, area_id, state, level)
                         VALUES (?, ?, 1, 1) ON CONFLICT (player_id, area_id) DO NOTHING",
                    )
                    .bind(player.0)
                    .bind(area_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(backend)?;
                }
            }
            if full_scenics {
                for scenic_id in &schema.scenics {
                    let voice_id = plan.scenic_voices.get(scenic_id).copied().unwrap_or(0);
                    sqlx::query(
                        "INSERT INTO player_flags
                            (player_id, battle_id, mission_type, state, finish_times, voice_id, updated_at)
                         VALUES (?, ?, 1, ?, 1, ?, 0)
                         ON CONFLICT (player_id, battle_id) DO NOTHING",
                    )
                    .bind(player.0)
                    .bind(scenic_id)
                    .bind(BATTLE_STATE_FINISH)
                    .bind(voice_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(backend)?;
                }
            }
            if full_non_col {
                for challenge_id in &schema.challenges {
                    sqlx::query(
                        "INSERT INTO player_riddles_and_challenges
                            (player_id, kind, entry_id, state, use_time, star, is_win, updated_at)
                         VALUES (?, 'challenge', ?, ?, 0, 3, TRUE, 0)
                         ON CONFLICT (player_id, kind, entry_id) DO NOTHING",
                    )
                    .bind(player.0)
                    .bind(challenge_id)
                    .bind(BATTLE_STATE_FINISH)
                    .execute(&mut *tx)
                    .await
                    .map_err(backend)?;
                }
                for riddle_id in &schema.riddles {
                    sqlx::query(
                        "INSERT INTO player_riddles_and_challenges
                            (player_id, kind, entry_id, state, use_time, star, is_win, updated_at)
                         VALUES (?, 'riddle', ?, ?, 0, 0, TRUE, 0)
                         ON CONFLICT (player_id, kind, entry_id) DO NOTHING",
                    )
                    .bind(player.0)
                    .bind(riddle_id)
                    .bind(BATTLE_STATE_FINISH)
                    .execute(&mut *tx)
                    .await
                    .map_err(backend)?;
                }
            }
        }

        sqlx::query(
            "INSERT INTO canonical_retained_sections (player_id, section, body_json)
             VALUES (?, ?, ?) ON CONFLICT (player_id, section) DO NOTHING",
        )
        .bind(player.0)
        .bind(BACKFILL_MARKER)
        .bind(r#"{"version":1,"applied":true}"#)
        .execute(&mut *tx)
        .await
        .map_err(backend)?;
        tx.commit().await.map_err(backend)?;
        Ok(())
    }
}

fn moon_from_row(r: &SqliteRow) -> Result<MoonEntryRow, StoreError> {
    Ok(MoonEntryRow {
        entry_id: col(r, "entry_id")?,
        scene_id: col(r, "scene_id")?,
        interacted: col(r, "interacted")?,
        data: json(r, "data_json")?,
    })
}

impl ExplorationReader for SqliteStore {
    async fn completed_challenge_times(
        &self,
        player: PlayerId,
    ) -> Result<Vec<(u32, u32)>, StoreError> {
        sqlx::query_as(
            "SELECT entry_id, best_time_ms FROM player_riddles_and_challenges
             WHERE player_id = ? AND kind = 'challenge' AND best_time_ms IS NOT NULL
             ORDER BY entry_id",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }

    async fn list_area_achieves(
        &self,
        player: PlayerId,
        achieve_ids: &[u32],
    ) -> Result<Vec<(u32, u64)>, StoreError> {
        if achieve_ids.is_empty() {
            return Ok(Vec::new());
        }
        let wanted: BTreeSet<u32> = achieve_ids.iter().copied().collect();
        let rows =
            sqlx::query("SELECT achieve_id, count FROM player_achievements WHERE player_id = ?")
                .bind(player.0)
                .fetch_all(&self.pool)
                .await
                .map_err(backend)?;
        let mut out = Vec::new();
        for r in rows {
            let id: u32 = col(&r, "achieve_id")?;
            if wanted.contains(&id) {
                out.push((id, col::<i64>(&r, "count")?.max(0) as u64));
            }
        }
        Ok(out)
    }

    async fn load_moon_info(
        &self,
        player: PlayerId,
        scene_id: u32,
    ) -> Result<(Vec<u32>, Vec<MoonEntryRow>), StoreError> {
        let rows = sqlx::query(
            "SELECT kind, entry_id, scene_id, interacted, data_json
             FROM player_moons_and_voice_regions
             WHERE player_id = ? AND scene_id = ? AND kind IN ('moon', 'emotion_moon')
             ORDER BY entry_id",
        )
        .bind(player.0)
        .bind(scene_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let mut moons = Vec::new();
        let mut emotions = Vec::new();
        for r in rows {
            let kind: String = col(&r, "kind")?;
            if kind == "moon" {
                moons.push(col(&r, "entry_id")?);
            } else {
                emotions.push(moon_from_row(&r)?);
            }
        }
        Ok((moons, emotions))
    }
}

impl ExplorationRepository for SqliteRepository {
    async fn recorded_collection_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM player_collected_items WHERE player_id = ? AND item_id = ?)")
            .bind(player.0).bind(item_id).fetch_one(&mut *self.0).await.map_err(backend)
    }

    async fn load_unlocked_item_ids(
        &mut self,
        player: PlayerId,
    ) -> Result<std::collections::BTreeSet<u32>, StoreError> {
        let rows: Vec<u32> = sqlx::query_scalar(
            "SELECT DISTINCT config_id FROM player_items_instanced
             WHERE player_id = ?1 AND lower(gear_category) IN ('weapon', 'armor')
             UNION
             SELECT DISTINCT item_id FROM player_collected_items WHERE player_id = ?1
             UNION
             SELECT DISTINCT item_id FROM player_temp_pack WHERE player_id = ?1
             UNION
             SELECT DISTINCT item_id FROM player_items_stackable WHERE player_id = ?1 AND count > 0",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn record_collected_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT OR IGNORE INTO player_collected_items (player_id, item_id) VALUES (?, ?)",
        )
        .bind(player.0)
        .bind(item_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }
    async fn player_scene_id(&mut self, player: PlayerId) -> Result<u32, StoreError> {
        player_scene_id(self, player).await
    }
    async fn player_world_level(&mut self, player: PlayerId) -> Result<u32, StoreError> {
        sqlx::query_scalar("SELECT world_level_wire FROM players WHERE player_id = ?")
            .bind(player.0)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?
            .ok_or(StoreError::MissingPlayer)
    }

    async fn load_challenge_or_riddle(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> Result<Option<ChallengeRiddleRow>, StoreError> {
        let row = sqlx::query(
            "SELECT entry_id, state, use_time, star, is_win, best_time_ms, last_star
             FROM player_riddles_and_challenges
             WHERE player_id = ? AND kind = ? AND entry_id = ?",
        )
        .bind(player.0)
        .bind(kind)
        .bind(entry_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(ChallengeRiddleRow {
                entry_id: col(&r, "entry_id")?,
                state: col(&r, "state")?,
                last_time: ChallengeDurationMs::from_wire(col(&r, "use_time")?),
                best_time: col::<Option<u32>>(&r, "best_time_ms")?
                    .map(ChallengeDurationMs::from_wire),
                last_star: col(&r, "last_star")?,
                star: col(&r, "star")?,
                is_win: col(&r, "is_win")?,
            })
        })
        .transpose()
    }

    async fn upsert_challenge_or_riddle(
        &mut self,
        player: PlayerId,
        kind: &str,
        row: &ChallengeRiddleRow,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_riddles_and_challenges
                (player_id, kind, entry_id, state, use_time, star, is_win, updated_at, best_time_ms, last_star)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, kind, entry_id) DO UPDATE SET
                state = excluded.state,
                use_time = excluded.use_time,
                star = excluded.star,
                is_win = excluded.is_win,
                best_time_ms = excluded.best_time_ms,
                last_star = excluded.last_star,
                updated_at = excluded.updated_at",
        )
        .bind(player.0)
        .bind(kind)
        .bind(row.entry_id)
        .bind(row.state)
        .bind(row.last_time.wire())
        .bind(row.star)
        .bind(row.is_win)
        .bind(now_secs)
        .bind(row.best_time.map(ChallengeDurationMs::wire))
        .bind(row.last_star)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_collection(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> Result<Option<CollectionItemRow>, StoreError> {
        let row = sqlx::query(
            "SELECT collection_type, item_id, rewarded
             FROM player_collections WHERE player_id = ? AND item_id = ?",
        )
        .bind(player.0)
        .bind(item_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(CollectionItemRow {
                collection_type: col(&r, "collection_type")?,
                item_id: col(&r, "item_id")?,
                rewarded: col(&r, "rewarded")?,
            })
        })
        .transpose()
    }

    async fn collected_items(&mut self, player: PlayerId) -> Result<Vec<(u32, bool)>, StoreError> {
        sqlx::query_as(COLLECTED_ITEMS)
            .bind(player.0)
            .fetch_all(&mut *self.0)
            .await
            .map_err(backend)
    }

    async fn upsert_collection(
        &mut self,
        player: PlayerId,
        row: &CollectionItemRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_collections (player_id, collection_type, item_id, rewarded)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, item_id) DO UPDATE SET
                collection_type = excluded.collection_type,
                rewarded = excluded.rewarded",
        )
        .bind(player.0)
        .bind(row.collection_type)
        .bind(row.item_id)
        .bind(row.rewarded)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn next_dynamic_treasure_box_index(
        &mut self,
        player: PlayerId,
    ) -> Result<u32, StoreError> {
        let max_idx: Option<u32> = sqlx::query_scalar(
            "SELECT MAX(box_index) FROM player_treasure_boxes
             WHERE player_id=? AND loc_type=0 AND box_type=1",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        max_idx
            .unwrap_or(1_000_000)
            .checked_add(1)
            .ok_or(StoreError::InvalidSceneRequest)
    }

    async fn riddle_boxes_today(&mut self, player: PlayerId, day: i64) -> Result<u32, StoreError> {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_treasure_boxes
             WHERE player_id=? AND loc_type=0 AND box_type=1
               AND json_extract(dynamic_json,'$.kind')='riddle'
               AND json_extract(dynamic_json,'$.reward_day')=?",
        )
        .bind(player.0)
        .bind(day)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn insert_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        monster_index: u32,
        monster_id: u32,
        slots: &[Option<PendingChestItem>],
    ) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar("INSERT INTO player_floor_drops(player_id,run_id,monster_index,monster_id,slots_json)
             VALUES(?,?,?,?,?) ON CONFLICT(player_id,run_id,monster_index) DO NOTHING RETURNING drop_index")
            .bind(player.0).bind(run).bind(monster_index).bind(monster_id)
            .bind(serde_json::to_string(slots).map_err(backend)?)
            .fetch_optional(&mut *self.0).await.map_err(backend)
    }

    async fn insert_overworld_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        monster_index: u32,
        monster_id: u32,
        slots: &[Option<PendingChestItem>],
    ) -> Result<Option<u32>, StoreError> {
        let slots_json = serde_json::to_string(slots).map_err(backend)?;
        if monster_index == 0 {
            let key = next_overworld_drop_monster_index(&mut self.0, player, run).await?;
            return sqlx::query_scalar(
                "INSERT INTO player_floor_drops(player_id,run_id,monster_index,monster_id,slots_json)
                 VALUES(?,?,?,?,?) RETURNING drop_index",
            )
            .bind(player.0)
            .bind(run)
            .bind(key)
            .bind(monster_id)
            .bind(&slots_json)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend);
        }
        if let Some(drop_index) = sqlx::query_scalar(
            "INSERT INTO player_floor_drops(player_id,run_id,monster_index,monster_id,slots_json)
             VALUES(?,?,?,?,?) ON CONFLICT(player_id,run_id,monster_index) DO NOTHING RETURNING drop_index",
        )
        .bind(player.0)
        .bind(run)
        .bind(monster_index)
        .bind(monster_id)
        .bind(&slots_json)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?
        {
            return Ok(Some(drop_index));
        }
        let existing_raw: Option<String> = sqlx::query_scalar(
            "SELECT slots_json FROM player_floor_drops WHERE player_id=? AND run_id=? AND monster_index=?",
        )
        .bind(player.0)
        .bind(run)
        .bind(monster_index)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        let already_collected = existing_raw
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Vec<Option<PendingChestItem>>>(raw).ok())
            .is_some_and(|existing_slots| existing_slots.iter().all(Option::is_none));
        if !already_collected {
            return Ok(None);
        }
        let key = next_overworld_drop_monster_index(&mut self.0, player, run).await?;
        sqlx::query_scalar(
            "INSERT INTO player_floor_drops(player_id,run_id,monster_index,monster_id,slots_json)
             VALUES(?,?,?,?,?) RETURNING drop_index",
        )
        .bind(player.0)
        .bind(run)
        .bind(key)
        .bind(monster_id)
        .bind(&slots_json)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        index: u32,
    ) -> Result<Option<Vec<Option<PendingChestItem>>>, StoreError> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT slots_json FROM player_floor_drops
             WHERE player_id=? AND run_id=? AND drop_index=?",
        )
        .bind(player.0)
        .bind(run)
        .bind(index)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        raw.as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(backend)
    }

    async fn save_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        index: u32,
        slots: &[Option<PendingChestItem>],
    ) -> Result<(), StoreError> {
        let changed = sqlx::query(
            "UPDATE player_floor_drops SET slots_json=?
             WHERE player_id=? AND run_id=? AND drop_index=?",
        )
        .bind(serde_json::to_string(slots).map_err(backend)?)
        .bind(player.0)
        .bind(run)
        .bind(index)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if changed.rows_affected() != 1 {
            return Err(StoreError::InvalidSceneRequest);
        }
        Ok(())
    }

    async fn record_dungeon_coin(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
        index: u32,
    ) -> Result<bool, StoreError> {
        use lh_application::handlers::combat_and_dungeon::CombatDungeonRepository;
        let Some(mut dungeon) = self.load_dungeon_tx(player, dungeon_id).await? else {
            return Err(StoreError::InvalidSceneRequest);
        };
        if dungeon.coins.contains(&index) {
            return Ok(false);
        }
        dungeon.coins.push(index);
        self.upsert_dungeon(player, &dungeon).await?;
        Ok(true)
    }

    async fn gameplay_reward_attempt(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        reward_id: u32,
    ) -> Result<Option<GameplayRewardAttempt>, StoreError> {
        let row: Option<(String, u32, u32, bool)> = sqlx::query_as(
            "SELECT attempt_id,pool_id,quantity,consumed FROM player_gameplay_reward_attempts
             WHERE player_id=? AND scene_id=? AND channel_id=? AND reward_id=?
               AND source_kind='minigame' AND source_id>0",
        )
        .bind(player.0)
        .bind(room.scene_id)
        .bind(room.channel_id)
        .bind(reward_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(row.map(
            |(attempt_id, pool_id, quantity, consumed)| GameplayRewardAttempt {
                attempt_id,
                pool_id,
                quantity,
                consumed,
            },
        ))
    }

    async fn consume_gameplay_reward(
        &mut self,
        player: PlayerId,
        attempt_id: &str,
    ) -> Result<(), StoreError> {
        let changed = sqlx::query(
            "UPDATE player_gameplay_reward_attempts SET consumed=1
             WHERE player_id=? AND attempt_id=? AND consumed=0",
        )
        .bind(player.0)
        .bind(attempt_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if changed.rows_affected() != 1 {
            return Err(StoreError::InvalidSceneRequest);
        }
        Ok(())
    }

    async fn active_chest_run(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<lh_application::dungeon_chest::ChestRun>, StoreError> {
        use lh_application::handlers::combat_and_dungeon::CombatDungeonRepository;
        let active = self.load_active_dungeon(player).await?;
        Ok(active.and_then(|a| {
            Some(lh_application::dungeon_chest::ChestRun {
                dungeon_id: a.dungeon_id,
                run_id: a.run_id?,
                cleared: a.phase == lh_domain::combat::DungeonPhase::Cleared,
                fee_paid: a.chest_fee_paid,
                reward_rate: a.reward_rate.clamp(1, 3),
                dungeon_finish_granted_pool: a.dungeon_finish_granted_pool,
            })
        }))
    }

    async fn mark_chest_fee_paid(
        &mut self,
        player: PlayerId,
        run_id: &str,
    ) -> Result<(), StoreError> {
        let changed=sqlx::query("UPDATE player_active_dungeon SET chest_fee_paid=1 WHERE player_id=? AND run_id=? AND chest_fee_paid=0")
            .bind(player.0).bind(run_id).execute(&mut *self.0).await.map_err(backend)?;
        if changed.rows_affected() != 1 {
            return Err(StoreError::InvalidSceneRequest);
        }
        Ok(())
    }

    async fn mark_dungeon_secret_box_opened(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_dungeons (
                player_id, dungeon_id, all_task_finished, enter_times, exit_times, finish_times,
                last_finish_time, last_enter_time, task_finish_reward, star_reward, best_star,
                coins_json, monsters_json, char1, char2, char3, pos_json, rot_json, is_open_secret_box
             ) VALUES (?, ?, 0, 0, 0, 0, 0, 0, 0, 0, 0, '[]', '[]', 0, 0, 0, '{}', '{}', 1)
             ON CONFLICT (player_id, dungeon_id) DO UPDATE SET is_open_secret_box = 1",
        )
        .bind(player.0)
        .bind(dungeon_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn remember_chest_view(
        &mut self,
        player: PlayerId,
        session: &str,
        run_id: &str,
        box_index: u32,
        remaining: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO dungeon_chest_views VALUES(?,?,?,?,?)
            ON CONFLICT(player_id,session_key,run_id,box_index) DO UPDATE SET remaining_count=excluded.remaining_count")
            .bind(player.0).bind(session).bind(run_id).bind(box_index).bind(remaining)
            .execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn chest_view_count(
        &mut self,
        player: PlayerId,
        session: &str,
        run_id: &str,
        box_index: u32,
    ) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT remaining_count FROM dungeon_chest_views
            WHERE player_id=? AND session_key=? AND run_id=? AND box_index=?",
        )
        .bind(player.0)
        .bind(session)
        .bind(run_id)
        .bind(box_index)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn load_treasure_box(
        &mut self,
        player: PlayerId,
        scope_id: u32,
        loc_type: i32,
        box_type: i32,
        box_index: u32,
    ) -> Result<Option<TreasureBoxRow>, StoreError> {
        let row = sqlx::query(
            "SELECT loc_type, box_type, box_index, opened, picked_mask, next_refresh_time, pending_items_json, run_id, dynamic_json
             FROM player_treasure_boxes
             WHERE player_id = ?1 AND scope_id = ?2 AND loc_type = ?3 AND box_index = ?5
               AND (box_type = ?4 OR (?2 > 0 AND ?3 = 0 AND ?4 = 0 AND box_type = 1))
             ORDER BY box_type LIMIT 1",
        )
        .bind(player.0)
        .bind(scope_id)
        .bind(loc_type)
        .bind(box_type)
        .bind(box_index)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            let pending_items: Vec<PendingChestItem> = json(&r, "pending_items_json")?;
            Ok(TreasureBoxRow {
                run_id: col(&r, "run_id")?,
                dynamic: col::<Option<String>>(&r, "dynamic_json")?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()
                    .map_err(backend)?,
                scope_id,
                loc_type: col(&r, "loc_type")?,
                box_type: col(&r, "box_type")?,
                box_index: col(&r, "box_index")?,
                opened: col(&r, "opened")?,
                picked_mask: col::<i64>(&r, "picked_mask")?.max(0) as u64,
                next_refresh_time: col(&r, "next_refresh_time")?,
                pending_items,
            })
        })
        .transpose()
    }

    async fn upsert_treasure_box(
        &mut self,
        player: PlayerId,
        row: &TreasureBoxRow,
    ) -> Result<(), StoreError> {
        let pending_json = serde_json::to_string(&row.pending_items).map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_treasure_boxes
                (player_id, scope_id, loc_type, box_type, box_index, opened, picked_mask, next_refresh_time, pending_items_json, run_id, dynamic_json)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, scope_id, loc_type, box_type, box_index) DO UPDATE SET
                opened = excluded.opened,
                picked_mask = excluded.picked_mask,
                next_refresh_time = excluded.next_refresh_time,
                pending_items_json = excluded.pending_items_json,
                run_id = excluded.run_id,
                dynamic_json = excluded.dynamic_json",
        )
        .bind(player.0)
        .bind(row.scope_id)
        .bind(row.loc_type)
        .bind(row.box_type)
        .bind(row.box_index)
        .bind(row.opened)
        .bind(i64::try_from(row.picked_mask).unwrap_or(i64::MAX))
        .bind(row.next_refresh_time)
        .bind(pending_json)
        .bind(&row.run_id)
        .bind(row.dynamic.as_ref().map(serde_json::to_string).transpose().map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_gather_limit(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        gather_type: u32,
        today: i64,
    ) -> Result<GatherLimitRow, StoreError> {
        let row: Option<(u32, i64, i64)> = sqlx::query_as(
            "SELECT used_count, last_recover_at, reset_day FROM player_scene_gather_type_limits
             WHERE player_id = ? AND scene_id = ? AND gather_type = ? AND reset_day >= ?",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(gather_type)
        .bind(today)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        let (used_count, last_recover_at, reset_day) = row.unwrap_or((0, 0, today));
        let lucky_count =
            lucky_gather_count(&mut *self.0, player, scene_id, gather_type, today).await?;
        Ok(GatherLimitRow {
            scene_id,
            gather_type,
            reset_day,
            used_count,
            lucky_count,
            last_recover_at,
        })
    }

    async fn save_gather_limit(
        &mut self,
        player: PlayerId,
        row: &GatherLimitRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_scene_gather_type_limits
                (player_id, scene_id, gather_type, reset_day, used_count, last_recover_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, scene_id, gather_type) DO UPDATE SET
                reset_day = excluded.reset_day,
                used_count = excluded.used_count,
                last_recover_at = excluded.last_recover_at",
        )
        .bind(player.0)
        .bind(row.scene_id)
        .bind(row.gather_type)
        .bind(row.reset_day)
        .bind(row.used_count)
        .bind(row.last_recover_at)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if row.lucky_count > 0 {
            sqlx::query(
                "INSERT INTO player_gather_limits
                    (player_id, scope_kind, scope_id, reset_day, used_count, last_recover_at)
                 VALUES (?, 'group', ?, ?, ?, ?)
                 ON CONFLICT (player_id, scope_kind, scope_id) DO UPDATE SET
                    reset_day = excluded.reset_day,
                    used_count = excluded.used_count,
                    last_recover_at = excluded.last_recover_at",
            )
            .bind(player.0)
            .bind(lucky_gather_scope(row.scene_id, row.gather_type))
            .bind(row.reset_day)
            .bind(row.lucky_count)
            .bind(row.last_recover_at)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }

    async fn load_area(
        &mut self,
        player: PlayerId,
        area_id: u32,
    ) -> Result<Option<AreaRow>, StoreError> {
        let row = sqlx::query(
            "SELECT area_id, state, level FROM player_areas WHERE player_id = ? AND area_id = ?",
        )
        .bind(player.0)
        .bind(area_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(AreaRow {
                area_id: col(&r, "area_id")?,
                state: col(&r, "state")?,
                level: col::<u32>(&r, "level")?.max(1),
            })
        })
        .transpose()
    }

    async fn upsert_area(&mut self, player: PlayerId, row: &AreaRow) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_areas (player_id, area_id, state, level)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, area_id) DO UPDATE SET
                state = excluded.state,
                level = excluded.level",
        )
        .bind(player.0)
        .bind(row.area_id)
        .bind(row.state)
        .bind(row.level.max(1))
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> Result<Option<MoonEntryRow>, StoreError> {
        let row = sqlx::query(
            "SELECT entry_id, scene_id, interacted, data_json
             FROM player_moons_and_voice_regions
             WHERE player_id = ? AND kind = ? AND entry_id = ?",
        )
        .bind(player.0)
        .bind(kind)
        .bind(entry_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.as_ref().map(moon_from_row).transpose()
    }

    async fn upsert_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        row: &MoonEntryRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_moons_and_voice_regions
                (player_id, kind, entry_id, scene_id, interacted, data_json)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, kind, entry_id) DO UPDATE SET
                scene_id = excluded.scene_id,
                interacted = excluded.interacted,
                data_json = excluded.data_json",
        )
        .bind(player.0)
        .bind(kind)
        .bind(row.entry_id)
        .bind(row.scene_id)
        .bind(row.interacted)
        .bind(serde_json::to_string(&row.data).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn delete_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM player_moons_and_voice_regions
             WHERE player_id = ? AND kind = ? AND entry_id = ?",
        )
        .bind(player.0)
        .bind(kind)
        .bind(entry_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn prune_expired_moon_spots_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM player_moon_spots
             WHERE scene_id = ? AND channel_id = ? AND expire_time > 0 AND expire_time <= ?",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_player_moon_spots_in_room_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<Vec<MoonSpotRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT player_id, scene_id, channel_id, spot_id, instance_id,
                    pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                    create_time, expire_time
             FROM player_moon_spots
             WHERE player_id = ? AND scene_id = ? AND channel_id = ?
               AND (expire_time = 0 OR expire_time > ?)
             ORDER BY instance_id",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.iter().map(moon_spot_from_row).collect()
    }

    async fn upsert_moon_spot_tx(&mut self, row: &MoonSpotRow) -> Result<u32, StoreError> {
        let instance_id = if row.instance_id > 0 {
            row.instance_id
        } else {
            let next_id: u32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(instance_id), 0) + 1
                 FROM player_moon_spots
                 WHERE player_id = ? AND scene_id = ? AND channel_id = ?",
            )
            .bind(row.player_id)
            .bind(row.scene_id)
            .bind(row.channel_id)
            .fetch_one(&mut *self.0)
            .await
            .map_err(backend)?;
            next_id.max(1)
        };
        sqlx::query(
            "INSERT INTO player_moon_spots (
                 player_id, scene_id, channel_id, spot_id, instance_id,
                 pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                 create_time, expire_time
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, scene_id, channel_id, instance_id) DO UPDATE SET
                 spot_id = excluded.spot_id,
                 pos_x = excluded.pos_x, pos_y = excluded.pos_y, pos_z = excluded.pos_z, pos_dp = excluded.pos_dp,
                 rot_x = excluded.rot_x, rot_y = excluded.rot_y, rot_z = excluded.rot_z, rot_dp = excluded.rot_dp,
                 create_time = excluded.create_time, expire_time = excluded.expire_time",
        )
        .bind(row.player_id)
        .bind(row.scene_id)
        .bind(row.channel_id)
        .bind(row.spot_id)
        .bind(instance_id)
        .bind(row.pos_x)
        .bind(row.pos_y)
        .bind(row.pos_z)
        .bind(row.pos_dp)
        .bind(row.rot_x)
        .bind(row.rot_y)
        .bind(row.rot_z)
        .bind(row.rot_dp)
        .bind(row.create_time)
        .bind(row.expire_time)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(instance_id)
    }

    async fn move_moon_spot_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        instance_id: u32,
        pos: [i32; 3],
        pos_dp: i32,
        rot: [i32; 3],
        rot_dp: i32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "UPDATE player_moon_spots
             SET pos_x = ?, pos_y = ?, pos_z = ?, pos_dp = ?,
                 rot_x = ?, rot_y = ?, rot_z = ?, rot_dp = ?
             WHERE player_id = ? AND scene_id = ? AND channel_id = ? AND instance_id = ?",
        )
        .bind(pos[0])
        .bind(pos[1])
        .bind(pos[2])
        .bind(pos_dp)
        .bind(rot[0])
        .bind(rot[1])
        .bind(rot[2])
        .bind(rot_dp)
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn delete_moon_spot_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        instance_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "DELETE FROM player_moon_spots
             WHERE player_id = ? AND scene_id = ? AND channel_id = ? AND instance_id = ?",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .bind(instance_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn archaeology_evidence(
        &mut self,
        player: PlayerId,
    ) -> Result<lh_application::archaeology::Evidence, StoreError> {
        archaeology_evidence(self.0.as_mut(), player).await
    }

    async fn insert_treasure_illustration(
        &mut self,
        player: PlayerId,
        archaeology_type: i32,
        kind: &str,
        entry_id: u32,
    ) -> Result<bool, StoreError> {
        // Schema 0010 CHECK constraint allows ('book','treasure','utensil','shovel','achieve');
        // store archaeology_type=3 ('furniture') under 'treasure' without altering PK (player_id, 3, kind, entry_id).
        let db_kind = if kind == "furniture" {
            "treasure"
        } else {
            kind
        };
        let res = sqlx::query(
            "INSERT INTO player_treasure_illustrations
                (player_id, archaeology_type, kind, entry_id)
             VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(player.0)
        .bind(archaeology_type)
        .bind(db_kind)
        .bind(entry_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_rewarded_treasure_achieves(
        &mut self,
        player: PlayerId,
        archaeology_type: i32,
    ) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT entry_id FROM player_treasure_illustrations
             WHERE player_id = ? AND archaeology_type = ? AND kind = 'achieve'
             ORDER BY entry_id",
        )
        .bind(player.0)
        .bind(archaeology_type)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn list_temp_pack(&mut self, player: PlayerId) -> Result<Vec<TempPackEntry>, StoreError> {
        load_temp_pack_with_conn(&mut self.0, player).await
    }

    async fn upsert_temp_pack_slot(
        &mut self,
        player: PlayerId,
        entry: &TempPackEntry,
    ) -> Result<(), StoreError> {
        upsert_temp_pack_slot_with_conn(&mut self.0, player, entry).await
    }

    async fn battle_bag_capacity_inputs(
        &mut self,
        player: PlayerId,
    ) -> Result<(Vec<(u32, u32)>, Vec<(u32, Vec<u32>)>), StoreError> {
        load_battle_bag_capacity_inputs(&mut self.0, player).await
    }

    async fn treasure_dig_last_time(
        &mut self,
        player: PlayerId,
        shovel_id: u32,
    ) -> Result<i64, StoreError> {
        let last: Option<i64> = sqlx::query_scalar(
            "SELECT last_dig_time FROM player_treasure_dig_cooldowns
             WHERE player_id = ? AND shovel_id = ?",
        )
        .bind(player.0)
        .bind(shovel_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(last.unwrap_or(0))
    }

    async fn save_treasure_dig_time(
        &mut self,
        player: PlayerId,
        shovel_id: u32,
        now: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_treasure_dig_cooldowns (player_id, shovel_id, last_dig_time)
             VALUES (?, ?, ?)
             ON CONFLICT (player_id, shovel_id) DO UPDATE SET last_dig_time = excluded.last_dig_time",
        )
        .bind(player.0)
        .bind(shovel_id)
        .bind(now)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn increment_gather_life_achieve(
        &mut self,
        player: PlayerId,
        item_id: u32,
        delta: u32,
    ) -> Result<u32, StoreError> {
        sqlx::query_scalar(
            "INSERT INTO player_life_achieves (player_id, life_type, achieve_id, count, rewarded)
             VALUES (?, 6, ?, ?, FALSE)
             ON CONFLICT (player_id, life_type, achieve_id) DO UPDATE SET
                 count = count + excluded.count
             RETURNING count",
        )
        .bind(player.0)
        .bind(item_id)
        .bind(delta)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn load_normal_chest_daily_opens(
        &mut self,
        player: PlayerId,
        today: i64,
    ) -> Result<u32, StoreError> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT value FROM player_archive_kv WHERE player_id=? AND key='normal_chest_daily_opens'",
        )
        .bind(player.0)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(raw
            .as_deref()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .filter(|v| v.get("day").and_then(serde_json::Value::as_i64) == Some(today))
            .and_then(|v| v.get("count").and_then(serde_json::Value::as_u64))
            .and_then(|c| u32::try_from(c).ok())
            .unwrap_or(0))
    }

    async fn increment_normal_chest_daily_opens(
        &mut self,
        player: PlayerId,
        today: i64,
        now_ms: i64,
    ) -> Result<(), StoreError> {
        let cur = self.load_normal_chest_daily_opens(player, today).await?;
        let val = serde_json::json!({ "day": today, "count": cur.saturating_add(1) }).to_string();
        sqlx::query(
            "INSERT INTO player_archive_kv (player_id,key,value,updated_utc)
             VALUES (?,'normal_chest_daily_opens',?,strftime('%Y-%m-%dT%H:%M:%fZ',CAST(? AS REAL)/1000,'unixepoch'))
             ON CONFLICT (player_id,key) DO UPDATE SET value=excluded.value,updated_utc=excluded.updated_utc",
        )
        .bind(player.0)
        .bind(val)
        .bind(now_ms)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }
}

fn moon_spot_from_row(r: &SqliteRow) -> Result<MoonSpotRow, StoreError> {
    Ok(MoonSpotRow {
        player_id: col(r, "player_id")?,
        scene_id: col(r, "scene_id")?,
        channel_id: col(r, "channel_id")?,
        spot_id: col(r, "spot_id")?,
        instance_id: col(r, "instance_id")?,
        pos_x: col(r, "pos_x")?,
        pos_y: col(r, "pos_y")?,
        pos_z: col(r, "pos_z")?,
        pos_dp: col(r, "pos_dp")?,
        rot_x: col(r, "rot_x")?,
        rot_y: col(r, "rot_y")?,
        rot_z: col(r, "rot_z")?,
        rot_dp: col(r, "rot_dp")?,
        create_time: col(r, "create_time")?,
        expire_time: col(r, "expire_time")?,
    })
}
