use crate::{SqliteStore, backend};
use lh_application::{
    boot::{BootReader, Query, SUPPLY_TOKEN, SavedBoot},
    ports::StoreError,
};
use lh_types::PlayerId;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

impl BootReader for SqliteStore {
    async fn boot_state(&self, player: PlayerId, query: Query) -> Result<SavedBoot, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let mut saved = SavedBoot::default();
        let id = player.0;
        if !matches!(query, Query::Posters | Query::Gacha) {
            saved.body = sqlx::query_scalar(
                "SELECT body_json FROM canonical_retained_sections WHERE player_id = ? AND section = ?",
            )
            .bind(id)
            .bind(query.section())
            .fetch_optional(&mut *tx)
            .await
            .map_err(backend)?;
        }
        match query {
            Query::Ability => {
                saved.ability_nodes = sqlx::query_as(
                    "SELECT node_id, level FROM player_ability_nodes WHERE player_id = ? ORDER BY node_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
            }
            Query::Posters => {
                saved.poster_configs = sqlx::query_scalar(
                    "SELECT config_id FROM player_items_instanced WHERE player_id = ? AND lower(gear_category) = 'poster' ORDER BY instance_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
            }
            Query::WorldAchievements => {
                saved.world_max = sqlx::query_scalar(
                    "SELECT max_unlocked_world_level_wire FROM players WHERE player_id = ?",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
                let claimed: Vec<u32> = sqlx::query_scalar(
                    "SELECT achieve_id FROM player_achievements WHERE player_id = ?1 AND rewarded = TRUE",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                saved.rewarded_achieves = claimed.into_iter().collect();
            }
            Query::Supply => {
                saved.supply_unlocked = sqlx::query_scalar(
                    "SELECT EXISTS (
                        SELECT 1 FROM player_unlock_functions WHERE player_id = ? AND function_id = ?
                        UNION ALL SELECT 1 FROM player_items_stackable WHERE player_id = ? AND item_id = ? AND count > 0
                    )",
                )
                .bind(id)
                .bind(SUPPLY_TOKEN)
                .bind(id)
                .bind(SUPPLY_TOKEN)
                .fetch_one(&mut *tx)
                .await
                .map_err(backend)?;
                let row: Option<(String, i64)> = sqlx::query_as(
                    "SELECT box_state, next_reward_time FROM player_supply_box WHERE player_id = ?",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
                if let Some((box_state, next_reward_time)) = row {
                    saved.body = Some(if box_state == "scheduled" {
                        json!({"state":"known","box_state":"scheduled","nextRewardTime":next_reward_time}).to_string()
                    } else {
                        json!({"state":"known","box_state":box_state}).to_string()
                    });
                }
            }
            Query::Gacha => {
                let rows = sqlx::query(
                    "SELECT pity_key, pity_count, sr_pity_count, big_guarantee_active
                     FROM player_gacha_pity WHERE player_id = ? ORDER BY pity_key",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                saved.gacha_pity = rows
                    .into_iter()
                    .map(crate::gacha::row_to_pity)
                    .collect::<Result<Vec<_>, _>>()?;
                saved.gacha_banners = sqlx::query(
                    "SELECT * FROM player_banner_state WHERE player_id=? ORDER BY gacha_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?
                .into_iter()
                .map(crate::gacha::row_to_banner)
                .collect::<Result<Vec<_>, _>>()?;
            }
            Query::Life(kind) if (1..=6).contains(&kind) => {
                let lt = u32::try_from(kind).unwrap_or(1);
                let prof: Option<(u32, u32)> = sqlx::query_as(
                    "SELECT level, proficiency FROM player_life_professions WHERE player_id = ? AND life_type = ?",
                )
                .bind(id)
                .bind(lt)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
                let skills: Vec<(u32, u32, i64)> = sqlx::query_as(
                    "SELECT skill_id, level, start_study_time FROM player_life_skills
                     WHERE player_id = ? AND life_type = ? ORDER BY skill_id",
                )
                .bind(id)
                .bind(lt)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                saved.life_achieves = crate::life::list_achieves_conn(&mut *tx, player, lt).await?;
                if prof.is_some() || !skills.is_empty() || !saved.life_achieves.is_empty() {
                    saved.body = merge_life_boot(saved.body.as_deref(), kind, prof, &skills);
                }
            }
            Query::Wish(owner) if owner == id => {
                if let Some(rows) = crate::wish_list::load_edited(&mut *tx, player).await? {
                    saved.body = crate::wish_list::merge_boot(saved.body.as_deref(), player, &rows);
                }
            }
            Query::Explore => {
                let dispatches = crate::companions::list_dispatches_conn(&mut *tx, player).await?;
                if !dispatches.is_empty() {
                    saved.body = merge_explore_boot(saved.body.as_deref(), &dispatches);
                }
            }
            Query::SelfInterval => {
                saved.historical_exploration = sqlx::query_scalar(
                    "SELECT EXISTS (
                        SELECT 1 FROM canonical_retained_sections WHERE player_id = ? AND section = 'exploration'
                    )",
                )
                .bind(id)
                .fetch_one(&mut *tx)
                .await
                .map_err(backend)?;
                let interval = crate::companions::load_interval_conn(&mut *tx, player).await?;
                // A row of this server is newer than the section it was once imported from.
                if interval.explore_id > 0 || interval.interval_id > 0 {
                    let (name, head): (String, u32) = sqlx::query_as(
                        "SELECT player_name, head_id FROM players WHERE player_id = ?",
                    )
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(backend)?;
                    saved.body = Some(interval_boot(&interval, player, &name, head));
                }
            }
            Query::Mail => {
                let mails = crate::account_social::list_mails_conn(&mut *tx, player).await?;
                if !mails.is_empty() {
                    saved.body = merge_mails_boot(saved.body.as_deref(), &mails);
                }
            }
            Query::Manual => {
                let rows: Vec<(u32, i32, Option<u32>)> = sqlx::query_as(
                    "SELECT flag_id, status, dungeon_task_finish_num FROM player_manual_flags WHERE player_id = ? ORDER BY flag_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                if !rows.is_empty() {
                    saved.body = merge_manual_flags(saved.body.as_deref(), &rows);
                }
                let finished: Vec<u32> = sqlx::query_scalar(
                    "SELECT achieve_id FROM player_achievements WHERE player_id = ? AND finished = TRUE",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                saved.finished_achieves = finished.into_iter().collect();
            }
            Query::Items => {
                let rows: Vec<u32> = sqlx::query_scalar(
                    "SELECT item_id FROM player_collected_items WHERE player_id = ?1
                     UNION SELECT item_id FROM player_collections WHERE player_id = ?1 ORDER BY item_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                if !rows.is_empty() {
                    saved.body = merge_u32_array(saved.body.as_deref(), "itemIds", &rows);
                }
            }
            Query::Achievements(group_id) => {
                let group_rewarded: Option<bool> = sqlx::query_scalar(
                    "SELECT rewarded FROM player_achievement_groups WHERE player_id = ? AND group_id = ?",
                )
                .bind(id)
                .bind(group_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
                let ach_rows: Vec<(u32, i64, bool, i64, bool)> = sqlx::query_as(
                    "SELECT achieve_id, count, finished, finish_time, rewarded FROM player_achievements WHERE player_id = ? ORDER BY achieve_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                saved.group_achieves = ach_rows
                    .iter()
                    .map(|&(aid, count, finished, finish_time, rewarded)| {
                        (
                            aid,
                            u64::try_from(count).unwrap_or(0),
                            finished,
                            finish_time,
                            rewarded,
                        )
                    })
                    .collect();
                if group_rewarded.is_some() || !ach_rows.is_empty() {
                    saved.body = merge_achievements(
                        saved.body.as_deref(),
                        group_id,
                        group_rewarded,
                        &ach_rows,
                    );
                }
            }
            Query::BossRush(season_id) => {
                let row: Option<BossRushBootRow> = sqlx::query_as(
                    "SELECT best_total_score, total_rank_ratio, current_stage_index, stage_infos_json, used_characters_json,
                            COALESCE(json_extract(active_battle_json, '$.ends_at'), 0)
                     FROM player_boss_rush_state WHERE player_id = ? AND season_id = ?",
                )
                .bind(id)
                .bind(season_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(backend)?;
                if let Some(br) = row {
                    saved.body = merge_boss_rush(saved.body.as_deref(), season_id, &br);
                }
            }
            Query::Badges(_) => {
                saved.badge_progress = sqlx::query_as(
                    "SELECT achieve_id, count FROM player_achievements WHERE player_id = ? ORDER BY achieve_id",
                ).bind(id).fetch_all(&mut *tx).await.map_err(backend)?;
                let pages: Vec<(u32, bool, String)> = sqlx::query_as(
                    "SELECT page_id, is_rewarded, active_box_ids_json
                     FROM player_ability_badge_pages WHERE player_id = ? ORDER BY page_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                let achieves: Vec<u32> = sqlx::query_scalar(
                    "SELECT achieve_id FROM player_ability_badge_achieves
                     WHERE player_id = ? AND rewarded = TRUE ORDER BY achieve_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                if !pages.is_empty() || !achieves.is_empty() {
                    saved.body = merge_badges(saved.body.as_deref(), &pages, &achieves);
                }
            }
            Query::Treasure => {
                saved.archaeology =
                    crate::exploration::archaeology_evidence(&mut tx, player).await?;
                if !saved.archaeology.claims.is_empty() {
                    let claims: Vec<_> = saved.archaeology.claims.iter().cloned().collect();
                    saved.body = merge_treasure(saved.body.as_deref(), &claims);
                }
            }
            Query::SceneProcess => {
                saved.exploration = Some(
                    crate::exploration::load_unified_exploration_with_conn(&mut tx, player).await?,
                );
                let rows: Vec<(u32, u32)> = sqlx::query_as(
                    "SELECT scene_id, process FROM player_scene_process WHERE player_id = ? ORDER BY scene_id",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await
                .map_err(backend)?;
                if !rows.is_empty() {
                    saved.body = merge_scene_process(saved.body.as_deref(), &rows);
                }
            }
            _ => {}
        }
        tx.commit().await.map_err(backend)?;
        Ok(saved)
    }
}

fn merge_manual_flags(existing: Option<&str>, rows: &[(u32, i32, Option<u32>)]) -> Option<String> {
    let mut doc = match existing.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
        Some(Value::Object(map)) if map.get("state").and_then(Value::as_str) == Some("known") => {
            map
        }
        Some(_) => return existing.map(ToOwned::to_owned),
        None => {
            let mut m = serde_json::Map::new();
            m.insert("state".into(), json!("known"));
            m.insert("flags".into(), json!([]));
            m
        }
    };
    let Some(Value::Array(arr)) = doc.get_mut("flags") else {
        return existing.map(ToOwned::to_owned);
    };
    for &(flag_id, status, finish_num) in rows {
        let entry = match finish_num {
            Some(n) => json!({"flagId": flag_id, "status": status, "dungeonTaskFinishNum": n}),
            None => json!({"flagId": flag_id, "status": status}),
        };
        if let Some(pos) = arr
            .iter()
            .position(|v| v.get("flagId").and_then(Value::as_u64) == Some(u64::from(flag_id)))
        {
            arr[pos] = entry;
        } else {
            arr.push(entry);
        }
    }
    Some(Value::Object(doc).to_string())
}

fn merge_u32_array(existing: Option<&str>, key: &str, rows: &[u32]) -> Option<String> {
    let mut doc = match existing.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
        Some(Value::Object(map)) if map.get("state").and_then(Value::as_str) == Some("known") => {
            map
        }
        Some(_) => return existing.map(ToOwned::to_owned),
        None => {
            let mut m = serde_json::Map::new();
            m.insert("state".into(), json!("known"));
            m.insert(key.into(), json!([]));
            m
        }
    };
    let Some(Value::Array(arr)) = doc.get_mut(key) else {
        return existing.map(ToOwned::to_owned);
    };
    let mut seen: BTreeSet<u64> = arr.iter().filter_map(Value::as_u64).collect();
    for &item in rows {
        if seen.insert(u64::from(item)) {
            arr.push(json!(item));
        }
    }
    Some(Value::Object(doc).to_string())
}

fn merge_achievements(
    existing: Option<&str>,
    group_id: u32,
    group_rewarded: Option<bool>,
    ach_rows: &[(u32, i64, bool, i64, bool)],
) -> Option<String> {
    let mut doc = match existing.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
        Some(Value::Object(map)) if map.get("state").and_then(Value::as_str) == Some("known") => {
            map
        }
        _ => return existing.map(ToOwned::to_owned),
    };
    let Some(Value::Object(groups)) = doc.get_mut("groups") else {
        return existing.map(ToOwned::to_owned);
    };
    let Some(Value::Object(group_obj)) = groups.get_mut(&group_id.to_string()) else {
        return existing.map(ToOwned::to_owned);
    };
    if let Some(rew) = group_rewarded {
        group_obj.insert("isReward".into(), json!(rew));
    }
    if let Some(Value::Object(info)) = group_obj.get_mut("currentGroupAchieveInfo") {
        if !info.contains_key("achieveLst") {
            info.insert("achieveLst".into(), json!([]));
        }
        if !info.contains_key("finishAchieveLst") {
            info.insert("finishAchieveLst".into(), json!([]));
        }
        if !info.contains_key("rewardedAchieveIdLst") {
            info.insert("rewardedAchieveIdLst".into(), json!([]));
        }
        let counts: BTreeMap<_, _> = ach_rows
            .iter()
            .filter_map(|&(id, count, ..)| Some((u64::from(id), u64::try_from(count).ok()?)))
            .collect();
        let mut group_achieve_ids = BTreeSet::new();
        if let Some(Value::Array(list)) = info.get_mut("achieveLst") {
            for a in list {
                if let Some(id) = a.get("achieveId").and_then(Value::as_u64) {
                    group_achieve_ids.insert(id);
                    let retained = a["count"]
                        .as_u64()
                        .or_else(|| a["count"].as_str()?.parse().ok());
                    if let (Some(retained), Some(&saved)) = (retained, counts.get(&id))
                        && saved > retained
                    {
                        a["count"] = json!(saved);
                    }
                }
            }
        }
        if let Some(Value::Array(finish_list)) = info.get_mut("finishAchieveLst") {
            let mut seen: BTreeSet<_> = finish_list
                .iter()
                .filter_map(|entry| entry["achieveId"].as_u64())
                .collect();
            for &(aid, _, finished, finish_time, _) in ach_rows {
                if finished
                    && group_achieve_ids.contains(&u64::from(aid))
                    && seen.insert(u64::from(aid))
                {
                    finish_list.push(json!({"achieveId": aid, "finishTime": finish_time}));
                }
            }
        }
        if let Some(Value::Array(rewarded_ids)) = info.get_mut("rewardedAchieveIdLst") {
            let mut seen: BTreeSet<u64> = rewarded_ids.iter().filter_map(Value::as_u64).collect();
            for &(aid, _, _, _, rewarded) in ach_rows {
                if rewarded
                    && group_achieve_ids.contains(&u64::from(aid))
                    && seen.insert(u64::from(aid))
                {
                    rewarded_ids.push(json!(aid));
                }
            }
        }
    }
    Some(Value::Object(doc).to_string())
}

pub(crate) fn known_doc_with(
    existing: Option<&str>,
    defaults: &[(&str, Value)],
) -> Result<serde_json::Map<String, Value>, Option<String>> {
    match existing.and_then(|s| serde_json::from_str::<Value>(s).ok()) {
        Some(Value::Object(mut map))
            if map.get("state").and_then(Value::as_str) == Some("known") =>
        {
            for (k, v) in defaults {
                map.entry((*k).to_owned()).or_insert_with(|| v.clone());
            }
            Ok(map)
        }
        Some(_) => Err(existing.map(ToOwned::to_owned)),
        None => {
            let mut m = serde_json::Map::new();
            m.insert("state".into(), json!("known"));
            for (k, v) in defaults {
                m.insert((*k).to_owned(), v.clone());
            }
            Ok(m)
        }
    }
}

/// Score, rank, stage, stages, used characters, end of the running challenge.
type BossRushBootRow = (i64, u32, i32, String, String, i64);

fn merge_boss_rush(existing: Option<&str>, season_id: u32, br: &BossRushBootRow) -> Option<String> {
    let mut doc = match known_doc_with(existing, &[("seasons", json!({}))]) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    let Some(Value::Object(seasons)) = doc.get_mut("seasons") else {
        return existing.map(ToOwned::to_owned);
    };
    let stages_raw: Vec<Value> = serde_json::from_str(&br.3).unwrap_or_default();
    let stage_infos: Vec<Value> = stages_raw
        .into_iter()
        .map(|s| {
            let total_damage_hp = s
                .get("total_damage_hp")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total_consume_time = s
                .get("total_consume_time")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let teams = if let Some(Value::Array(t)) = s.get("teams") {
                Value::Array(t.clone())
            } else if let Some(chars) = s.get("characters").and_then(Value::as_array)
                && !chars.is_empty()
            {
                json!([{
                    "characters": chars,
                    "total_damage_hp": total_damage_hp,
                    "total_consume_time": total_consume_time,
                }])
            } else {
                json!([])
            };
            json!({
                "stage_index": s.get("stage_index").and_then(Value::as_i64).unwrap_or(0),
                "best_score": s.get("best_score").and_then(Value::as_u64).unwrap_or(0),
                "is_passed": s.get("is_passed").and_then(Value::as_bool).unwrap_or(false),
                "total_score": s.get("total_score").and_then(Value::as_u64).unwrap_or(0),
                "total_damage_hp": total_damage_hp,
                "total_consume_time": total_consume_time,
                "teams": teams,
            })
        })
        .collect();
    let used_chars: Value = serde_json::from_str(&br.4).unwrap_or_else(|_| json!([]));
    let key = season_id.to_string();
    let existing_info = seasons
        .get(&key)
        .and_then(|s| s.get("info"))
        .and_then(Value::as_object);
    let ts = |field: &str| {
        existing_info
            .and_then(|o| o.get(field))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    seasons.insert(
        key,
        json!({
            "info": {
                "season_id": season_id,
                "best_total_score": br.0.max(0),
                "total_rank_ratio": br.1,
                "current_stage_index": br.2,
                "stage_infos": stage_infos,
                "start_time": ts("start_time"),
                "end_time": ts("end_time"),
                "show_rank_time": ts("show_rank_time"),
                "challenge_end_time": br.5,
                "used_characters": used_chars,
            }
        }),
    );
    Some(Value::Object(doc).to_string())
}

fn merge_badges(
    existing: Option<&str>,
    pages: &[(u32, bool, String)],
    achieves: &[u32],
) -> Option<String> {
    let mut doc = match known_doc_with(
        existing,
        &[
            ("abilityBadgePages", json!([])),
            ("abilityBadgeAchieves", json!([])),
            ("abilityBadgeRewardAchieveIds", json!([])),
        ],
    ) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    if let Some(Value::Array(arr)) = doc.get_mut("abilityBadgePages") {
        for (page_id, is_rewarded, boxes_raw) in pages {
            let boxes: Value = serde_json::from_str(boxes_raw).unwrap_or_else(|_| json!([]));
            let entry = json!({
                "page": page_id,
                "isReward": is_rewarded,
                "activeBoxIds": boxes,
            });
            if let Some(pos) = arr
                .iter()
                .position(|v| v.get("page").and_then(Value::as_u64) == Some(u64::from(*page_id)))
            {
                arr[pos] = entry;
            } else {
                arr.push(entry);
            }
        }
    }
    if let Some(Value::Array(arr)) = doc.get_mut("abilityBadgeRewardAchieveIds") {
        let mut seen: BTreeSet<u64> = arr.iter().filter_map(Value::as_u64).collect();
        for &aid in achieves {
            if seen.insert(u64::from(aid)) {
                arr.push(json!(aid));
            }
        }
    }
    Some(Value::Object(doc).to_string())
}

fn merge_treasure(existing: Option<&str>, rows: &[(i32, String, u32)]) -> Option<String> {
    let mut doc = match known_doc_with(
        existing,
        &[
            ("utensil_reward", json!([])),
            ("book_reward", json!([])),
            ("achieves", json!([])),
            ("treasure_reward", json!([])),
            ("shovel_reward", json!([])),
        ],
    ) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    let push_unique = |doc: &mut serde_json::Map<String, Value>, key: &str, val: u32| {
        if let Some(Value::Array(arr)) = doc.get_mut(key)
            && !arr.iter().any(|v| v.as_u64() == Some(u64::from(val)))
        {
            arr.push(json!(val));
        }
    };
    for (arch_type, kind, entry_id) in rows {
        match kind.as_str() {
            "book" => push_unique(&mut doc, "book_reward", *entry_id),
            "treasure" if *arch_type != 3 => push_unique(&mut doc, "treasure_reward", *entry_id),
            "utensil" => push_unique(&mut doc, "utensil_reward", *entry_id),
            "shovel" => push_unique(&mut doc, "shovel_reward", *entry_id),
            "furniture" | "treasure" => {}
            "achieve" => {
                if let Some(Value::Array(arr)) = doc.get_mut("achieves") {
                    let pos = arr.iter().position(|v| {
                        v.get("achieve_type").and_then(Value::as_i64) == Some(i64::from(*arch_type))
                    });
                    let idx = match pos {
                        Some(i) => i,
                        None => {
                            arr.push(json!({
                                "achieve_type": arch_type,
                                "treasure_achieve": [],
                                "rewarded_treasure_achieve_id_lst": [],
                            }));
                            arr.len() - 1
                        }
                    };
                    if let Some(Value::Array(rew)) =
                        arr[idx].get_mut("rewarded_treasure_achieve_id_lst")
                        && !rew.iter().any(|v| v.as_u64() == Some(u64::from(*entry_id)))
                    {
                        rew.push(json!(entry_id));
                    }
                }
            }
            _ => {}
        }
    }
    Some(Value::Object(doc).to_string())
}

fn merge_scene_process(existing: Option<&str>, rows: &[(u32, u32)]) -> Option<String> {
    let mut doc = match known_doc_with(existing, &[("sceneProcessList", json!([]))]) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    if let Some(Value::Array(arr)) = doc.get_mut("sceneProcessList") {
        for &(scene_id, process) in rows {
            let entry = json!({"sceneId": scene_id, "process": process});
            if let Some(pos) = arr
                .iter()
                .position(|v| v.get("sceneId").and_then(Value::as_u64) == Some(u64::from(scene_id)))
            {
                arr[pos] = entry;
            } else {
                arr.push(entry);
            }
        }
    }
    Some(Value::Object(doc).to_string())
}

fn merge_life_boot(
    existing: Option<&str>,
    kind: i32,
    prof: Option<(u32, u32)>,
    skills: &[(u32, u32, i64)],
) -> Option<String> {
    let mut doc = match known_doc_with(existing, &[("professions", json!({}))]) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    let key = kind.to_string();
    let Some(Value::Object(profs)) = doc.get_mut("professions") else {
        return existing.map(ToOwned::to_owned);
    };
    let entry = profs.entry(key).or_insert_with(|| {
        json!({
            "lifeBaseInfo": {"lifeType": kind, "proficiencyValue": 0, "level": 1},
            "lifeSkill": {"lifeType": kind, "lifeSkillInfo": []},
            "lifeAchieve": {"lifeType": kind, "lifeAchieve": [], "rewardedLifeAchieveIdLst": []}
        })
    });
    if let Some((lv, prof_val)) = prof
        && let Some(base) = entry.get_mut("lifeBaseInfo").and_then(Value::as_object_mut)
    {
        base.insert("lifeType".into(), json!(kind));
        base.insert("level".into(), json!(lv));
        base.insert("proficiencyValue".into(), json!(prof_val));
    }
    if !skills.is_empty()
        && let Some(skill_obj) = entry.get_mut("lifeSkill").and_then(Value::as_object_mut)
    {
        let arr: Vec<Value> = skills
            .iter()
            .map(|&(sid, lv, ts)| json!({"skillId": sid, "lv": lv, "startStudyTime": ts}))
            .collect();
        skill_obj.insert("lifeSkillInfo".into(), json!(arr));
    }
    Some(Value::Object(doc).to_string())
}

fn normalize_boot_ms(ts: i64) -> i64 {
    if ts > 0 && ts < 100_000_000_000 {
        ts.saturating_mul(1_000)
    } else {
        ts
    }
}

fn merge_explore_boot(
    existing: Option<&str>,
    rows: &[lh_application::handlers::companions_and_dispatch::ExploreDispatchRow],
) -> Option<String> {
    let mut doc = match known_doc_with(
        existing,
        &[("explore", json!([])), ("activityExplore", json!([]))],
    ) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    for key in ["explore", "activityExplore"] {
        if let Some(Value::Array(arr)) = doc.get_mut(key) {
            for item in arr.iter_mut() {
                if let Some(ts) = item.get("startTime").and_then(Value::as_i64) {
                    item["startTime"] = json!(normalize_boot_ms(ts));
                }
            }
        }
    }
    for row in rows {
        let key = if row.is_activity {
            "activityExplore"
        } else {
            "explore"
        };
        let entry = json!({
            "exploreId": row.explore_id,
            "times": row.times,
            "startTime": normalize_boot_ms(row.start_time),
            "isQuickFinish": row.is_quick_finish,
            "collectItemId": row.collect_items,
            "collectReward": row.collect_reward,
        });
        if let Some(Value::Array(arr)) = doc.get_mut(key) {
            if let Some(pos) = arr.iter().position(|v| {
                v.get("exploreId").and_then(Value::as_u64) == Some(u64::from(row.explore_id))
            }) {
                arr[pos] = entry;
            } else {
                arr.push(entry);
            }
        }
    }
    Some(Value::Object(doc).to_string())
}

/// For a rift that is not opened yet the client wants the time it was found in `endTime` and adds
/// `retention_time` itself (`InterValData.UpdateDataTime(createTime)`). For an opened one it reads
/// everything from `interval` and looks for the player among the members.
fn interval_boot(
    interval: &lh_application::handlers::companions_and_dispatch::IntervalStateRow,
    player: PlayerId,
    name: &str,
    head: u32,
) -> String {
    // Rifts opened before they could be found were saved without their own id.
    let id = interval.interval_id.max(interval.explore_id);
    let start = normalize_boot_ms(interval.start_time);
    let end = normalize_boot_ms(interval.end_time);
    if interval.is_start && end > 0 {
        json!({
            "state": "known", "isStart": true, "intervalId": id, "endTime": end,
            "interval": {
                "intervalId": id, "finishTime": end, "playerId": player.0, "createTime": start,
                "member": [{
                    "playerId": player.0, "nickName": name, "head": head, "joinTime": start,
                    "isReward": false,
                }],
            },
        })
    } else if end > 0 {
        json!({ "state": "known", "isStart": false, "intervalId": id, "endTime": start })
    } else {
        json!({ "state": "known", "isStart": false, "intervalId": 0, "endTime": 0 })
    }
    .to_string()
}

#[derive(serde::Serialize)]
struct WireBaseItem {
    #[serde(rename = "itemId")]
    item_id: u32,
    num: i64,
}

#[derive(serde::Serialize)]
struct WireMailBrief<'a> {
    mail_id: u32,
    model_id: u32,
    mail_state: i32,
    sender: &'a str,
    send_time: i64,
    content_type: i32,
    title: &'a str,
    content: &'a str,
    #[serde(rename = "overdueDay")]
    overdue_day: u32,
    reward: Vec<Value>,
    items: Vec<WireBaseItem>,
    is_questionnaire: bool,
    collect_status: bool,
    is_gem_duel: bool,
}

fn merge_mails_boot(
    existing: Option<&str>,
    mails: &[lh_application::handlers::account_and_social::MailRow],
) -> Option<String> {
    let mut doc = match known_doc_with(existing, &[("mails", json!([]))]) {
        Ok(m) => m,
        Err(orig) => return orig,
    };
    let mut arr = match doc.remove("mails") {
        Some(Value::Array(retained)) => retained,
        _ => Vec::new(),
    };
    let persisted_ids: BTreeSet<_> = mails.iter().map(|mail| u64::from(mail.mail_id)).collect();
    arr.retain(|mail| {
        mail["mail_id"]
            .as_u64()
            .is_none_or(|id| !persisted_ids.contains(&id))
    });
    arr.extend(mails.iter().filter(|m| !m.deleted).filter_map(|m| {
        let reward = match serde_json::from_str::<Value>(&m.reward_json) {
            Ok(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        let items = if !m.items.is_empty() || !reward.is_empty() {
            m.items
                .iter()
                .map(|&(item_id, num)| WireBaseItem { item_id, num })
                .collect()
        } else {
            m.rewards
                .iter()
                .map(|&(id, num)| WireBaseItem {
                    item_id: id,
                    num: i64::from(num),
                })
                .collect()
        };
        serde_json::to_value(WireMailBrief {
            mail_id: m.mail_id,
            model_id: m.model_id,
            mail_state: m.mail_state,
            sender: &m.sender,
            send_time: m.send_time,
            content_type: m.content_type,
            title: &m.title,
            content: &m.content,
            overdue_day: m.overdue_day,
            reward,
            items,
            is_questionnaire: m.is_questionnaire,
            collect_status: m.collect_status,
            is_gem_duel: m.is_gem_duel,
        })
        .ok()
    }));
    arr.sort_by_key(|mail| mail["mail_id"].as_u64());
    doc.insert("mails".into(), json!(arr));
    Some(Value::Object(doc).to_string())
}
