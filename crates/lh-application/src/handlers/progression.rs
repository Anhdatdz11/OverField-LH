use crate::handlers::item_ops::resolve_reward;
use crate::settlement::SettlementReceiptRepository;
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::item_ops::{
        BAD_REQ, BatchInventoryRepository, GrantOutcome, ITEM_DAILY_POINT, InventoryDebits, OK,
        grant_items, map_status, push_grant_notices,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, OutboundCommand, Repository,
        StoreError, SubsystemHandler, UnitOfWork,
    },
};
use lh_domain::{
    DomainError,
    economy::cn_day_number,
    progression::{
        EventSlotCandidate, QUEST_STATUS_COMPLETED, QUEST_STATUS_FINISH, QUEST_STATUS_IN_PROGRESS,
        select_next_event_candidate, validate_quest_accept, validate_quest_claim,
    },
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

pub struct Progression;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct QuestConditionRow {
    pub condition_id: u32,
    pub progress: u32,
    pub status: i32,
}

#[derive(Clone, Debug)]
pub struct QuestRow {
    pub quest_id: u32,
    pub quest_type: i32,
    pub status: i32,
    pub complete_count: u32,
    pub bonus_times: u32,
    pub activity_id: u32,
    pub conditions: Vec<QuestConditionRow>,
}

#[derive(Clone, Debug)]
pub struct AchieveRow {
    pub achieve_id: u32,
    pub count: u64,
    pub finished: bool,
    pub finish_time: i64,
    pub rewarded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventSlotRow {
    pub scope: u32,
    pub slot: u32,
    pub generation: u64,
    pub quest_id: u32,
    pub period: i64,
}

/// Growth that a save already shows, whenever it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthCount {
    WeaponStrength,
    ArmorStrength,
    RaisedPosters,
    PosterRewards,
    StarSymbols,
    LifeSkillLevels,
    TeamMembers,
}

#[derive(Clone, Debug)]
pub struct DailyTaskState {
    pub reset_day: i64,
    pub tasks: BTreeMap<u32, u32>,
    pub today_converted: u32,
    pub exchange_times_left: u32,
    pub progress: u32,
}

pub trait ProgressionReader: Sync {
    fn rewarded_achieve_groups(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;
}

#[derive(Clone, Copy, Debug)]
pub struct CharacterGrowth {
    pub character_id: u32,
    pub level: u32,
    pub max_level: u32,
    pub star: u32,
}

pub trait ProgressionRepository: BatchInventoryRepository {
    fn is_level_reward_claimed(
        &mut self,
        player: PlayerId,
        level: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn mark_level_reward_claimed(
        &mut self,
        player: PlayerId,
        level: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn record_tutorial(
        &mut self,
        player: PlayerId,
        tutorial_id: u32,
        tutorial_name: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn event_history(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, i32, u32, u32)>, StoreError>> + Send;

    fn list_event_slots(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<EventSlotRow>, StoreError>> + Send;

    fn upsert_event_slot(
        &mut self,
        player: PlayerId,
        slot: &EventSlotRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn delete_event_slot(
        &mut self,
        player: PlayerId,
        scope: u32,
        slot: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn rearm_event_battle(
        &mut self,
        player: PlayerId,
        battle: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn progress_quests(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<QuestRow>, StoreError>> + Send;
    fn mark_progress_action(
        &mut self,
        player: PlayerId,
        key: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
    fn bp_progress(
        &mut self,
        player: PlayerId,
        scope: crate::progress_engine::PassScope,
        achieve: u32,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn add_bp_progress(
        &mut self,
        player: PlayerId,
        scope: crate::progress_engine::PassScope,
        achieve: u32,
        count: u64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn mark_bp_claim(
        &mut self,
        player: PlayerId,
        scope: crate::progress_engine::PassScope,
        achieve: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
    fn load_bp_selector_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<
        Output = Result<crate::handlers::events_and_activities::BattlePassSelectorRow, StoreError>,
    > + Send;
    fn login_days(
        &mut self,
        player: PlayerId,
        start: i64,
        end: i64,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn record_login_day_tx(
        &mut self,
        player: PlayerId,
        day: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn activity_achieve_claimed_at(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        achieve_id: u32,
    ) -> impl Future<Output = Result<Vec<(String, i64)>, StoreError>> + Send;
    fn count_characters_at_least(
        &mut self,
        player: PlayerId,
        min_level: u32,
        min_star: u32,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn collected_item_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn collected_item_ids_of_type(
        &mut self,
        player: PlayerId,
        collection_type: u32,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn completed_scenic_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn completed_challenge_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn completed_riddle_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn area_level_up_total(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn count_unlocked_areas(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn count_opened_treasure_boxes(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn ability_node_level_sum(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn growth_count(
        &mut self,
        player: PlayerId,
        kind: GrowthCount,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    /// Star tree progress that the original server sent with an imported save.
    fn imported_star_tree_counts(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeMap<u32, u64>, StoreError>> + Send;
    fn character_growth(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<CharacterGrowth>, StoreError>> + Send;
    /// Characters of the team in use, the captain first.
    fn active_team(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;
    /// Skill ID and level, over all characters.
    fn character_skill_levels(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, u32)>, StoreError>> + Send;
    fn count_gacha_records(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn dungeon_finish_counts(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, u64)>, StoreError>> + Send;
    fn count_won_encounters(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn garden_furniture_count(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u64, StoreError>> + Send;
    fn get_quest(
        &mut self,
        player: PlayerId,
        quest_id: u32,
    ) -> impl Future<Output = Result<Option<QuestRow>, StoreError>> + Send;

    fn upsert_quest(
        &mut self,
        player: PlayerId,
        quest: &QuestRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn get_achieve(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<Option<AchieveRow>, StoreError>> + Send;

    fn upsert_achieve(
        &mut self,
        player: PlayerId,
        achieve: &AchieveRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn mark_achieve_rewarded(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn is_achieve_claimed_anywhere(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn is_achieve_group_rewarded(
        &mut self,
        player: PlayerId,
        group_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn count_finished_achieves(
        &mut self,
        player: PlayerId,
        achieve_ids: &[u32],
    ) -> impl Future<Output = Result<usize, StoreError>> + Send;

    fn mark_achieve_group_rewarded(
        &mut self,
        player: PlayerId,
        group_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn get_manual_flag(
        &mut self,
        player: PlayerId,
        flag_id: u32,
    ) -> impl Future<Output = Result<Option<(i32, Option<u32>)>, StoreError>> + Send;

    fn upsert_manual_flag(
        &mut self,
        player: PlayerId,
        flag_id: u32,
        status: i32,
        dungeon_task_finish_num: Option<u32>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn daily_task_for_update(
        &mut self,
        player: PlayerId,
        today: i64,
    ) -> impl Future<Output = Result<DailyTaskState, StoreError>> + Send;

    fn save_daily_task(
        &mut self,
        player: PlayerId,
        state: &DailyTaskState,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_onboarding(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<crate::onboarding::OnboardingRow>, StoreError>> + Send;

    fn upsert_onboarding(
        &mut self,
        row: &crate::onboarding::OnboardingRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn has_onboarding_effect(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn claim_onboarding_effect(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
        receipt_json: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn read_onboarding_effect_receipt(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        effect_key: &str,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    fn count_onboarding_effects_with_prefix(
        &mut self,
        player: PlayerId,
        flow_version: u32,
        prefix: &str,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn is_story_rewarded(
        &mut self,
        player: PlayerId,
        story_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn mark_story_rewarded(
        &mut self,
        player: PlayerId,
        story_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn has_unlock_function(
        &mut self,
        player: PlayerId,
        function_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn has_any_character(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn create_player_garden_if_absent(
        &mut self,
        player: PlayerId,
        name: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn set_player_scene_pose(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        channel_label: u32,
        pos: [f64; 3],
        yaw: f64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn insert_retained_sections_if_absent(
        &mut self,
        player: PlayerId,
        sections: &std::collections::BTreeMap<String, String>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn read_retained_section(
        &mut self,
        player: PlayerId,
        section: &str,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    fn has_import_receipt(
        &mut self,
        player: PlayerId,
        section: &str,
        mapping_version: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn record_section_import_receipt(
        &mut self,
        player: PlayerId,
        section: &str,
        mapping_version: u32,
        receipt: &crate::handlers::gacha::GachaImportReceipt,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn upsert_archive_kv_if_absent(
        &mut self,
        player: PlayerId,
        key: &str,
        value: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn record_tutorial_if_absent(
        &mut self,
        player: PlayerId,
        tutorial_id: u32,
        tutorial_name: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn upsert_quest_monotonic(
        &mut self,
        player: PlayerId,
        quest: &QuestRow,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for Progression
where
    S: UnitOfWork + ProgressionReader,
    for<'a> S::Transaction<'a>:
        ProgressionRepository + crate::handlers::exploration::ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::PLAYER_LEVEL_REWARD_REQ,
        cmd::TUTORIAL_REQ,
        cmd::ACCEPT_QUEST_REQ,
        cmd::CLAIM_QUEST_REWARD_REQ,
        cmd::GET_ACHIEVE_GROUP_AWARD_REQ,
        cmd::GET_ACHIEVE_GROUP_LIST_REQ,
        cmd::GET_ONE_ACHIEVE_AWARD_REQ,
        cmd::MANUAL_FLAG_UNLOCK_REQ,
        cmd::MANUAL_FLAG_REWARD_REQ,
        cmd::DAILY_TASK_EXCHANGE_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        let now_secs = ctx.clock.unix_seconds();
        let today = cn_day_number(now_secs);
        match frame.msg_id {
            cmd::PLAYER_LEVEL_REWARD_REQ => {
                let req: pb::PlayerLevelRewardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "player_level_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((GrantOutcome::default(), Default::default()));
                    }
                    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                    if req.level == 0 || req.level > player_lv {
                        return Err(DomainError::NotEligible.into());
                    }
                    let row = ctx
                        .catalog
                        .player_level_row(req.level)
                        .ok_or(StoreError::MissingConfig)?;
                    let reward_id = row
                        .get("reward_i_d")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        .ok_or(StoreError::MissingConfig)?;
                    let items =
                        resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
                            .await?
                            .ok_or(StoreError::MissingConfig)?;
                    if items.is_empty() {
                        return Err(StoreError::MissingConfig.into());
                    }
                    if tx.is_level_reward_claimed(ctx.player, req.level).await? {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    tx.mark_level_reward_claimed(ctx.player, req.level).await?;
                    let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_LEVEL_REWARD_RSP,
                            OK,
                            &pb::PlayerLevelRewardRsp {
                                status: OK,
                                level: req.level,
                                items: grant.details.clone(),
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_LEVEL_REWARD_RSP,
                            code,
                            &pb::PlayerLevelRewardRsp {
                                status: code,
                                level: req.level,
                                items: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::TUTORIAL_REQ => {
                let req: pb::TutorialReq = decode(frame.payload)?;
                if req.tutorial_id == 0 || req.tutorial_name.len() > 128 {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::TUTORIAL_RSP,
                        BAD_REQ,
                        &pb::TutorialRsp { status: BAD_REQ },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "tutorial", &payload)
                        .await?
                        == MutationEffect::Applied
                    {
                        tx.record_tutorial(ctx.player, req.tutorial_id, &req.tutorial_name)
                            .await?;
                        if let Some(mut onboarding) = tx.load_onboarding(ctx.player).await?
                            && onboarding.origin == crate::onboarding::ORIGIN_NEW_DAY0
                            && req.tutorial_id > onboarding.last_checkpoint
                        {
                            onboarding.last_checkpoint = req.tutorial_id;
                            tx.upsert_onboarding(&onboarding).await?;
                        }
                        if req.tutorial_id == 9 {
                            return crate::onboarding::apply_open_space_transition_tx(
                                &mut tx,
                                ctx.catalog,
                                ctx.player,
                                req.tutorial_id,
                            )
                            .await;
                        }
                    }
                    Ok(None)
                }
                .await;
                match finish(tx, res).await {
                    Ok(open_space) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::TUTORIAL_RSP,
                            OK,
                            &pb::TutorialRsp { status: OK },
                        ));
                        if let Some(os) = open_space {
                            push_grant_notices(&mut out, &os.grant);
                            if let Some(quest) = os.quest {
                                out.push_notice(
                                    cmd::QUEST_NOTICE,
                                    pb::QuestNotice {
                                        status: OK,
                                        quests: vec![quest],
                                        ..Default::default()
                                    }
                                    .encode_to_vec(),
                                );
                            }
                            if !os.flags.is_empty() {
                                out.push_notice(
                                    cmd::FLAG_UNLOCK_ADD_NOTICE,
                                    pb::FlagUnlockAddNotice {
                                        status: OK,
                                        flag_ids: os.flags,
                                    }
                                    .encode_to_vec(),
                                );
                            }
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::TUTORIAL_RSP,
                            code,
                            &pb::TutorialRsp { status: code },
                        )))
                    }
                }
            }
            cmd::ACCEPT_QUEST_REQ => {
                let req: pb::AcceptQuestReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    let (resolved_quest_id, cfg) =
                        resolve_accept_quest(ctx.catalog, req.quest_id, req.quest_type)
                            .ok_or(StoreError::MissingConfig)?;
                    let existing = tx.get_quest(ctx.player, resolved_quest_id).await?;
                    if tx
                        .claim(ctx.player, ctx.request_key, "accept_quest", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                        && let Some(row) = existing
                    {
                        return Ok((quest_wire(&row), Vec::new()));
                    }
                    let new_account = crate::newcomer::is_new_account(
                        tx.load_onboarding(ctx.player).await?.as_ref(),
                    );
                    if new_account
                        && req.quest_type == pb::EQuestType::MainQuest as i32
                        && ctx.catalog.story_row(req.quest_id).is_some()
                    {
                        if let Some(pre_story) = ctx.catalog.story_pre_story_unlock(req.quest_id)
                            && !tx.is_story_rewarded(ctx.player, pre_story).await?
                        {
                            return Err(DomainError::NotEligible.into());
                        }
                        if let Some((lv_unlock, pre_chapter, pre_stories)) =
                            ctx.catalog.story_chapter_requirements(req.quest_id)
                        {
                            if lv_unlock > 0
                                && tx.player_level_and_exp(ctx.player).await?.0 < lv_unlock
                            {
                                return Err(DomainError::NotEligible.into());
                            }
                            if pre_chapter.is_some() {
                                for prev_id in pre_stories {
                                    if !tx.is_story_rewarded(ctx.player, prev_id).await? {
                                        return Err(DomainError::NotEligible.into());
                                    }
                                }
                            }
                        }
                    }
                    validate_quest_accept(existing.as_ref().map(|q| q.status))?;
                    let quest_type = if req.quest_type != 0 {
                        req.quest_type
                    } else {
                        cfg.get("new_type")
                            .and_then(Value::as_i64)
                            .and_then(|v| i32::try_from(v).ok())
                            .unwrap_or(0)
                    };
                    let mut conds = existing.map_or_else(Vec::new, |q| q.conditions);
                    if conds.is_empty() {
                        for condition_id in ctx.catalog.quest_condition_ids(resolved_quest_id) {
                            conds.push(QuestConditionRow {
                                condition_id,
                                progress: 0,
                                status: QUEST_STATUS_IN_PROGRESS,
                            });
                        }
                    }
                    let cond_ids: Vec<u32> = conds.iter().map(|c| c.condition_id).collect();
                    let added_flags: Vec<u32> = ctx
                        .catalog
                        .flag_ids_for_achieve_conditions(&cond_ids)
                        .into_iter()
                        .filter(|&fid| !ctx.catalog.is_default_scene_flag(fid))
                        .collect();
                    let row = QuestRow {
                        quest_id: resolved_quest_id,
                        quest_type,
                        status: QUEST_STATUS_IN_PROGRESS,
                        complete_count: 0,
                        bonus_times: 0,
                        activity_id: 0,
                        conditions: conds,
                    };
                    tx.upsert_quest(ctx.player, &row).await?;
                    if ctx.catalog.event_mission(resolved_quest_id).is_some() {
                        sync_event_slots(&mut tx, ctx.catalog, ctx.player, today).await?;
                    }
                    Ok((quest_wire(&row), added_flags))
                }
                .await;
                match finish(tx, res).await {
                    Ok((quest, added_flags)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::ACCEPT_QUEST_RSP,
                            OK,
                            &pb::AcceptQuestRsp {
                                status: OK,
                                quest: Some(quest),
                            },
                        ));
                        if !added_flags.is_empty() {
                            out.push_notice(
                                cmd::FLAG_UNLOCK_ADD_NOTICE,
                                pb::FlagUnlockAddNotice {
                                    status: OK,
                                    flag_ids: added_flags,
                                }
                                .encode_to_vec(),
                            );
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::ACCEPT_QUEST_RSP,
                            code,
                            &pb::AcceptQuestRsp {
                                status: code,
                                quest: None,
                            },
                        )))
                    }
                }
            }
            cmd::CLAIM_QUEST_REWARD_REQ => {
                let req: pb::ClaimQuestRewardReq = decode(frame.payload)?;
                let event = ctx.catalog.event_mission(req.quest_id);
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    let existing = tx.get_quest(ctx.player, req.quest_id).await?;
                    if tx
                        .claim(ctx.player, ctx.request_key, "claim_quest_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                            .await?
                            .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((
                            rsp,
                            GrantOutcome::default(),
                            Vec::new(),
                            None,
                            Default::default(),
                            false,
                        ));
                    }
                    if req.quest_type == pb::EQuestType::MainQuest as i32
                        && ctx.catalog.quest_row(req.quest_id).is_none()
                        && let Some(story) = ctx.catalog.story_row(req.quest_id)
                    {
                        if tx.is_story_rewarded(ctx.player, req.quest_id).await? {
                            return Err(DomainError::AlreadyClaimed.into());
                        }
                        if let Some(pre_story) = ctx.catalog.story_pre_story_unlock(req.quest_id)
                            && !tx.is_story_rewarded(ctx.player, pre_story).await?
                        {
                            return Err(DomainError::NotEligible.into());
                        }
                        let new_account = crate::newcomer::is_new_account(
                            tx.load_onboarding(ctx.player).await?.as_ref(),
                        );
                        if new_account
                            && let Some((lv_unlock, pre_chapter, pre_stories)) =
                                ctx.catalog.story_chapter_requirements(req.quest_id)
                        {
                            if lv_unlock > 0
                                && tx.player_level_and_exp(ctx.player).await?.0 < lv_unlock
                            {
                                return Err(DomainError::NotEligible.into());
                            }
                            if pre_chapter.is_some() {
                                for prev_id in pre_stories {
                                    if !tx.is_story_rewarded(ctx.player, prev_id).await? {
                                        return Err(DomainError::NotEligible.into());
                                    }
                                }
                            }
                        }
                        let chain = ctx.catalog.story_quest_chain(req.quest_id);
                        if chain.is_empty() {
                            return Err(DomainError::NotEligible.into());
                        }
                        for &qid in &chain {
                            let status = tx.get_quest(ctx.player, qid).await?.map(|q| q.status);
                            if status.is_none_or(|s| s < QUEST_STATUS_FINISH) {
                                return Err(DomainError::NotEligible.into());
                            }
                        }
                        let tail_id = *chain.last().ok_or(DomainError::NotEligible)?;
                        let mut tail = tx
                            .get_quest(ctx.player, tail_id)
                            .await?
                            .ok_or(DomainError::NotEligible)?;
                        tail.status = QUEST_STATUS_FINISH;
                        tail.complete_count = tail.complete_count.max(1);
                        let reward_id = story
                            .get("reward")
                            .and_then(Value::as_u64)
                            .and_then(|v| u32::try_from(v).ok())
                            .unwrap_or(0);
                        tx.mark_story_rewarded(ctx.player, req.quest_id).await?;
                        let grant = if reward_id > 0 {
                            crate::settlement::settle_progress_reward(
                                &mut tx,
                                ctx.catalog,
                                ctx.player,
                                req.quest_id,
                                reward_id,
                            )
                            .await?
                        } else {
                            GrantOutcome::default()
                        };
                        if req.quest_id == 1_000_001
                            && let Some(mut onboarding) = tx.load_onboarding(ctx.player).await?
                            && onboarding.origin == crate::onboarding::ORIGIN_NEW_DAY0
                        {
                            onboarding.phase = crate::onboarding::PHASE_COMPLETED.to_owned();
                            onboarding.last_checkpoint = onboarding.last_checkpoint.max(24);
                            tx.upsert_onboarding(&onboarding).await?;
                        }
                        let mut events = crate::handlers::item_ops::item_received_events(&grant);
                        if let Some((new_lv, _)) = grant.player_level_exp {
                            events.push(
                                lh_domain::progress_fact::ProgressEvent::PlayerLevelReached {
                                    level: new_lv,
                                },
                            );
                        }
                        let progress = if events.is_empty() {
                            Default::default()
                        } else {
                            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                                .await?
                        };
                        let rsp = pb::ClaimQuestRewardRsp {
                            status: OK,
                            quest: Some(quest_wire(&tail)),
                            items: grant.details.clone(),
                            random_quest_bonus: None,
                        };
                        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                            .await?;
                        return Ok((rsp, grant, Vec::new(), None, progress, false));
                    }
                    ctx.catalog
                        .quest_row(req.quest_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let mut row = existing.ok_or(DomainError::NotEligible)?;
                    if let Some((scene, _, _)) = event {
                        let slots =
                            sync_event_slots(&mut tx, ctx.catalog, ctx.player, today).await?;
                        if row.status == QUEST_STATUS_FINISH {
                            // A stale HUD (or legacy 3/2 save) can retry with a fresh packet id.
                            // Project the terminal 3/3 state without paying or rotating again.
                            let rsp = pb::ClaimQuestRewardRsp {
                                status: OK,
                                quest: Some(quest_wire(&row)),
                                ..Default::default()
                            };
                            tx.save_action_receipt(
                                ctx.player,
                                ctx.request_key,
                                rsp.encode_to_vec(),
                            )
                            .await?;
                            return Ok((
                                rsp,
                                GrantOutcome::default(),
                                Vec::new(),
                                None,
                                Default::default(),
                                true,
                            ));
                        }
                        validate_quest_claim(Some(row.status))?;
                        let current_slot = slots
                            .iter()
                            .copied()
                            .find(|s| s.quest_id == row.quest_id && s.scope == scene)
                            .ok_or(DomainError::NotEligible)?;
                        let reward_id = ctx
                            .catalog
                            .quest_reward_id(row.quest_id, row.complete_count == 0)
                            .unwrap_or(0);
                        let cond_ids: Vec<u32> =
                            row.conditions.iter().map(|c| c.condition_id).collect();
                        let removed_flags: Vec<u32> = ctx
                            .catalog
                            .flag_ids_for_achieve_conditions(&cond_ids)
                            .into_iter()
                            .filter(|&fid| {
                                ctx.catalog
                                    .flag_row(fid)
                                    .and_then(|r| r.get("icon_i_d"))
                                    .and_then(Value::as_u64)
                                    == Some(1)
                            })
                            .collect();
                        row.status = QUEST_STATUS_FINISH;
                        for condition in &mut row.conditions {
                            if condition.status == QUEST_STATUS_COMPLETED {
                                condition.status = QUEST_STATUS_FINISH;
                            }
                        }
                        row.complete_count = row.complete_count.saturating_add(1);
                        tx.upsert_quest(ctx.player, &row).await?;
                        let grant = if reward_id != 0 {
                            crate::settlement::settle_progress_reward(
                                &mut tx,
                                ctx.catalog,
                                ctx.player,
                                row.quest_id,
                                reward_id,
                            )
                            .await?
                        } else {
                            GrantOutcome::default()
                        };
                        let mut events =
                            crate::progress_engine::claim_events(ctx.catalog, row.quest_id);
                        events.extend(crate::handlers::item_ops::item_received_events(&grant));
                        let progress =
                            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                                .await?;
                        let next = rotate_event_slot(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            current_slot,
                            &slots,
                            today,
                        )
                        .await?;
                        let rsp = pb::ClaimQuestRewardRsp {
                            status: OK,
                            quest: Some(quest_wire(&row)),
                            items: grant.details.clone(),
                            random_quest_bonus: None,
                        };
                        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                            .await?;
                        return Ok((rsp, grant, removed_flags, next, progress, true));
                    }
                    validate_quest_claim(Some(row.status))?;
                    let reward_id = ctx
                        .catalog
                        .quest_reward_id(row.quest_id, row.complete_count == 0)
                        .unwrap_or(0);
                    let cond_ids: Vec<u32> =
                        row.conditions.iter().map(|c| c.condition_id).collect();
                    let removed_flags: Vec<u32> = ctx
                        .catalog
                        .flag_ids_for_achieve_conditions(&cond_ids)
                        .into_iter()
                        .filter(|&fid| {
                            ctx.catalog
                                .flag_row(fid)
                                .and_then(|r| r.get("icon_i_d"))
                                .and_then(Value::as_u64)
                                == Some(1)
                        })
                        .collect();
                    row.status = QUEST_STATUS_FINISH;
                    for condition in &mut row.conditions {
                        if condition.status == QUEST_STATUS_COMPLETED {
                            condition.status = QUEST_STATUS_FINISH;
                        }
                    }
                    row.complete_count = row.complete_count.saturating_add(1);
                    tx.upsert_quest(ctx.player, &row).await?;
                    let mut grant = crate::settlement::settle_progress_reward(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        row.quest_id,
                        reward_id,
                    )
                    .await?;
                    let mut extra_quests = Vec::new();
                    let mut extra_flags = Vec::new();
                    if row.complete_count == 1
                        && crate::newcomer::is_new_account(
                            tx.load_onboarding(ctx.player).await?.as_ref(),
                        )
                    {
                        let follow_up = crate::newcomer::after_first_completion_tx(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            row.quest_id,
                            today,
                        )
                        .await?;
                        grant.merge(follow_up.grant);
                        extra_quests = follow_up.quests;
                        extra_flags = follow_up.flags;
                    }
                    let mut events =
                        crate::progress_engine::claim_events(ctx.catalog, row.quest_id);
                    events.extend(crate::handlers::item_ops::item_received_events(&grant));
                    if let Some((new_lv, _)) = grant.player_level_exp {
                        events.push(
                            lh_domain::progress_fact::ProgressEvent::PlayerLevelReached {
                                level: new_lv,
                            },
                        );
                    }
                    let mut progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    progress.quests.extend(extra_quests);
                    for fid in extra_flags {
                        if !progress.flags.contains(&fid) {
                            progress.flags.push(fid);
                        }
                    }
                    let rsp = pb::ClaimQuestRewardRsp {
                        status: OK,
                        quest: Some(quest_wire(&row)),
                        items: grant.details.clone(),
                        random_quest_bonus: None,
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    Ok((rsp, grant, removed_flags, None, progress, true))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, grant, removed_flags, next, progress, publish)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CLAIM_QUEST_REWARD_RSP,
                            OK,
                            &rsp,
                        ));
                        if !removed_flags.is_empty() {
                            out.push_notice(
                                cmd::FLAG_UN_LOCK_REMOVE_NOTICE,
                                pb::FlagUnLockRemoveNotice {
                                    status: OK,
                                    flag_ids: removed_flags,
                                }
                                .encode_to_vec(),
                            );
                        }
                        if event.is_none() {
                            push_grant_notices(&mut out, &grant);
                        }
                        if publish {
                            if let Some((replacement, flag)) = next {
                                out.push_notice(
                                    cmd::FLAG_UNLOCK_ADD_NOTICE,
                                    pb::FlagUnlockAddNotice {
                                        status: OK,
                                        flag_ids: vec![flag],
                                    }
                                    .encode_to_vec(),
                                );
                                let real_complete = replacement.complete_count;
                                if real_complete > 0 {
                                    // E1 QuestSystem.UpdateQuest (@0x19B0719) only pins a new
                                    // SideQuest when `isNewQuest && CompleteTimes == 0`.
                                    // Emit two 1718 notices so the tracker pins first, then
                                    // restores true repeat count without unpinning.
                                    let mut step1_pin = replacement.clone();
                                    step1_pin.complete_count = 0;
                                    let mut first_quests: Vec<_> =
                                        rsp.quest.iter().cloned().collect();
                                    first_quests.push(step1_pin);
                                    out.push_notice(
                                        cmd::QUEST_NOTICE,
                                        pb::QuestNotice {
                                            status: OK,
                                            quests: first_quests,
                                            ..Default::default()
                                        }
                                        .encode_to_vec(),
                                    );
                                    out.push_notice(
                                        cmd::QUEST_NOTICE,
                                        pb::QuestNotice {
                                            status: OK,
                                            quests: vec![replacement],
                                            ..Default::default()
                                        }
                                        .encode_to_vec(),
                                    );
                                } else {
                                    let mut quests: Vec<_> =
                                        rsp.quest.clone().into_iter().collect();
                                    quests.push(replacement);
                                    out.push_notice(
                                        cmd::QUEST_NOTICE,
                                        pb::QuestNotice {
                                            status: OK,
                                            quests,
                                            ..Default::default()
                                        }
                                        .encode_to_vec(),
                                    );
                                }
                            } else {
                                out.push_notice(
                                    cmd::QUEST_NOTICE,
                                    pb::QuestNotice {
                                        status: OK,
                                        quests: rsp.quest.clone().into_iter().collect(),
                                        ..Default::default()
                                    }
                                    .encode_to_vec(),
                                );
                            }
                        }
                        if event.is_some() {
                            push_grant_notices(&mut out, &grant);
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CLAIM_QUEST_REWARD_RSP,
                            code,
                            &pb::ClaimQuestRewardRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::GET_ACHIEVE_GROUP_LIST_REQ => {
                let _: pb::GetAchieveGroupListReq = decode(frame.payload)?;
                let ids = ctx.store.rewarded_achieve_groups(ctx.player).await?;
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_ACHIEVE_GROUP_LIST_RSP,
                    OK,
                    &pb::GetAchieveGroupListRsp {
                        status: OK,
                        rewarded_group_id_lst: ids,
                    },
                )))
            }
            cmd::GET_ONE_ACHIEVE_AWARD_REQ => {
                let req: pb::GetOneAchieveAwardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "achieve_one_award", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp: pb::GetOneAchieveAwardRsp =
                            crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                                .await?
                                .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, None, Default::default()));
                    }
                    let (_, reward_id) = ctx
                        .catalog
                        .achieve_entry_reward(req.achieve_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let ach = tx
                        .get_achieve(ctx.player, req.achieve_id)
                        .await?
                        .ok_or(DomainError::NotEligible)?;
                    let goal = u64::from(ctx.catalog.achieve_count_param(req.achieve_id));
                    if !ach.finished || ach.count < goal {
                        return Err(DomainError::NotEligible.into());
                    }
                    if ach.rewarded {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    tx.mark_achieve_rewarded(ctx.player, req.achieve_id).await?;
                    let grant = crate::settlement::settle_progress_reward(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        req.achieve_id,
                        reward_id,
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    let rsp = pb::GetOneAchieveAwardRsp {
                        status: OK,
                        rewards: grant.details.clone(),
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    Ok((rsp, Some(grant), progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(grant) = grant {
                            push_grant_notices(&mut out, &grant);
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
                            code,
                            &pb::GetOneAchieveAwardRsp {
                                status: code,
                                rewards: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::GET_ACHIEVE_GROUP_AWARD_REQ => {
                let req: pb::GetAchieveGroupAwardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "achieve_group_award", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp: pb::GetAchieveGroupAwardRsp =
                            crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                                .await?
                                .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, None, Default::default()));
                    }
                    let quest_row = ctx
                        .catalog
                        .achieve_quest_by_group(req.group_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let reward_id = quest_row
                        .get("reward_i_d")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        .ok_or(StoreError::MissingConfig)?;
                    let entries = ctx
                        .catalog
                        .achieve_group_entries(req.group_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let achieve_ids: Vec<u32> = entries
                        .iter()
                        .filter_map(|e| {
                            e.get("achieve_condition_i_d")
                                .and_then(Value::as_u64)
                                .and_then(|v| u32::try_from(v).ok())
                        })
                        .collect();
                    if achieve_ids.is_empty() {
                        return Err(StoreError::MissingConfig.into());
                    }
                    if tx
                        .is_achieve_group_rewarded(ctx.player, req.group_id)
                        .await?
                    {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    for aid in achieve_ids {
                        let goal = u64::from(ctx.catalog.achieve_count_param(aid));
                        let ok = tx
                            .get_achieve(ctx.player, aid)
                            .await?
                            .is_some_and(|a| a.finished && a.count >= goal);
                        if !ok {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    tx.mark_achieve_group_rewarded(ctx.player, req.group_id)
                        .await?;
                    let grant = crate::settlement::settle_progress_reward(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        req.group_id,
                        reward_id,
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    let rsp = pb::GetAchieveGroupAwardRsp {
                        status: OK,
                        rewards: grant.details.clone(),
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    Ok((rsp, Some(grant), progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_ACHIEVE_GROUP_AWARD_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(grant) = grant {
                            push_grant_notices(&mut out, &grant);
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_ACHIEVE_GROUP_AWARD_RSP,
                            code,
                            &pb::GetAchieveGroupAwardRsp {
                                status: code,
                                rewards: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::MANUAL_FLAG_UNLOCK_REQ => {
                let req: pb::ManualFlagUnlockReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    let existing = tx.get_manual_flag(ctx.player, req.flag_id).await?;
                    let already = tx
                        .claim(ctx.player, ctx.request_key, "manual_flag_unlock", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied;
                    let entry = ctx
                        .catalog
                        .manual_flag_entry_detail(req.flag_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let finish_num = derive_manual_dungeon_num(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &entry,
                        existing.and_then(|(_, d)| d),
                    )
                    .await?;
                    let status = existing.map_or(0, |(st, _)| st);
                    if !already
                        && (existing.is_none() || existing.and_then(|(_, d)| d) != finish_num)
                    {
                        tx.upsert_manual_flag(ctx.player, req.flag_id, status, finish_num)
                            .await?;
                    }
                    let newly_unlocked = !already && existing.is_none();
                    let progress = if newly_unlocked
                        && let Some(scene_id) = ctx.catalog.flag_explore_scene(req.flag_id)
                    {
                        crate::progress_engine::consume(
                            &mut tx,
                            ctx,
                            ctx.request_key,
                            vec![
                                lh_domain::progress_fact::ProgressEvent::ExplorePointRecorded {
                                    scene_id,
                                    point_key: format!("flag:{}", req.flag_id),
                                },
                            ],
                        )
                        .await?
                    } else {
                        Default::default()
                    };
                    Ok((
                        pb::ManualFlag {
                            flag_id: req.flag_id,
                            status,
                            dungeon_task_finish_num: finish_num,
                        },
                        newly_unlocked,
                        progress,
                    ))
                }
                .await;
                match finish(tx, res).await {
                    Ok((flag, newly_unlocked, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::MANUAL_FLAG_UNLOCK_RSP,
                            OK,
                            &pb::ManualFlagUnlockRsp {
                                status: OK,
                                flag: Some(flag),
                            },
                        ));
                        if newly_unlocked {
                            out.push_notice(
                                cmd::FLAG_UNLOCK_ADD_NOTICE,
                                pb::FlagUnlockAddNotice {
                                    status: OK,
                                    flag_ids: vec![req.flag_id],
                                }
                                .encode_to_vec(),
                            );
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::MANUAL_FLAG_UNLOCK_RSP,
                            code,
                            &pb::ManualFlagUnlockRsp {
                                status: code,
                                flag: None,
                            },
                        )))
                    }
                }
            }
            cmd::MANUAL_FLAG_REWARD_REQ => {
                let req: pb::ManualFlagRewardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    let existing = tx.get_manual_flag(ctx.player, req.flag_id).await?;
                    if tx
                        .claim(ctx.player, ctx.request_key, "manual_flag_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp: pb::ManualFlagRewardRsp =
                            crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                                .await?
                                .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, None, Default::default()));
                    }
                    let entry = ctx
                        .catalog
                        .manual_flag_entry_detail(req.flag_id)
                        .ok_or(StoreError::MissingConfig)?;
                    if entry.unlock_reward_id == 0 {
                        return Err(StoreError::MissingConfig.into());
                    }
                    let (cur_status, stored_num) = existing.ok_or(DomainError::NotEligible)?;
                    if cur_status == pb::RewardStatus::Reward as i32 {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    let dungeon_num = derive_manual_dungeon_num(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &entry,
                        stored_num,
                    )
                    .await?;
                    tx.upsert_manual_flag(
                        ctx.player,
                        req.flag_id,
                        pb::RewardStatus::Reward as i32,
                        dungeon_num,
                    )
                    .await?;
                    let grant = crate::settlement::settle_progress_reward(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        req.flag_id,
                        entry.unlock_reward_id,
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    let rsp = pb::ManualFlagRewardRsp {
                        status: OK,
                        flag: Some(pb::ManualFlag {
                            flag_id: req.flag_id,
                            status: pb::RewardStatus::Reward as i32,
                            dungeon_task_finish_num: dungeon_num,
                        }),
                        items: grant.details.clone(),
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    Ok((rsp, Some(grant), progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::MANUAL_FLAG_REWARD_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(grant) = grant {
                            push_grant_notices(&mut out, &grant);
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::MANUAL_FLAG_REWARD_RSP,
                            code,
                            &pb::ManualFlagRewardRsp {
                                status: code,
                                flag: None,
                                items: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::DAILY_TASK_EXCHANGE_REQ => {
                let req: pb::DailyTaskExchangeReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "daily_task_exchange", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let st = tx.daily_task_for_update(ctx.player, today).await?;
                        return Ok((st, GrantOutcome::default()));
                    }
                    let is_day0_origin = tx
                        .load_onboarding(ctx.player)
                        .await?
                        .is_some_and(|r| r.origin == crate::onboarding::ORIGIN_NEW_DAY0);
                    if !crate::newcomer::daily_tasks_open_tx(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        is_day0_origin,
                    )
                    .await?
                    {
                        return Err(DomainError::NotEligible.into());
                    }
                    let mut st = tx.daily_task_for_update(ctx.player, today).await?;
                    let first_step_id = st.today_converted.saturating_add(1);
                    let default_row = ctx
                        .catalog
                        .daily_task_reward_row(first_step_id)
                        .or_else(|| ctx.catalog.daily_task_reward_row(1))
                        .ok_or(StoreError::MissingConfig)?;
                    let cost_item_id = default_row
                        .get("cost_item_i_d")
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        .unwrap_or(ITEM_DAILY_POINT);
                    let default_cost = default_row
                        .get("cost_item_num")
                        .and_then(Value::as_i64)
                        .unwrap_or(60);
                    let mut step_costs = Vec::with_capacity(st.exchange_times_left as usize);
                    for offset in 0..st.exchange_times_left {
                        let s = st.today_converted.saturating_add(offset + 1);
                        let r = ctx.catalog.daily_task_reward_row(s).unwrap_or(default_row);
                        let c = r
                            .get("cost_item_num")
                            .and_then(Value::as_i64)
                            .unwrap_or(default_cost);
                        step_costs.push(c);
                    }
                    let balance = tx.stackable_balance(ctx.player, cost_item_id).await?;
                    let (count, total_cost) = lh_domain::progression::quote_daily_exchange(
                        balance,
                        &step_costs,
                        req.exchange_all,
                        st.exchange_times_left,
                    )?;
                    debits
                        .spend(&mut tx, ctx.player, cost_item_id, total_cost)
                        .await?;
                    // Grant 1x item 125 (Prayer Stone) per daily exchange step
                    let grant =
                        grant_items(&mut tx, ctx.catalog, ctx.player, &[(125, count)]).await?;
                    st.today_converted = st.today_converted.saturating_add(count);
                    st.exchange_times_left = st.exchange_times_left.saturating_sub(count);
                    st.progress = st.progress.saturating_add(count);
                    tx.save_daily_task(ctx.player, &st).await?;
                    Ok((st, grant))
                }
                .await;
                match finish(tx, res).await {
                    Ok((st, grant)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::DAILY_TASK_EXCHANGE_RSP,
                            OK,
                            &pb::DailyTaskExchangeRsp {
                                status: OK,
                                rewards: grant.details.clone(),
                                today_converted: st.today_converted,
                                exchange_times_left: st.exchange_times_left,
                            },
                        ));
                        debits.push_with_grants(&mut out, ctx.catalog, grant);
                        out.push_notice(
                            cmd::DAILY_TASK_UPDATE_NOTICE,
                            pb::DailyTaskUpdateNotice {
                                status: OK,
                                tasks: st.tasks,
                                today_converted: st.today_converted,
                                exchange_times_left: st.exchange_times_left,
                                progress: st.progress,
                            }
                            .encode_to_vec(),
                        );
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::DAILY_TASK_EXCHANGE_RSP,
                            code,
                            &pb::DailyTaskExchangeRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

async fn derive_manual_dungeon_num<T: ProgressionRepository>(
    tx: &mut T,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    entry: &lh_catalog::ManualFlagEntry,
    stored: Option<u32>,
) -> Result<Option<u32>, StoreError> {
    if !entry.is_dungeon {
        return Ok(None);
    }
    let mut done = 0_u32;
    if let Some(did) = entry.dungeon_id {
        for aid in catalog.dungeon_quest_achieves(did) {
            let goal = u64::from(catalog.achieve_count_param(aid));
            if let Some(ach) = tx.get_achieve(player, aid).await?
                && ach.finished
                && ach.count >= goal
            {
                done = done.saturating_add(1);
            }
        }
    }
    Ok(Some(stored.unwrap_or(0).max(done)))
}

async fn sync_event_slots<T: ProgressionRepository>(
    tx: &mut T,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    today: i64,
) -> Result<Vec<EventSlotRow>, ServiceError> {
    let history = tx.event_history(player).await?;
    let active_events: BTreeMap<u32, u32> = history
        .iter()
        .filter(|(_, status, _, _)| {
            matches!(*status, QUEST_STATUS_IN_PROGRESS | QUEST_STATUS_COMPLETED)
        })
        .filter_map(|(qid, _, _, _)| {
            catalog
                .event_mission(*qid)
                .map(|(scene, _, _)| (*qid, scene))
        })
        .collect();
    let existing = tx.list_event_slots(player).await?;
    let mut live = Vec::new();
    let mut used_slots: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut assigned_quests = BTreeSet::new();
    for slot in existing {
        if active_events.get(&slot.quest_id) == Some(&slot.scope) {
            used_slots.entry(slot.scope).or_default().insert(slot.slot);
            assigned_quests.insert(slot.quest_id);
            live.push(slot);
        } else {
            tx.delete_event_slot(player, slot.scope, slot.slot).await?;
        }
    }
    for (quest_id, scope) in active_events {
        if assigned_quests.contains(&quest_id) {
            continue;
        }
        let taken = used_slots.entry(scope).or_default();
        let slot_idx = (0_u32..).find(|i| !taken.contains(i)).unwrap_or(0);
        taken.insert(slot_idx);
        let row = EventSlotRow {
            scope,
            slot: slot_idx,
            generation: 1,
            quest_id,
            period: today,
        };
        tx.upsert_event_slot(player, &row).await?;
        live.push(row);
    }
    Ok(live)
}

/// The CN event rows are singleton groups, with no published server draw
/// order. Balance repeats inside the same scene and keep active slots intact.
async fn rotate_event_slot<T: ProgressionRepository>(
    tx: &mut T,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    current_slot: EventSlotRow,
    active_slots: &[EventSlotRow],
    today: i64,
) -> Result<Option<(pb::Quest, u32)>, ServiceError> {
    let occupied: BTreeSet<u32> = active_slots
        .iter()
        .filter(|s| (s.scope, s.slot) != (current_slot.scope, current_slot.slot))
        .map(|s| s.quest_id)
        .collect();
    let history: BTreeMap<_, _> = tx
        .event_history(player)
        .await?
        .into_iter()
        .map(|(id, status, count, bonus)| (id, (status, count, bonus)))
        .collect();
    let candidates: Vec<EventSlotCandidate> = catalog
        .rows("Quest", "quest")
        .iter()
        .filter_map(|cfg| {
            let quest_id = u32::try_from(cfg["i_d"].as_u64()?).ok()?;
            if quest_id == current_slot.quest_id || occupied.contains(&quest_id) {
                return None;
            }
            let (status, complete_count, bonus_times) =
                history.get(&quest_id).copied().unwrap_or_default();
            if status != 0 && status != QUEST_STATUS_FINISH {
                return None;
            }
            let (map, flag_id, battle_id) = catalog.event_mission(quest_id)?;
            (map == current_slot.scope
                && catalog
                    .quest_reward_id(quest_id, complete_count == 0)
                    .is_some())
            .then_some(EventSlotCandidate {
                quest_id,
                complete_count,
                bonus_times,
                flag_id,
                battle_id,
            })
        })
        .collect();
    let Some(next) = select_next_event_candidate(&candidates) else {
        tx.delete_event_slot(player, current_slot.scope, current_slot.slot)
            .await?;
        return Ok(None);
    };
    let next_slot = EventSlotRow {
        scope: current_slot.scope,
        slot: current_slot.slot,
        generation: current_slot.generation.saturating_add(1),
        quest_id: next.quest_id,
        period: today,
    };
    tx.upsert_event_slot(player, &next_slot).await?;
    let row = QuestRow {
        quest_id: next.quest_id,
        quest_type: pb::EQuestType::SideQuest as i32,
        status: QUEST_STATUS_IN_PROGRESS,
        complete_count: next.complete_count,
        bonus_times: next.bonus_times,
        activity_id: 0,
        conditions: catalog
            .quest_condition_ids(next.quest_id)
            .into_iter()
            .map(|condition_id| QuestConditionRow {
                condition_id,
                progress: 0,
                status: QUEST_STATUS_IN_PROGRESS,
            })
            .collect(),
    };
    tx.rearm_event_battle(player, next.battle_id).await?;
    tx.upsert_quest(player, &row).await?;
    Ok(Some((quest_wire(&row), next.flag_id)))
}

pub async fn ensure_daily_tasks_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    today: i64,
) -> Result<(DailyTaskState, Vec<pb::Quest>, bool), StoreError> {
    let mut state = tx.daily_task_for_update(player, today).await?;
    let pool = catalog.random_event_quest_ids();
    if pool.is_empty() || (state.reset_day >= today && state.tasks.len() >= 4) {
        return Ok((state, Vec::new(), false));
    }
    state.reset_day = today;
    state.tasks.clear();
    let count = pool.len().min(4);
    let seed = (today.max(0) as u64).wrapping_mul(6364136223846793005) ^ u64::from(player.0);
    let mut idx_list: Vec<usize> = (0..pool.len()).collect();
    let mut seeded_quests = Vec::new();
    for slot in 1..=count {
        let pick_pos =
            usize::try_from((seed.wrapping_add(slot as u64 * 17)) % (idx_list.len() as u64))
                .unwrap_or(0);
        let qid = pool[idx_list.swap_remove(pick_pos)];
        state.tasks.insert(slot as u32, qid);
        let conditions = catalog
            .quest_condition_ids(qid)
            .into_iter()
            .map(|condition_id| QuestConditionRow {
                condition_id,
                progress: 0,
                status: QUEST_STATUS_IN_PROGRESS,
            })
            .collect();
        let row = QuestRow {
            quest_id: qid,
            quest_type: pb::EQuestType::RandomEventQuest as i32,
            status: QUEST_STATUS_IN_PROGRESS,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions,
        };
        tx.upsert_quest(player, &row).await?;
        seeded_quests.push(quest_wire(&row));
    }
    tx.save_daily_task(player, &state).await?;
    Ok((state, seeded_quests, true))
}

pub fn quest_wire(row: &QuestRow) -> pb::Quest {
    pb::Quest {
        quest_id: row.quest_id,
        conditions: row
            .conditions
            .iter()
            .map(|c| pb::Condition {
                condition_id: c.condition_id,
                progress: c.progress,
                // Legacy saves can contain Finish with a claimable child.
                status: if row.status == QUEST_STATUS_FINISH && c.status == QUEST_STATUS_COMPLETED {
                    QUEST_STATUS_FINISH
                } else {
                    c.status
                },
            })
            .collect(),
        status: row.status,
        complete_count: row.complete_count,
        bonus_times: row.bonus_times,
        activity_id: row.activity_id,
    }
}

/// Resolves `AcceptQuestReq` IDs strictly according to `req_type`.
/// Only `EQuestType::MainQuest` (1) resolves through `Story.story.quest_i_d`.
fn resolve_accept_quest(
    catalog: &lh_catalog::Catalog,
    req_id: u32,
    req_type: i32,
) -> Option<(u32, &Value)> {
    pb::EQuestType::try_from(req_type).ok()?;
    const MAIN_QUEST: i32 = pb::EQuestType::MainQuest as i32;
    let row_type = |cfg: &Value| {
        cfg.get("new_type")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .filter(|&t| t != 0)
    };

    if req_type == MAIN_QUEST {
        if let Some(story) = catalog.story_row(req_id) {
            let resolved_id = story
                .get("quest_i_d")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&id| id > 0)?;
            let cfg = catalog.quest_row(resolved_id)?;
            if row_type(cfg).is_some_and(|t| t != MAIN_QUEST) {
                return None;
            }
            return Some((resolved_id, cfg));
        }
        let cfg = catalog.quest_row(req_id)?;
        if row_type(cfg).is_some_and(|t| t != MAIN_QUEST) {
            return None;
        }
        return Some((req_id, cfg));
    }

    let cfg = catalog.quest_row(req_id)?;
    if req_type != 0 && row_type(cfg).is_some_and(|t| t != req_type) {
        return None;
    }
    Some((req_id, cfg))
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}

#[test]
fn finished_projection_repairs_legacy_claim_without_rewriting_progress() {
    let row = QuestRow {
        quest_id: 7,
        quest_type: 0,
        status: QUEST_STATUS_FINISH,
        complete_count: 2,
        activity_id: 0,
        bonus_times: 1,
        conditions: vec![QuestConditionRow {
            condition_id: 8,
            progress: 1,
            status: 2,
        }],
    };
    let wire = quest_wire(&row);
    assert_eq!(wire.conditions[0].status, QUEST_STATUS_FINISH);
    assert_eq!((wire.complete_count, wire.conditions[0].progress), (2, 1));
}
