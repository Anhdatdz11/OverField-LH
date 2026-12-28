use crate::handlers::{
    events_and_activities::{ActiveBattlePass, resolve_active_battle_pass_tx},
    item_ops::{GrantOutcome, grant_items, push_grant_notices, resolve_reward},
    progression::{
        AchieveRow, CharacterGrowth, GrowthCount, ProgressionRepository, QuestConditionRow,
        QuestRow, quest_wire,
    },
};
use crate::ports::{CommandContext, HandlerOutput, NoticeSink, UnitOfWork};
use lh_domain::{
    economy::{cn_day_number, cn_week_number},
    progress_fact::{ProgressEvent, ProgressFact, spending_condition},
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
pub enum AchieveCheckWindow {
    /// Standard persistent achievement (no daily/event login window).
    Permanent,
    /// Daily login check for `today` (CN day number).
    Daily { today: i64 },
    /// Event window login check (`start_day..=today`, `start_day = 0` for permanent activities).
    EventLogin { start_day: i64, today: i64 },
}

fn is_scenic_area_achieve(catalog: &Catalog, achieve_id: u32) -> bool {
    catalog
        .achieve_row(achieve_id)
        .and_then(|r| r.get("new_achieve_condition"))
        .and_then(Value::as_u64)
        == Some(11)
}

pub async fn is_activity_achieve_claimed_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    achieve_id: u32,
    client_seconds: i64,
    today: i64,
) -> Result<bool, StoreError> {
    let mut quest_owners: Vec<u32> = catalog
        .active_activity_ids_for("ActivityQuest", "activity_quest", None, client_seconds)
        .into_iter()
        .filter(|&act_id| {
            catalog
                .activity_quest_achieve_ids(act_id)
                .contains(&achieve_id)
        })
        .collect();
    if quest_owners.is_empty() {
        for row in catalog.rows("ActivityQuest", "activity_quest") {
            if let Some(id) = row
                .get("i_d")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                && catalog.activity_quest_achieve_ids(id).contains(&achieve_id)
            {
                quest_owners.push(id);
            }
        }
    }
    let mut regular_owners: Vec<(u32, u32)> = catalog
        .active_activity_ids_for(
            "ActivityRegular",
            "activity_regular",
            Some(4),
            client_seconds,
        )
        .into_iter()
        .filter_map(|act_id| {
            catalog
                .activity_regular_pool_type_for_achieve(act_id, achieve_id)
                .map(|pt| (act_id, pt))
        })
        .collect();
    if regular_owners.is_empty() {
        for row in catalog.rows("ActivityRegular", "activity_regular") {
            if let Some(id) = row
                .get("i_d")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                && let Some(pt) = catalog.activity_regular_pool_type_for_achieve(id, achieve_id)
            {
                regular_owners.push((id, pt));
            }
        }
    }
    if quest_owners.is_empty() && regular_owners.is_empty() {
        return Ok(false);
    }
    let quest_key = format!("quest:{achieve_id}");
    for act_id in quest_owners {
        let claims = tx
            .activity_achieve_claimed_at(player, act_id, achieve_id)
            .await?;
        if !claims.iter().any(|(k, _)| k == &quest_key) {
            return Ok(false);
        }
    }
    for (act_id, pt) in regular_owners {
        let daily = matches!(pt, 1 | 4);
        let claims = tx
            .activity_achieve_claimed_at(player, act_id, achieve_id)
            .await?;
        if !claims.iter().any(|(k, ts)| {
            crate::handlers::events_and_activities::is_regular_claim_active(
                k, true, *ts, achieve_id, daily, today,
            )
        }) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Conditions about what a world holds. A save answers them, so nothing is counted twice.
const WORLD_FINDS: [u32; 9] = [91, 92, 93, 94, 95, 96, 97, 98, 100];

async fn world_finds(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<BTreeMap<(u32, u32), u64>, StoreError> {
    let mut finds = catalog.world_finds(&tx.collected_item_ids(player).await?);
    for scenic in tx.completed_scenic_ids(player).await? {
        if let Some(world) = catalog.scenic_world(scenic) {
            *finds.entry((96, world)).or_default() += 1;
        }
    }
    Ok(finds)
}

/// What a character has reached, per achievement about it: level (35), stars (87) and breakthroughs
/// (90). The original server sent the owner's account 240 such counts, and all of them agree.
fn character_targets(catalog: &Catalog, growth: CharacterGrowth) -> Vec<(u32, u64)> {
    let CharacterGrowth {
        character_id,
        level,
        max_level,
        star,
    } = growth;
    [
        (35, level),
        (87, star),
        (90, catalog.character_break_level(character_id, max_level)),
    ]
    .into_iter()
    .filter(|&(_, reached)| reached > 0)
    .flat_map(|(kind, reached)| {
        catalog
            .progress_rules(kind, Some(character_id))
            .map(move |rule| (rule.id, u64::from(reached).min(rule.goal)))
    })
    .collect()
}

/// Brings stored progress up to what the save shows: world finds, explored worlds and character
/// growth from before they were counted, the days the player logged in, and the star tree counts an
/// imported save got from the original server. Returns the achievements of the page that grew.
pub async fn settle_world_progress_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    now_secs: i64,
) -> Result<Vec<pb::Achieve>, StoreError> {
    let mut targets = tx.imported_star_tree_counts(player).await?;
    targets.retain(|&id, _| catalog.moonstone_achieve_exists(id));
    let finds = world_finds(tx, catalog, player).await?;
    for (&(kind, world), &found) in &finds {
        for rule in catalog.progress_rules(kind, Some(world)) {
            let target = targets.entry(rule.id).or_default();
            *target = (*target).max(found);
        }
    }
    for growth in tx.character_growth(player).await? {
        targets.extend(character_targets(catalog, growth));
    }
    targets.extend(explored_targets(tx, catalog, player).await?);
    let days = tx.login_days(player, 0, i64::MAX).await?;
    targets.extend(
        catalog
            .progress_rules_of_kind(82)
            .filter(|rule| rule.function == PAGE_ACHIEVE)
            .map(|rule| (rule.id, days)),
    );
    let mut grown = Vec::new();
    for (achieve_id, target) in targets {
        let function = catalog
            .achieve_row(achieve_id)
            .map(|row| &row["new_function_of_achievement"]);
        if function.is_some_and(|function| *function == PASS_QUEST) {
            raise_pass_quest(tx, catalog, player, achieve_id, target, now_secs, now_secs).await?;
            continue;
        }
        let goal = u64::from(catalog.achieve_count_param(achieve_id));
        let target = target.min(goal);
        let mut row = tx
            .get_achieve(player, achieve_id)
            .await?
            .unwrap_or(AchieveRow {
                achieve_id,
                count: 0,
                finished: false,
                finish_time: 0,
                rewarded: false,
            });
        if row.count >= target {
            continue;
        }
        row.count = target;
        if target == goal && !row.finished {
            row.finished = true;
            row.finish_time = now_secs;
            grant_achieve_head(tx, catalog, player, achieve_id).await?;
        }
        tx.upsert_achieve(player, &row).await?;
        if function.is_some_and(|function| *function == PAGE_ACHIEVE) {
            grown.push(pb::Achieve {
                achieve_id,
                count: row.count,
            });
        }
    }
    Ok(grown)
}

/// Portraits that come with an achievement. The client asks for the list by itself. In the owner's
/// original save every character from level 20 on had its portrait and the one at level 1 did not.
async fn grant_achieve_head(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    achieve_id: u32,
) -> Result<(), StoreError> {
    if let Some(head) = catalog.head_for_achieve(achieve_id) {
        tx.grant_head(player, head).await?;
    }
    Ok(())
}

/// `Achieve.new_function_of_achievement` of a quest that only the Battle Pass counts.
const PASS_QUEST: u32 = 19;
/// The same for an achievement of the achievement page.
const PAGE_ACHIEVE: u32 = 23;

/// How far the player explored each world, for the conditions that ask for it (`SceneExplore`,
/// 113, in hundredths of a percent).
async fn explored_targets(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<BTreeMap<u32, u64>, StoreError> {
    let mut reached = BTreeMap::new();
    for (scene, total) in catalog.scene_progress_totals() {
        let mut rules = catalog.progress_rules(113, Some(scene)).peekable();
        if rules.peek().is_none() {
            continue;
        }
        let found = tx
            .count_onboarding_effects_with_prefix(player, 2, &format!("exp:{scene}:"))
            .await?;
        let degree = u64::from(found.min(total))
            .saturating_mul(10_000)
            .checked_div(u64::from(total))
            .unwrap_or(0);
        if degree > 0 {
            reached.extend(rules.map(|rule| (rule.id, degree.min(rule.goal))));
        }
    }
    Ok(reached)
}

/// Lifts a Battle Pass quest that follows a state to that state.
async fn raise_pass_quest(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    id: u32,
    reached: u64,
    client_secs: i64,
    now_secs: i64,
) -> Result<(), StoreError> {
    if let Some(active) = resolve_active_battle_pass_tx(tx, catalog, player, client_secs).await?
        && let Some((scope, _)) = pass_scope_for_active(catalog, &active, id, now_secs)
    {
        let counted = tx.bp_progress(player, scope, id).await?;
        if reached > counted {
            tx.add_bp_progress(player, scope, id, reached - counted)
                .await?;
        }
    }
    Ok(())
}

pub fn daily_regular_scope(today: i64) -> PassScope {
    PassScope {
        pass: 0,
        activity: 0,
        key: today,
        period: 1,
    }
}

/// Computes an achievement's progress directly from persisted state when derivable.
/// Returns `Ok(None)` when the condition cannot be inferred from stored rows.
pub async fn derived_achieve_count(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    achieve_id: u32,
    window: AchieveCheckWindow,
) -> Result<Option<u64>, StoreError> {
    let Some(row) = catalog.achieve_row(achieve_id) else {
        return Ok(None);
    };
    let first_param = row["param"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let cond = row.get("new_achieve_condition").and_then(Value::as_u64);
    match cond {
        Some(11) => {
            let Some(id) = first_param else {
                return Ok(None);
            };
            let scenic = tx.completed_scenic_ids(player).await?;
            let rel = catalog.area_relation_ids_for_cond(id, 11);
            if !rel.is_empty() {
                Ok(Some(
                    rel.into_iter().filter(|sid| scenic.contains(sid)).count() as u64,
                ))
            } else if !catalog.rows("Area", "area_relation_data").is_empty() {
                Ok(Some(0))
            } else {
                Ok(Some(u64::from(scenic.contains(&id))))
            }
        }
        Some(c @ 12..=17) => {
            let Some(area_id) = first_param else {
                return Ok(None);
            };
            let rel = catalog.area_relation_ids_for_cond(area_id, c as u32);
            if rel.is_empty() {
                return Ok(None);
            }
            let owned = tx.collected_item_ids(player).await?;
            Ok(Some(
                rel.into_iter().filter(|id| owned.contains(id)).count() as u64,
            ))
        }
        Some(18) => {
            let Some(area_id) = first_param else {
                return Ok(None);
            };
            let rel = catalog.area_relation_ids_for_cond(area_id, 18);
            if rel.is_empty() {
                return Ok(None);
            }
            let done = tx.completed_challenge_ids(player).await?;
            Ok(Some(
                rel.into_iter().filter(|id| done.contains(id)).count() as u64
            ))
        }
        Some(19) => {
            let Some(area_id) = first_param else {
                return Ok(None);
            };
            let rel = catalog.area_relation_ids_for_cond(area_id, 19);
            if rel.is_empty() {
                return Ok(None);
            }
            let done = tx.completed_riddle_ids(player).await?;
            Ok(Some(
                rel.into_iter().filter(|id| done.contains(id)).count() as u64
            ))
        }
        Some(79) => {
            let Some(min_lv) = first_param.filter(|&v| v > 0) else {
                return Ok(None);
            };
            Ok(Some(tx.count_characters_at_least(player, min_lv, 0).await?))
        }
        Some(82) => {
            let (start, end) = match window {
                AchieveCheckWindow::Daily { today } => (today, today),
                AchieveCheckWindow::EventLogin { start_day, today } => (start_day, today),
                AchieveCheckWindow::Permanent => (0, i64::MAX),
            };
            Ok(Some(tx.login_days(player, start, end).await?))
        }
        Some(120) => {
            let Some(min_star) = first_param.filter(|&v| v > 0) else {
                return Ok(None);
            };
            Ok(Some(
                tx.count_characters_at_least(player, 0, min_star).await?,
            ))
        }
        Some(136) => {
            let Some(qid) = first_param else {
                return Ok(None);
            };
            let done = tx
                .get_quest(player, qid)
                .await?
                .is_some_and(|q| q.status == QUEST_STATUS_FINISH || q.complete_count > 0);
            Ok(Some(u64::from(done)))
        }
        Some(140) => Ok(Some(tx.area_level_up_total(player).await?)),
        Some(141) => {
            let owned = tx.collected_item_ids(player).await?;
            let portal_catalog = catalog.collection_item_ids_of_type(5);
            let mut matched: BTreeSet<u32> = owned
                .into_iter()
                .filter(|id| portal_catalog.contains(id))
                .collect();
            matched.extend(tx.collected_item_ids_of_type(player, 5).await?);
            Ok(Some(matched.len() as u64))
        }
        Some(142) => Ok(Some(tx.completed_scenic_ids(player).await?.len() as u64)),
        Some(162) => {
            let history = tx.event_history(player).await?;
            let count = history
                .into_iter()
                .filter(|&(qid, status, complete_count, _)| {
                    (status == QUEST_STATUS_FINISH || complete_count > 0)
                        && catalog.quest_row(qid).is_some_and(|q| q["new_type"] == 2)
                })
                .count() as u64;
            Ok(Some(count))
        }
        // State-derivable conditions among the 22 pre-existing ActivityQuest codes:
        Some(2) => {
            let Some(item_id) = first_param.filter(|&v| v > 0) else {
                return Ok(None);
            };
            Ok(Some(
                tx.stackable_balance(player, item_id).await?.max(0) as u64
            ))
        }
        Some(38) if first_param.is_none() => Ok(Some(tx.count_gacha_records(player).await?)),
        Some(115) => Ok(Some(tx.count_won_encounters(player).await?)),
        Some(116) => {
            let total: u64 = tx
                .dungeon_finish_counts(player)
                .await?
                .into_iter()
                .map(|(_, n)| n)
                .fold(0_u64, u64::saturating_add);
            Ok(Some(total))
        }
        Some(117) => {
            let total: u64 = tx
                .dungeon_finish_counts(player)
                .await?
                .into_iter()
                .filter(|&(did, _)| {
                    catalog
                        .dungeon_row(did)
                        .is_some_and(|r| r["new_mission_type"] == 7)
                })
                .map(|(_, n)| n)
                .fold(0_u64, u64::saturating_add);
            Ok(Some(total))
        }
        Some(118) => Ok(Some(tx.completed_riddle_ids(player).await?.len() as u64)),
        Some(119) => Ok(Some(tx.count_opened_treasure_boxes(player).await?)),
        Some(129) => Ok(Some(tx.garden_furniture_count(player).await?)),
        Some(138) => Ok(Some(tx.ability_node_level_sum(player).await?)),
        Some(139) => Ok(Some(tx.count_unlocked_areas(player).await?)),
        Some(kind) if WORLD_FINDS.iter().any(|&known| u64::from(known) == kind) => {
            let Some(world) = first_param else {
                return Ok(None);
            };
            let finds = world_finds(tx, catalog, player).await?;
            Ok(Some(finds.get(&(kind as u32, world)).copied().unwrap_or(0)))
        }
        Some(123) => {
            let weapons = tx.growth_count(player, GrowthCount::WeaponStrength).await?;
            let armors = tx.growth_count(player, GrowthCount::ArmorStrength).await?;
            Ok(Some(weapons.saturating_add(armors)))
        }
        Some(125) => Ok(Some(
            tx.growth_count(player, GrowthCount::StarSymbols).await?,
        )),
        Some(134) => Ok(Some(
            tx.character_growth(player)
                .await?
                .into_iter()
                .map(|c| u64::from(catalog.character_break_level(c.character_id, c.max_level)))
                .fold(0, u64::saturating_add),
        )),
        Some(135) => Ok(Some(
            tx.growth_count(player, GrowthCount::TeamMembers).await?,
        )),
        Some(149) => Ok(Some(
            tx.growth_count(player, GrowthCount::ArmorStrength).await?,
        )),
        Some(151) => Ok(Some(
            tx.growth_count(player, GrowthCount::WeaponStrength).await?,
        )),
        Some(kind @ (157 | 158)) => Ok(Some(
            tx.character_skill_levels(player)
                .await?
                .into_iter()
                .filter(|&(id, _)| catalog.skill_is_ultimate(id) == Some(kind == 158))
                .map(|(_, level)| u64::from(level.saturating_sub(1)))
                .fold(0, u64::saturating_add),
        )),
        Some(159) => Ok(Some(
            tx.growth_count(player, GrowthCount::LifeSkillLevels)
                .await?,
        )),
        Some(160) => Ok(Some(
            tx.growth_count(player, GrowthCount::RaisedPosters).await?,
        )),
        Some(161) => Ok(Some(
            tx.growth_count(player, GrowthCount::PosterRewards).await?,
        )),
        Some(166) => {
            let Some(page) = first_param else {
                return Ok(None);
            };
            Ok(Some(
                tx.dungeon_finish_counts(player)
                    .await?
                    .into_iter()
                    .filter(|&(id, _)| catalog.manual_pages_for_dungeon(id).contains(&page))
                    .map(|(_, n)| n)
                    .fold(0, u64::saturating_add),
            ))
        }
        _ => Ok(None),
    }
}

/// Single authoritative count reader used by reward checks, AREA_ACHIEVE_LIST_RSP, and 1906.
/// Daily windows strictly read today's bucket and never fall back to permanent counters.
pub async fn effective_achieve_count(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    achieve_id: u32,
    window: AchieveCheckWindow,
) -> Result<u64, StoreError> {
    if let AchieveCheckWindow::Daily { today } = window {
        if catalog
            .achieve_row(achieve_id)
            .and_then(|r| r.get("new_achieve_condition"))
            .and_then(Value::as_u64)
            == Some(82)
        {
            return tx.login_days(player, today, today).await;
        }
        return tx
            .bp_progress(player, daily_regular_scope(today), achieve_id)
            .await;
    }
    if is_scenic_area_achieve(catalog, achieve_id) {
        return Ok(
            derived_achieve_count(tx, catalog, player, achieve_id, window)
                .await?
                .unwrap_or(0),
        );
    }
    let stored = tx
        .get_achieve(player, achieve_id)
        .await?
        .map_or(0, |r| r.count);
    let derived = derived_achieve_count(tx, catalog, player, achieve_id, window)
        .await?
        .unwrap_or(0);
    Ok(stored.max(derived))
}

/// Shared eligibility check executed inside the caller's reward transaction.
pub async fn is_achieve_satisfied(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    achieve_id: u32,
    window: AchieveCheckWindow,
) -> Result<bool, StoreError> {
    let target = u64::from(catalog.achieve_count_param(achieve_id));
    if matches!(window, AchieveCheckWindow::Daily { .. })
        || is_scenic_area_achieve(catalog, achieve_id)
    {
        return Ok(
            effective_achieve_count(tx, catalog, player, achieve_id, window).await? >= target,
        );
    }
    if tx
        .get_achieve(player, achieve_id)
        .await?
        .is_some_and(|r| r.finished)
    {
        return Ok(true);
    }
    Ok(effective_achieve_count(tx, catalog, player, achieve_id, window).await? >= target)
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
    pub wish_fragments: Vec<pb::MoonQuestGamePlayRewardNotice>,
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
    publish_wish_fragments(out, delta.wish_fragments);
    publish_achieves(out, delta.achieves, delta.finished_achieves);
}

pub(crate) fn publish_wish_fragments(
    out: &mut HandlerOutput,
    notices: Vec<pb::MoonQuestGamePlayRewardNotice>,
) {
    for notice in notices {
        out.push_notice(
            cmd::MOON_QUEST_GAME_PLAY_REWARD_NOTICE,
            notice.encode_to_vec(),
        );
    }
}

/// `Achieve.new_function_of_achievement` of something that can bring wish fragments.
const WISH_FRAGMENT_TASK: u32 = 32;
/// How many fragments one of them brings, once a day each. The game's data has the 23 tasks and their
/// texts but neither an amount nor a limit, so both are the project owner's
/// choice. The daily tasks that ask for 300 and 600 (521003, 520003) take 6 and 12 of them.
const WISH_FRAGMENTS: u32 = 50;

/// Counts a task for today and pays its fragments when it is done for the first time that day.
async fn count_wish_fragments(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    id: u32,
    increment: u64,
    today: i64,
) -> Result<Option<(GrantOutcome, pb::MoonQuestGamePlayRewardNotice)>, ServiceError> {
    let is_new_account = tx
        .load_onboarding(player)
        .await?
        .is_some_and(|row| row.origin == crate::onboarding::ORIGIN_NEW_DAY0);
    if !crate::newcomer::daily_tasks_open_tx(tx, catalog, player, is_new_account).await? {
        return Ok(None);
    }
    let scope = daily_regular_scope(today);
    let goal = u64::from(catalog.achieve_count_param(id));
    let before = tx.bp_progress(player, scope, id).await?;
    if before >= goal {
        return Ok(None);
    }
    tx.add_bp_progress(player, scope, id, increment).await?;
    if before.saturating_add(increment) < goal {
        return Ok(None);
    }
    let fragments = [(crate::handlers::item_ops::ITEM_DAILY_POINT, WISH_FRAGMENTS)];
    let grant = grant_items(tx, catalog, player, &fragments).await?;
    let notice = pb::MoonQuestGamePlayRewardNotice {
        status: 1,
        id: wish_fragment_text(id),
        rewards: grant.details.clone(),
    };
    Ok(Some((grant, notice)))
}

/// The client shows the text `MoonQuest_Tips` + id: 1000 for the beacon and 1101 to 1122 for the
/// others, in the order of the tasks 20010001 to 20010023. The game's own row for 1116, processing
/// furniture, has a text but no key, so the client cannot find it; making furniture stands in.
fn wish_fragment_text(task: u32) -> u32 {
    match task.saturating_sub(20_010_000) {
        0 | 1 => 1_000,
        17 => 1_113,
        at => 1_099 + at,
    }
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
            vec![
                (119, None, u64::from(*count)),
                (3, Some(*scene_id), u64::from(*count)),
            ]
        }
        FloorDropPickedUp { count } => vec![(83, None, u64::from(*count))],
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
        CharacterDied => vec![any(131)],
        CookingFailed => vec![any(23)],
        FriendAdded => vec![any(177)],
        MissionFinished {
            battle_id,
            mission_type,
            ..
        } => {
            let mut result = vec![one(4, *battle_id)];
            if *mission_type == 1 {
                if let Some(area_id) = catalog.area_id_for_scenic(*battle_id) {
                    result.push(one(11, area_id));
                } else if catalog.rows("Area", "area_relation_data").is_empty() {
                    result.push(one(11, *battle_id));
                }
                result.push(any(142));
            }
            result
        }
        CollectiblePickedUp {
            item_id,
            collection_type,
            ..
        } => {
            let mut result = Vec::new();
            if let Some((area_id, cond)) = catalog.area_collection_for_item(*item_id) {
                result.push(one(cond, area_id));
            }
            if *collection_type == 5 {
                result.push(any(141));
            }
            result
        }
        AreaLeveledUp { .. } => vec![any(140)],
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
            // Repeats count: the first world has 16 of them and an achievement asks for 50.
            if let Some(world) = catalog.mutated_space_world(*dungeon_id) {
                result.push(one(105, world));
            }
            for page in catalog.manual_pages_for_dungeon(*dungeon_id) {
                result.push(one(166, page));
            }
            result
        }
        ItemCrafted {
            profession,
            recipe_id,
            item_id,
            quantity,
        } => {
            let qty = u64::from(*quantity);
            let mut result: Vec<_> = catalog
                .life_craft_signals(*profession, *recipe_id, *item_id)
                .into_iter()
                .map(|(kind, id)| (kind, id, qty))
                .collect();
            if !result.is_empty() {
                result.push((2, Some(*item_id), qty));
            }
            if *profession == 1 {
                result.push((168, None, qty));
            }
            result
        }
        Gathered {
            scene_id,
            tool,
            items,
        } => {
            let Some(&kind) = [61, 62, 63, 64, 65, 66].get(*tool as usize) else {
                return Vec::new();
            };
            // Test row 60000171 of the condition: "探索收集5次，赶海采集伐木挖矿等".
            let mut result = vec![any(kind), any(83)];
            // One per plant, insect, vein, tree or spring, whatever it gives. The client names these
            // `CollectionGloves12` after `CollectionGloves` (61, "进行采集2次"); amounts are the
            // separate `CollectionGlovesGains` (67). In the owner's original save the items add up
            // to more than the world counts.
            if let Some(&in_world) = [107, 110, 109, 108, 111].get(*tool as usize) {
                result.push(one(in_world, *scene_id));
            }
            // `CatchTheSea` (76): the quest texts call the work with tool `EGatherType.Pick` "赶海" on
            // the beach (15001131), and the client lists both as one `EGatherType`.
            if kind == 66 {
                result.push(any(76));
            }
            for &(item, n) in items {
                result.push((kind + 6, Some(item), u64::from(n)));
                result.push((2, Some(item), u64::from(n)));
            }
            result
        }
        FishCaught { item_id, quantity } => {
            let qty = u64::from(*quantity);
            let mut result: Vec<_> = catalog
                .fish_signals(*item_id)
                .into_iter()
                .map(|(kind, id)| (kind, id, qty))
                .collect();
            result.push((2, Some(*item_id), qty));
            result
        }
        MonsterKilled {
            scene_id,
            dungeon_id,
            monster_id,
        } => {
            let mut result = vec![one(1, *monster_id), any(86)];
            if dungeon_id.is_none() {
                result.push(one(106, *scene_id));
            }
            result
        }
        ItemSpent { item_id, quantity } => {
            let Some(kind) = spending_condition(*item_id) else {
                return Vec::new();
            };
            vec![(kind, None, u64::from(*quantity))]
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
            vec![one(43, *scene_id), any(139), one(99, *scene_id)]
        }
        ItemReceived { item_id, quantity } => vec![
            (2, Some(*item_id), u64::from(*quantity)),
            (44, Some(*item_id), u64::from(*quantity)),
        ],
        SideQuestClaimed { scene_id, .. } => {
            vec![one(104, *scene_id), any(162), any(182)]
        }
        QuestClaimed { quest_id } => {
            let mut result = vec![one(136, *quest_id)];
            match catalog
                .quest_row(*quest_id)
                .and_then(|q| q["new_type"].as_u64())
            {
                Some(4) => result.push(any(84)),
                // `FinishWishQuest`. The client announces a finished daily task as a wish task:
                // `RandomEventQuest_Tips`, "【祈愿任务】{0} 已完成".
                Some(7) => result.push(any(179)),
                // `DelegateQuest`, shown to the player as a commission (`委托`).
                Some(8) => result.push(any(154)),
                _ => {}
            }
            result
        }
        CharacterBroke => vec![any(134)],
        // `CharacterVictory` and `CaptainVictory`. The original server counted the captain in both.
        FightWon { team } => {
            let mut result: Vec<_> = team.iter().map(|&id| one(88, id)).collect();
            result.extend(team.first().map(|&id| one(89, id)));
            result
        }
        SkillUpgraded { ultimate } => vec![any(if *ultimate { 158 } else { 157 })],
        LifeSkillUpgraded => vec![any(159)],
        TeamSaved {
            captain_changed: true,
            ..
        } => vec![any(128)],
        GearWorn {
            weapon,
            armors,
            posters,
        } => [(145, u32::from(*weapon)), (122, *armors), (155, *posters)]
            .into_iter()
            .filter(|&(_, count)| count > 0)
            .map(|(kind, count)| (kind, None, u64::from(count)))
            .collect(),
        GearStrengthened { armor } => vec![any(123), any(if *armor { 149 } else { 151 })],
        PosterStarRaised => vec![any(160)],
        PosterRewardClaimed => vec![any(161)],
        StarSymbolUnlocked => vec![any(125)],
        CaptainLookChanged => vec![any(143)],
        // Task 80100209 asks for an umbrella: "前往时装-更换雨伞1次", with parameter 2.
        UmbrellaChanged => vec![one(144, 2)],
        OutfitDyed => vec![any(164)],
        VitalityRefilled => vec![any(146)],
        EnergyRefilled => vec![any(147)],
        ShopPurchased { currency_id } => vec![one(153, *currency_id)],
        ChannelSwitched => vec![any(156)],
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
            | 11..=20
            | 22
            | 23
            | 26
            | 28
            | 34..=51
            | 55..=57
            | 61..=76
            | 79..=111
            | 113
            | 115..=120
            | 122..=131
            | 134..=136
            | 138..=151
            | 153..=162
            | 164..=168
            | 176
            | 177
            | 179
            | 182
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

/// Counts what a request did and what its transaction spent. Call it after the last price is paid.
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

/// Reports the one thing a request did.
pub async fn report<S: UnitOfWork>(
    tx: &mut impl ProgressionRepository,
    ctx: &CommandContext<'_, S>,
    event: ProgressEvent,
) -> Result<Delta, ServiceError> {
    consume(tx, ctx, ctx.request_key, vec![event]).await
}

async fn apply_facts<S: UnitOfWork>(
    tx: &mut impl ProgressionRepository,
    ctx: &CommandContext<'_, S>,
    facts: Vec<ProgressFact>,
) -> Result<Delta, ServiceError> {
    let mut current = Vec::new();
    if let Some(first) = facts.first() {
        if facts
            .iter()
            .any(|fact| fact.player != ctx.player || fact.action != first.action)
        {
            return Err(StoreError::InvalidSceneRequest.into());
        }
        if tx.mark_progress_action(ctx.player, &first.action).await? {
            current.extend(facts.into_iter().map(|f| f.event));
        }
    }
    // What this transaction really paid. A replayed request pays nothing, so it needs no marker.
    current.extend(
        tx.take_spent(ctx.player)
            .into_iter()
            .map(|(item_id, amount)| ProgressEvent::ItemSpent {
                item_id,
                quantity: u32::try_from(amount).unwrap_or(u32::MAX),
            }),
    );
    if current.is_empty() {
        return Ok(Delta::default());
    }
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
            if let ProgressEvent::DungeonCleared {
                abyss_season_id: Some(_),
                stars,
                ..
            } = &event
            {
                // Pass quest 80200303 asks for one star and reads "通关任意深渊关卡", clear any abyss
                // stage. The abyss page counts its own star goals (function 16) by itself.
                for rule in ctx.catalog.progress_rules_of_kind(58) {
                    if rule.function == PASS_QUEST {
                        let slot = state_targets.entry(rule.id).or_default();
                        *slot = (*slot).max(u64::from(*stars).clamp(1, rule.goal));
                    }
                }
            }
            if let ProgressEvent::CharacterGrowthUpdated { character_id } = &event {
                let grown = tx
                    .character_growth(ctx.player)
                    .await?
                    .into_iter()
                    .find(|c| c.character_id == *character_id);
                for (id, reached) in
                    grown.map_or_else(Vec::new, |c| character_targets(ctx.catalog, c))
                {
                    let slot = state_targets.entry(id).or_default();
                    *slot = (*slot).max(reached);
                }
                for rule in ctx.catalog.progress_rules_of_kind(79) {
                    let Some(&min_lv) = rule.parameters.first().filter(|&&v| v > 0) else {
                        continue;
                    };
                    let count = tx
                        .count_characters_at_least(ctx.player, min_lv, 0)
                        .await?
                        .min(rule.goal);
                    let slot = state_targets.entry(rule.id).or_default();
                    *slot = (*slot).max(count);
                }
                for rule in ctx.catalog.progress_rules_of_kind(120) {
                    let Some(&min_star) = rule.parameters.first().filter(|&&v| v > 0) else {
                        continue;
                    };
                    let count = tx
                        .count_characters_at_least(ctx.player, 0, min_star)
                        .await?
                        .min(rule.goal);
                    let slot = state_targets.entry(rule.id).or_default();
                    *slot = (*slot).max(count);
                }
                continue;
            }
            let found_in_world = match &event {
                ProgressEvent::CollectiblePickedUp { .. } => true,
                ProgressEvent::MissionFinished { mission_type, .. } => {
                    *mission_type == pb::EMissionType::ScenicSpot as i32
                }
                _ => false,
            };
            if found_in_world {
                for ((kind, world), found) in world_finds(tx, ctx.catalog, ctx.player).await? {
                    for rule in ctx.catalog.progress_rules(kind, Some(world)) {
                        let slot = state_targets.entry(rule.id).or_default();
                        *slot = (*slot).max(found.min(rule.goal));
                    }
                }
            }
            if let ProgressEvent::TeamSaved { members, .. } = &event {
                for rule in ctx.catalog.progress_rules_of_kind(135) {
                    let slot = state_targets.entry(rule.id).or_default();
                    *slot = (*slot).max(u64::from(*members).min(rule.goal));
                }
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
                state_targets.extend(explored_targets(tx, ctx.catalog, ctx.player).await?);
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
        let client_sec = ctx.clock.client_millis().div_euclid(1_000);
        let today = cn_day_number(now_secs);
        for (&id, &increment) in &changes {
            let Some(cfg) = ctx.catalog.achieve_row(id) else {
                continue;
            };
            if cfg["new_function_of_achievement"] == PASS_QUEST {
                if let Some(active) =
                    resolve_active_battle_pass_tx(tx, ctx.catalog, ctx.player, client_sec).await?
                    && let Some((scope, _)) =
                        pass_scope_for_active(ctx.catalog, &active, id, ctx.clock.unix_seconds())
                {
                    tx.add_bp_progress(ctx.player, scope, id, increment).await?;
                }
                continue;
            }
            if cfg["new_function_of_achievement"] == WISH_FRAGMENT_TASK {
                if let Some((grant, notice)) =
                    count_wish_fragments(tx, ctx.catalog, ctx.player, id, increment, today).await?
                {
                    current.extend(crate::handlers::item_ops::item_received_events(&grant));
                    accumulated.grant.merge(grant);
                    accumulated.wish_fragments.push(notice);
                }
                continue;
            }
            if ctx.catalog.is_daily_regular_achieve(id) {
                let scope = daily_regular_scope(today);
                tx.add_bp_progress(ctx.player, scope, id, increment).await?;
                if !is_activity_achieve_claimed_tx(
                    tx,
                    ctx.catalog,
                    ctx.player,
                    id,
                    client_sec,
                    today,
                )
                .await?
                {
                    let today_count = tx.bp_progress(ctx.player, scope, id).await?;
                    changed_achieves.insert(id, today_count);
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
            let derived = derived_achieve_count(
                tx,
                ctx.catalog,
                ctx.player,
                id,
                AchieveCheckWindow::Permanent,
            )
            .await?
            .unwrap_or(0);
            let is_scenic = is_scenic_area_achieve(ctx.catalog, id);
            let (prev_count, was_finished) = if is_scenic {
                let prev = derived.saturating_sub(increment);
                (prev, prev >= u64::from(goal))
            } else {
                (row.count, row.finished)
            };
            if is_scenic {
                row.count = derived;
            } else {
                row.count = row.count.saturating_add(increment).max(derived);
            }
            let now_finished = row.count >= u64::from(goal);
            let crossed = !was_finished && now_finished;
            if is_scenic {
                row.finished = now_finished;
                if crossed {
                    row.finish_time = ctx.clock.unix_seconds();
                }
            } else if crossed {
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
            let want_change = row.count > prev_count
                && !row.rewarded
                && (matches!(func, 2 | 9 | 18 | 20 | 23 | 24 | 25) || is_area);
            let want_finish = crossed && !row.rewarded && (matches!(func, 23 | 24) || is_area);
            if (want_change || want_finish)
                && !is_activity_achieve_claimed_tx(
                    tx,
                    ctx.catalog,
                    ctx.player,
                    id,
                    client_sec,
                    today,
                )
                .await?
            {
                if want_change {
                    changed_achieves.insert(id, row.count);
                }
                if want_finish {
                    finished_achieves.insert(id, row.finish_time);
                }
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
            if cfg["new_function_of_achievement"] == PASS_QUEST {
                raise_pass_quest(
                    tx,
                    ctx.catalog,
                    ctx.player,
                    id,
                    target_val,
                    client_sec,
                    now_secs,
                )
                .await?;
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
                grant_achieve_head(tx, ctx.catalog, ctx.player, id).await?;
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
                let want_change = row.count > prev_count
                    && !row.rewarded
                    && (matches!(func, 2 | 9 | 18 | 20 | 23 | 24 | 25) || is_area);
                let want_finish = crossed && !row.rewarded && (matches!(func, 23 | 24) || is_area);
                if (want_change || want_finish)
                    && !is_activity_achieve_claimed_tx(
                        tx,
                        ctx.catalog,
                        ctx.player,
                        id,
                        client_sec,
                        today,
                    )
                    .await?
                {
                    if want_change {
                        changed_achieves.insert(id, row.count);
                    }
                    if want_finish {
                        finished_achieves.insert(id, row.finish_time);
                    }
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
        if !grant.details.is_empty() {
            current.extend(crate::handlers::item_ops::item_received_events(&grant));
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
    let mut new_account_cache = None;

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
                    let new_account = match new_account_cache {
                        Some(known) => known,
                        None => {
                            let known = crate::newcomer::is_new_account(
                                tx.load_onboarding(player).await?.as_ref(),
                            );
                            new_account_cache = Some(known);
                            known
                        }
                    };
                    if new_account {
                        let follow_up = crate::newcomer::after_first_completion_tx(
                            tx,
                            catalog,
                            player,
                            quest.quest_id,
                            cn_day_number(now_secs),
                        )
                        .await?;
                        grant.merge(follow_up.grant);
                        updated_quests.extend(follow_up.quests);
                        for flag in follow_up.flags {
                            if !added_flags.contains(&flag) {
                                added_flags.push(flag);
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
