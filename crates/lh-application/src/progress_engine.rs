use crate::handlers::{
    events_and_activities::{ActiveBattlePass, resolve_active_battle_pass_tx},
    item_ops::{GrantOutcome, grant_items, push_grant_notices, resolve_reward},
    progression::{AchieveRow, ProgressionRepository, QuestConditionRow, QuestRow, quest_wire},
};
use crate::ports::{CommandContext, HandlerOutput, NoticeSink, UnitOfWork};
use lh_domain::{
    economy::{cn_day_number, cn_week_number},
    progress_fact::{ProgressEvent, ProgressFact},
    progression::{QUEST_STATUS_COMPLETED, QUEST_STATUS_FINISH, QUEST_STATUS_IN_PROGRESS},
};
use lh_proto::{commands as cmd, pb};
use lh_types::PlayerId;
use prost::Message;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::{ServiceError, ports::StoreError};
use lh_catalog::Catalog;
use lh_domain::DomainError;

pub fn require_count(catalog: &Catalog, id: u32, actual: u64) -> Result<(), ServiceError> {
    let row = catalog.achieve_row(id).ok_or(StoreError::MissingConfig)?;
    let goal = row["count_param"]
        .as_u64()
        .filter(|&n| n > 0)
        .ok_or(StoreError::MissingConfig)?;
    if actual < goal {
        return Err(DomainError::NotEligible.into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct PassScope {
    pub pass: u32,
    pub activity: u32,
    pub key: i64,
    pub period: u8,
}

pub fn pass_scope<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    pass: u32,
    condition: u32,
) -> Option<(PassScope, u32)> {
    let (period, exp) = ctx.catalog.battle_pass_quest(pass, condition)?;
    let activity = ctx
        .catalog
        .battle_pass_activity(pass, ctx.clock.client_millis().div_euclid(1_000))?;
    let now = ctx.clock.unix_seconds();
    let key = match period {
        1 => cn_day_number(now),
        2 => cn_week_number(now),
        _ => 0,
    };
    Some((
        PassScope {
            pass,
            activity,
            key,
            period,
        },
        exp,
    ))
}

pub fn pass_scope_for_active(
    catalog: &Catalog,
    active: &ActiveBattlePass,
    condition: u32,
    now_secs: i64,
) -> Option<(PassScope, u32)> {
    let (period, exp) = catalog.battle_pass_quest(active.bp_id, condition)?;
    let key = match period {
        1 => cn_day_number(now_secs),
        2 => cn_week_number(now_secs),
        _ => 0,
    };
    Some((
        PassScope {
            pass: active.bp_id,
            activity: active.activity_id,
            key,
            period,
        },
        exp,
    ))
}

#[derive(Default)]
pub struct Delta {
    pub quests: Vec<pb::Quest>,
    pub flags: Vec<u32>,
    pub grant: GrantOutcome,
    pub achieves: Vec<pb::Achieve>,
    pub finished_achieves: Vec<pb::FinishAchieveInfo>,
}

pub(crate) fn publish_achieves(
    out: &mut HandlerOutput,
    achieves: Vec<pb::Achieve>,
    finished_achieves: Vec<pb::FinishAchieveInfo>,
) {
    if !achieves.is_empty() {
        out.push_notice(
            cmd::ACHIEVE_NOTICE,
            pb::AchieveNotice {
                status: 1,
                achieves,
            }
            .encode_to_vec(),
        );
    }
    for finish_info in finished_achieves {
        out.push_notice(
            cmd::ACHIEVE_FINISH_NOTICE,
            pb::AchieveFinishNotice {
                status: 1,
                finish_info: Some(finish_info),
            }
            .encode_to_vec(),
        );
    }
}

pub fn publish(out: &mut HandlerOutput, delta: Delta) {
    push_grant_notices(out, &delta.grant);
    if !delta.quests.is_empty() {
        out.push_notice(
            cmd::QUEST_NOTICE,
            pb::QuestNotice {
                status: 1,
                quests: delta.quests,
                ..Default::default()
            }
            .encode_to_vec(),
        );
    }
    if !delta.flags.is_empty() {
        out.push_notice(
            cmd::FLAG_UNLOCK_ADD_NOTICE,
            pb::FlagUnlockAddNotice {
                status: 1,
                flag_ids: delta.flags,
            }
            .encode_to_vec(),
        );
    }
    publish_achieves(out, delta.achieves, delta.finished_achieves);
}

fn signals(event: &ProgressEvent, catalog: &Catalog) -> Vec<(u32, Option<u32>, u64)> {
    use ProgressEvent::*;
    let one = |kind, id| (kind, Some(id), 1);
    let any = |kind| (kind, None, 1);
    match event {
        GachaDrawn {
            banner_id,
            quantity,
        } => vec![(38, Some(*banner_id), u64::from(*quantity))],
        ChestCollected { count } => vec![(119, None, u64::from(*count))],
        SceneChestOpened { scene_id, count } => {
            let mut result = vec![
                (119, None, u64::from(*count)),
                (3, Some(*scene_id), u64::from(*count)),
            ];
            if let Some(world) = crate::lh_policy::world_for_scene(*scene_id)
                && world != *scene_id
            {
                result.push((3, Some(world), u64::from(*count)));
            }
            result
        }
        FloorDropPickedUp { count } => {
            vec![(72, None, u64::from(*count)), (76, None, u64::from(*count))]
        }
        EquipDisassembled {
            weapon_count,
            armor_count,
        } => {
            let mut result = vec![(124, None, 1)];
            if *armor_count > 0 {
                result.push((148, None, u64::from(*armor_count)));
            }
            if *weapon_count > 0 {
                result.push((150, None, u64::from(*weapon_count)));
            }
            result
        }
        FoodEaten { quantity, .. } => vec![(75, None, u64::from(*quantity))],
        InteractItemUsed { quantity, .. } => vec![(165, None, u64::from(*quantity))],
        OutfitWorn => vec![any(127)],
        FurniturePlaced => vec![any(129)],
        FurnitureHanded => vec![any(50)],
        FriendAdded => vec![any(177)],
        MissionFinished {
            battle_id,
            mission_type,
            ..
        } => {
            let mut result = vec![one(4, *battle_id)];
            if *mission_type == 1 {
                result.push(one(11, *battle_id));
            }
            result
        }
        EncounterWon {
            scene_id,
            encounter_id,
        } => vec![
            one(5, *scene_id),
            one(45, *encounter_id),
            one(103, *scene_id),
            any(115),
        ],
        ChallengeFinished {
            scene_id,
            challenge_id,
            first_clear,
            ..
        } => {
            let mut result = vec![one(101, *scene_id)];
            if *first_clear && let Some(area_id) = catalog.area_id_for_challenge(*challenge_id) {
                result.push(one(18, area_id));
            }
            result
        }
        RiddleFinished {
            scene_id,
            riddle_id,
            won: true,
            first_win,
        } => {
            let mut result = vec![one(102, *scene_id), any(118), one(130, *riddle_id)];
            if *first_win && let Some(area_id) = catalog.area_id_for_riddle(*riddle_id) {
                result.push(one(19, area_id));
            }
            result
        }
        DungeonCoinCollected { dungeon_id } => vec![one(34, *dungeon_id)],
        AbilityPromoted { .. } => vec![any(138)],
        DungeonCleared {
            dungeon_id, stars, ..
        } => {
            let mut result = vec![one(6, *dungeon_id), any(116)];
            if *stars >= 3 {
                result.push(one(7, *dungeon_id));
            }
            if catalog
                .dungeon_row(*dungeon_id)
                .is_some_and(|r| r["new_mission_type"] == 7)
            {
                result.push(any(117));
            }
            result
        }
        ItemCrafted {
            profession,
            item_id,
            quantity,
            ..
        } => {
            let qty = u64::from(*quantity);
            let mut result = match profession {
                1 => vec![
                    (20, Some(*item_id), qty),
                    (2, Some(*item_id), qty),
                    (22, None, qty),
                    (168, None, qty),
                ],
                3 => vec![
                    (56, Some(*item_id), qty),
                    (2, Some(*item_id), qty),
                    (46, None, qty),
                ],
                4 => vec![
                    (55, Some(*item_id), qty),
                    (2, Some(*item_id), qty),
                    (47, None, qty),
                    (49, None, qty),
                ],
                5 => vec![
                    (57, Some(*item_id), qty),
                    (2, Some(*item_id), qty),
                    (48, None, qty),
                    (51, None, qty),
                ],
                _ => return Vec::new(),
            };
            result.retain(|&(k, _, _)| k != 0);
            result
        }
        Gathered { tool, items, .. } => {
            let Some(&kind) = [61, 62, 63, 64, 65, 66].get(*tool as usize) else {
                return Vec::new();
            };
            let mut result = vec![any(kind)];
            for &(item, n) in items {
                result.push((kind + 6, Some(item), u64::from(n)));
                result.push((2, Some(item), u64::from(n)));
            }
            result
        }
        FishCaught { item_id, quantity } => vec![
            any(26),
            (28, Some(*item_id), u64::from(*quantity)),
            (2, Some(*item_id), u64::from(*quantity)),
        ],
        MonsterKilled { monster_id, .. } => vec![one(1, *monster_id), any(86)],
        ItemSpent { item_id, quantity } => {
            let k = match item_id {
                10 => 80,
                11 => 81,
                101 => 85,
                _ => return Vec::new(),
            };
            vec![(k, None, u64::from(*quantity))]
        }
        ActionPerformed { action_id, emotion } => {
            if *emotion {
                vec![one(74, *action_id), one(126, *action_id), any(165)]
            } else {
                vec![one(73, *action_id), any(165)]
            }
        }
        GardenLiked => vec![any(176)],
        MechanismUsed { mechanism_id } => vec![one(40, *mechanism_id)],
        SceneEntered { scene_id } => vec![one(39, *scene_id)],
        AreaUnlocked { scene_id, .. } => {
            let mut result = vec![one(43, *scene_id), any(139), one(99, *scene_id)];
            if let Some(world) = crate::lh_policy::world_for_scene(*scene_id)
                && world != *scene_id
            {
                result.push(one(99, world));
            }
            result
        }
        ItemReceived { item_id, quantity } => vec![
            (2, Some(*item_id), u64::from(*quantity)),
            (44, Some(*item_id), u64::from(*quantity)),
        ],
        SideQuestClaimed { scene_id, .. } => vec![one(104, *scene_id)],
        QuestClaimed { quest_id }
            if catalog
                .quest_row(*quest_id)
                .is_some_and(|q| q["new_type"] == 4) =>
        {
            vec![any(84)]
        }
        _ => Vec::new(),
    }
}

fn pair_signals(event: &ProgressEvent, catalog: &Catalog) -> Vec<(u32, u32, u32, u64)> {
    match event {
        ProgressEvent::MonsterKilled {
            dungeon_id: Some(dungeon_id),
            monster_id,
            ..
        } => {
            let mut out = vec![(42, *dungeon_id, *monster_id, 1)];
            if let Some(tag) = catalog.monster_tag(*monster_id) {
                out.push((41, *dungeon_id, tag, 1));
            }
            out
        }
        ProgressEvent::DungeonChestOpened {
            dungeon_id,
            reward_type,
        } => vec![(167, *dungeon_id, *reward_type, 1)],
        ProgressEvent::QuestTalked { npc_id, dialog_id } => vec![(37, *npc_id, *dialog_id, 1)],
        _ => Vec::new(),
    }
}

pub fn producer_supported(kind: u32) -> bool {
    matches!(
        kind,
        1..=7
            | 11
            | 18..=20
            | 22
            | 26
            | 28
            | 34
            | 36..=51
            | 55..=57
            | 61..=76
            | 80
            | 81
            | 84..=86
            | 99
            | 101..=104
            | 113
            | 115..=119
            | 124
            | 126
            | 127
            | 129
            | 130
            | 138
            | 139
            | 148
            | 150
            | 165
            | 167
            | 168
            | 176
            | 177
    )
}

fn joined_scene(catalog: &Catalog, id: u32) -> Option<u32> {
    catalog
        .event_mission(id)
        .map(|(scene, _, _)| scene)
        .or_else(|| {
            let row = catalog.row("Quest", "quest_resource", id)?;
            let mut scenes = row["quest_resource_items"]
                .as_array()?
                .iter()
                .filter_map(|r| u32::try_from(r["scene_i_d"].as_u64()?).ok())
                .filter(|id| *id != 0);
            let scene = scenes.next()?;
            scenes.all(|id| id == scene).then_some(scene)
        })
}

fn follow_up(catalog: &Catalog, id: u32) -> Vec<ProgressEvent> {
    let mut events = vec![ProgressEvent::QuestClaimed { quest_id: id }];
    if catalog.quest_row(id).is_some_and(|q| q["new_type"] == 2)
        && let Some(scene_id) = joined_scene(catalog, id)
    {
        events.push(ProgressEvent::SideQuestClaimed {
            quest_id: id,
            scene_id,
        });
    }
    events
}

pub async fn consume<S: UnitOfWork>(
    tx: &mut impl ProgressionRepository,
    ctx: &CommandContext<'_, S>,
    action: &str,
    events: Vec<ProgressEvent>,
) -> Result<Delta, ServiceError> {
    let facts = events
        .into_iter()
        .map(|event| ProgressFact {
            player: ctx.player,
            action: action.to_owned(),
            event,
        })
        .collect::<Vec<_>>();
    apply_facts(tx, ctx, facts).await
}

async fn apply_facts<S: UnitOfWork>(
    tx: &mut impl ProgressionRepository,
    ctx: &CommandContext<'_, S>,
    facts: Vec<ProgressFact>,
) -> Result<Delta, ServiceError> {
    let Some(first) = facts.first() else {
        return Ok(Delta::default());
    };
    if facts
        .iter()
        .any(|fact| fact.player != ctx.player || fact.action != first.action)
    {
        return Err(StoreError::InvalidSceneRequest.into());
    }
    if !tx.mark_progress_action(ctx.player, &first.action).await? {
        return Ok(Delta::default());
    }
    let mut current: Vec<_> = facts.into_iter().map(|f| f.event).collect();
    let mut accumulated = Delta::default();
    let mut changed_achieves = BTreeMap::<u32, u64>::new();
    let mut finished_achieves = BTreeMap::<u32, i64>::new();
    let mut awarded = BTreeSet::new();
    let mut last_leveled = None;
    let now_secs = ctx.clock.unix_seconds();
    // A completion can trigger another quest, but each reward is applied once.
    for _ in 0..128 {
        if current.is_empty() {
            accumulated.achieves = changed_achieves
                .into_iter()
                .map(|(achieve_id, count)| pb::Achieve { achieve_id, count })
                .collect();
            accumulated.finished_achieves = finished_achieves
                .into_iter()
                .map(|(achieve_id, finish_time)| pb::FinishAchieveInfo {
                    achieve_id,
                    finish_time,
                })
                .collect();
            return Ok(accumulated);
        }
        let mut changes = BTreeMap::<u32, u64>::new();
        let mut state_targets = BTreeMap::<u32, u64>::new();
        let mut touched_dungeons = BTreeSet::new();
        for event in std::mem::take(&mut current) {
            if let ProgressEvent::DungeonCleared { dungeon_id, .. } = &event {
                touched_dungeons.insert(*dungeon_id);
            }
            if let ProgressEvent::PlayerLevelReached { level } = &event {
                for rule in ctx.catalog.progress_rules_of_kind(36) {
                    let target_val = u64::from(*level).min(rule.goal);
                    let slot = state_targets.entry(rule.id).or_default();
                    *slot = (*slot).max(target_val);
                }
                continue;
            }
            if let ProgressEvent::ExplorePointRecorded {
                scene_id,
                point_key,
            } = &event
            {
                let key = format!("exp:{scene_id}:{point_key}");
                tx.claim_onboarding_effect(ctx.player, 2, &key, "{}")
                    .await?;
                let totals: BTreeMap<u32, u32> =
                    ctx.catalog.scene_progress_totals().into_iter().collect();
                if !totals.is_empty() {
                    let mut cache = BTreeMap::<Vec<u32>, u64>::new();
                    for rule in ctx.catalog.progress_rules_of_kind(113) {
                        let Some(&p) = rule.parameters.first() else {
                            continue;
                        };
                        let scenes: Vec<u32> = if totals.contains_key(&p) {
                            vec![p]
                        } else {
                            crate::lh_policy::scenes_for_world(p).to_vec()
                        };
                        if scenes.is_empty() {
                            continue;
                        }
                        let deg = if let Some(&cached) = cache.get(&scenes) {
                            cached
                        } else {
                            let mut got = 0_u64;
                            let mut tot = 0_u64;
                            for &sc in &scenes {
                                let Some(&t) = totals.get(&sc) else {
                                    continue;
                                };
                                tot = tot.saturating_add(u64::from(t));
                                let cnt = tx
                                    .count_onboarding_effects_with_prefix(
                                        ctx.player,
                                        2,
                                        &format!("exp:{sc}:"),
                                    )
                                    .await?;
                                got = got.saturating_add(u64::from(cnt.min(t)));
                            }
                            let d = got
                                .saturating_mul(10_000)
                                .checked_div(tot)
                                .unwrap_or(0)
                                .min(10_000);
                            cache.insert(scenes, d);
                            d
                        };
                        let target_val = deg.min(rule.goal);
                        if target_val > 0 {
                            let slot = state_targets.entry(rule.id).or_default();
                            *slot = (*slot).max(target_val);
                        }
                    }
                }
                continue;
            }
            if let ProgressEvent::Talked { id } = &event {
                let mut hit = BTreeSet::new();
                for kind in [37_u32, 40_u32] {
                    for rule in ctx.catalog.progress_rules_of_kind(kind) {
                        let matched = match kind {
                            37 => {
                                rule.id == *id
                                    || rule.parameters.get(1) == Some(id)
                                    || (rule.parameters.len() == 1 && rule.parameters[0] == *id)
                            }
                            40 => {
                                rule.id == *id
                                    || rule.parameters.first() == Some(id)
                                    || rule.parameters.get(1) == Some(id)
                            }
                            _ => false,
                        };
                        if matched && hit.insert(rule.id) {
                            *changes.entry(rule.id).or_default() += 1;
                        }
                    }
                }
                continue;
            }
            let event_signals = signals(&event, ctx.catalog);
            let mut event_counts = BTreeMap::<u32, u64>::new();
            for (kind, target, count) in event_signals {
                for rule in ctx.catalog.progress_rules(kind, target) {
                    if rule.parameters.len() > 1 {
                        continue;
                    }
                    let slot = event_counts.entry(rule.id).or_default();
                    *slot = slot.saturating_add(count);
                }
            }
            for (kind, p0, p1, count) in pair_signals(&event, ctx.catalog) {
                for rule in ctx.catalog.progress_rules(kind, Some(p0)) {
                    if rule.parameters.as_slice() == [p0, p1] {
                        let slot = event_counts.entry(rule.id).or_default();
                        *slot = slot.saturating_add(count);
                    }
                }
            }
            for (id, count) in event_counts {
                let slot = changes.entry(id).or_default();
                *slot = slot.saturating_add(count);
            }
        }
        let mut manual_dungeon_sync = BTreeSet::<(u32, u32)>::new();
        for (&id, &increment) in &changes {
            let Some(cfg) = ctx.catalog.achieve_row(id) else {
                continue;
            };
            if cfg["new_function_of_achievement"] == 19 {
                let client_sec = ctx.clock.client_millis().div_euclid(1_000);
                if let Some(active) =
                    resolve_active_battle_pass_tx(tx, ctx.catalog, ctx.player, client_sec).await?
                    && let Some((scope, _)) =
                        pass_scope_for_active(ctx.catalog, &active, id, ctx.clock.unix_seconds())
                {
                    tx.add_bp_progress(ctx.player, scope, id, increment).await?;
                }
                continue;
            }
            let goal = ctx.catalog.achieve_count_param(id);
            let mut row = tx.get_achieve(ctx.player, id).await?.unwrap_or(AchieveRow {
                achieve_id: id,
                count: 0,
                finished: false,
                finish_time: 0,
                rewarded: false,
            });
            let prev_count = row.count;
            let was_finished = row.finished;
            row.count = row.count.saturating_add(increment);
            let crossed = !was_finished && row.count >= u64::from(goal);
            if crossed {
                row.finished = true;
                row.finish_time = ctx.clock.unix_seconds();
            }
            if row.rewarded || tx.is_achieve_claimed_anywhere(ctx.player, id).await? {
                row.rewarded = true;
            }
            tx.upsert_achieve(ctx.player, &row).await?;
            let func = cfg
                .get("new_function_of_achievement")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            let is_area = func == 0 && ctx.catalog.is_area_mission_achieve(id);
            if row.count > prev_count
                && !row.rewarded
                && (matches!(func, 2 | 9 | 18 | 20 | 23 | 24 | 25) || is_area)
            {
                changed_achieves.insert(id, row.count);
            }
            if crossed && !row.rewarded && (matches!(func, 23 | 24) || is_area) {
                finished_achieves.insert(id, row.finish_time);
            }
            if crossed {
                for pair in ctx.catalog.manual_dungeon_flags_for_achieve(id) {
                    manual_dungeon_sync.insert(pair);
                }
            }
        }
        for (&id, &target_val) in &state_targets {
            let Some(cfg) = ctx.catalog.achieve_row(id) else {
                continue;
            };
            if cfg["new_function_of_achievement"] == 19 {
                continue;
            }
            let goal = ctx.catalog.achieve_count_param(id);
            let mut row = tx.get_achieve(ctx.player, id).await?.unwrap_or(AchieveRow {
                achieve_id: id,
                count: 0,
                finished: false,
                finish_time: 0,
                rewarded: false,
            });
            let prev_count = row.count;
            let was_finished = row.finished;
            if target_val > row.count {
                row.count = target_val;
            }
            let crossed = !was_finished && row.count >= u64::from(goal);
            if crossed {
                row.finished = true;
                row.finish_time = ctx.clock.unix_seconds();
            }
            if row.rewarded || tx.is_achieve_claimed_anywhere(ctx.player, id).await? {
                row.rewarded = true;
            }
            if row.count != prev_count || crossed {
                tx.upsert_achieve(ctx.player, &row).await?;
                let func = cfg
                    .get("new_function_of_achievement")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32;
                let is_area = func == 0 && ctx.catalog.is_area_mission_achieve(id);
                if row.count > prev_count
                    && !row.rewarded
                    && (matches!(func, 2 | 9 | 18 | 20 | 23 | 24 | 25) || is_area)
                {
                    changed_achieves.insert(id, row.count);
                }
                if crossed && !row.rewarded && (matches!(func, 23 | 24) || is_area) {
                    finished_achieves.insert(id, row.finish_time);
                }
            }
        }
        for dungeon_id in touched_dungeons {
            for flag_id in ctx.catalog.manual_dungeon_flags_for_dungeon(dungeon_id) {
                manual_dungeon_sync.insert((flag_id, dungeon_id));
            }
        }
        for (flag_id, dungeon_id) in manual_dungeon_sync {
            let tasks = ctx.catalog.dungeon_quest_achieves(dungeon_id);
            let mut done = 0_u32;
            for task_id in tasks {
                let goal = u64::from(ctx.catalog.achieve_count_param(task_id));
                if let Some(ach) = tx.get_achieve(ctx.player, task_id).await?
                    && ach.finished
                    && ach.count >= goal
                {
                    done = done.saturating_add(1);
                }
            }
            let existing = tx.get_manual_flag(ctx.player, flag_id).await?;
            let status = existing.map_or(0, |(st, _)| st);
            let prev_num = existing.and_then(|(_, n)| n).unwrap_or(0);
            let next_num = prev_num.max(done);
            if existing.is_none() || existing.and_then(|(_, n)| n) != Some(next_num) {
                tx.upsert_manual_flag(ctx.player, flag_id, status, Some(next_num))
                    .await?;
            }
        }
        let (quests, flags, grant, auto) = advance_quests(
            tx,
            ctx.catalog,
            ctx.player,
            &changes,
            &state_targets,
            now_secs,
        )
        .await?;
        if let Some((new_lv, _)) = grant.player_level_exp
            && last_leveled != Some(new_lv)
        {
            last_leveled = Some(new_lv);
            current.push(ProgressEvent::PlayerLevelReached { level: new_lv });
        }
        accumulated.quests.extend(quests);
        accumulated.flags.extend(flags);
        accumulated.grant.merge(grant);
        for id in auto {
            if !awarded.insert(id) {
                return Err(StoreError::InvalidSceneRequest.into());
            }
            current.extend(follow_up(ctx.catalog, id));
        }
    }
    Err(StoreError::InvalidSceneRequest.into())
}

pub fn claim_events(catalog: &Catalog, id: u32) -> Vec<ProgressEvent> {
    follow_up(catalog, id)
}

async fn advance_quests<T: ProgressionRepository>(
    tx: &mut T,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    changes: &BTreeMap<u32, u64>,
    state_targets: &BTreeMap<u32, u64>,
    now_secs: i64,
) -> Result<(Vec<pb::Quest>, Vec<u32>, GrantOutcome, Vec<u32>), ServiceError> {
    if changes.is_empty() && state_targets.is_empty() {
        return Ok((Vec::new(), Vec::new(), GrantOutcome::default(), Vec::new()));
    }
    let in_progress = tx.progress_quests(player).await?;
    let mut updated_quests = Vec::new();
    let mut auto = Vec::new();
    let mut added_flags = Vec::new();
    let mut grant = GrantOutcome::default();
    let mut player_lv_cache = None;
    let mut lh_primary_cache = None;

    for mut quest in in_progress {
        let mut touched = false;
        for cond in &mut quest.conditions {
            let need = catalog.achieve_count_param(cond.condition_id);
            let cur = if let Some(&increment) = changes.get(&cond.condition_id) {
                cond.progress
                    .saturating_add(u32::try_from(increment).unwrap_or(u32::MAX))
            } else if let Some(&target_val) = state_targets.get(&cond.condition_id) {
                cond.progress
                    .max(u32::try_from(target_val).unwrap_or(u32::MAX))
            } else {
                continue;
            };
            let progress = cur.min(need);
            let new_status = if cur >= need {
                QUEST_STATUS_COMPLETED
            } else {
                QUEST_STATUS_IN_PROGRESS
            };
            if cond.progress != progress || cond.status < new_status {
                cond.progress = progress.max(cond.progress);
                cond.status = cond.status.max(new_status);
                touched = true;
            }
        }
        if !touched {
            continue;
        }
        let cond_sets = catalog.quest_condition_sets(quest.quest_id);
        let satisfied = if cond_sets.is_empty() {
            !quest.conditions.is_empty()
                && quest
                    .conditions
                    .iter()
                    .all(|c| c.status >= QUEST_STATUS_COMPLETED)
        } else {
            cond_sets.iter().any(|set| {
                !set.is_empty()
                    && set.iter().all(|cid| {
                        quest
                            .conditions
                            .iter()
                            .any(|c| c.condition_id == *cid && c.status >= QUEST_STATUS_COMPLETED)
                    })
            })
        };
        if satisfied {
            if catalog.quest_is_immed_reward(quest.quest_id) {
                for cond in &mut quest.conditions {
                    cond.status = QUEST_STATUS_FINISH;
                }
                quest.status = QUEST_STATUS_FINISH;
                let first_completion = quest.complete_count == 0;
                if first_completion
                    && let Some(reward_id) = catalog.quest_reward_id(quest.quest_id, true)
                {
                    let lv = match player_lv_cache {
                        Some(lv) => lv,
                        None => {
                            let (lv, _) = tx.player_level_and_exp(player).await?;
                            player_lv_cache = Some(lv);
                            lv
                        }
                    };
                    if let Some(items) = resolve_reward(tx, catalog, player, reward_id, lv).await?
                        && !items.is_empty()
                    {
                        let g = grant_items(tx, catalog, player, &items).await?;
                        grant.merge(g);
                    }
                }
                if first_completion {
                    let lh_primary = match lh_primary_cache {
                        Some(v) => v,
                        None => {
                            let v = crate::lh_policy::is_lh_primary(
                                tx.load_onboarding(player).await?.as_ref(),
                            );
                            lh_primary_cache = Some(v);
                            v
                        }
                    };
                    if lh_primary {
                        let extra = crate::lh_policy::quest_completion_extra_items(quest.quest_id);
                        if !extra.is_empty()
                            && extra.iter().all(|&(id, _)| catalog.item_is_released(id))
                        {
                            let g = grant_items(tx, catalog, player, extra).await?;
                            grant.merge(g);
                        }
                        if quest.quest_id == crate::lh_policy::DAILY_TASK_UNLOCK_QUEST_ID {
                            let (_, daily_quests, _) =
                                crate::handlers::progression::ensure_daily_tasks_tx(
                                    tx,
                                    catalog,
                                    player,
                                    cn_day_number(now_secs),
                                )
                                .await?;
                            updated_quests.extend(daily_quests);
                        }
                        for &start_qid in
                            crate::lh_policy::quest_completion_start_quests(quest.quest_id)
                        {
                            if tx.get_quest(player, start_qid).await?.is_none()
                                && let Some(start_cfg) = catalog.quest_row(start_qid)
                            {
                                let start_cond_ids = catalog.quest_condition_ids(start_qid);
                                let start_conds = start_cond_ids
                                    .iter()
                                    .map(|&condition_id| QuestConditionRow {
                                        condition_id,
                                        progress: 0,
                                        status: QUEST_STATUS_IN_PROGRESS,
                                    })
                                    .collect();
                                let start_row = QuestRow {
                                    quest_id: start_qid,
                                    quest_type: start_cfg
                                        .get("new_type")
                                        .and_then(Value::as_i64)
                                        .and_then(|v| i32::try_from(v).ok())
                                        .unwrap_or(2),
                                    status: QUEST_STATUS_IN_PROGRESS,
                                    complete_count: 0,
                                    bonus_times: 0,
                                    activity_id: 0,
                                    conditions: start_conds,
                                };
                                tx.upsert_quest(player, &start_row).await?;
                                updated_quests.push(quest_wire(&start_row));
                                for fid in catalog.flag_ids_for_achieve_conditions(&start_cond_ids)
                                {
                                    if !catalog.is_default_scene_flag(fid)
                                        && !added_flags.contains(&fid)
                                    {
                                        added_flags.push(fid);
                                    }
                                }
                            }
                        }
                    }
                }
                quest.complete_count = quest.complete_count.saturating_add(1);
                auto.push(quest.quest_id);
                tx.upsert_quest(player, &quest).await?;
                updated_quests.push(quest_wire(&quest));

                if let Some(next_id) = catalog.quest_next_in_group(quest.quest_id)
                    && tx.get_quest(player, next_id).await?.is_none()
                    && let Some(next_cfg) = catalog.quest_row(next_id)
                {
                    let next_cond_ids = catalog.quest_condition_ids(next_id);
                    let mut next_conds = Vec::with_capacity(next_cond_ids.len());
                    for cid in &next_cond_ids {
                        next_conds.push(QuestConditionRow {
                            condition_id: *cid,
                            progress: 0,
                            status: QUEST_STATUS_IN_PROGRESS,
                        });
                    }
                    let next_quest = QuestRow {
                        quest_id: next_id,
                        quest_type: next_cfg
                            .get("new_type")
                            .and_then(Value::as_i64)
                            .and_then(|v| i32::try_from(v).ok())
                            .unwrap_or(quest.quest_type),
                        status: QUEST_STATUS_IN_PROGRESS,
                        complete_count: 0,
                        bonus_times: 1,
                        activity_id: quest.activity_id,
                        conditions: next_conds,
                    };
                    tx.upsert_quest(player, &next_quest).await?;
                    updated_quests.push(quest_wire(&next_quest));
                    for fid in catalog.flag_ids_for_achieve_conditions(&next_cond_ids) {
                        if !added_flags.contains(&fid) {
                            added_flags.push(fid);
                        }
                    }
                }
            } else {
                quest.status = QUEST_STATUS_COMPLETED;
                tx.upsert_quest(player, &quest).await?;
                updated_quests.push(quest_wire(&quest));
            }
        } else {
            tx.upsert_quest(player, &quest).await?;
            updated_quests.push(quest_wire(&quest));
        }
    }
    Ok((updated_quests, added_flags, grant, auto))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lh_types::PlayerId;

    #[test]
    fn progress_fact_identity_is_distinct_from_condition_scope() {
        let common = ProgressEvent::SideQuestClaimed {
            quest_id: 303021,
            scene_id: 3,
        };
        let left = ProgressFact {
            player: PlayerId(42),
            action: "rpc-1".into(),
            event: common.clone(),
        };
        let right = ProgressFact {
            player: PlayerId(42),
            action: "rpc-2".into(),
            event: common,
        };
        assert_ne!(left, right);
        assert_eq!(left.event, right.event);
        assert!(producer_supported(104));
        assert!(producer_supported(57));
    }
}
