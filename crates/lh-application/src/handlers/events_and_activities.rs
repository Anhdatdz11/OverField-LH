use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        economy_and_inventory::EconomyRepository,
        exploration::{ExplorationRepository, PendingChestItem},
        item_ops::{
            BatchInventoryRepository, GrantOutcome, ITEM_STARSTONE, InventoryDebits, OK,
            grant_items, map_status, push_grant_notices, reply_bytes, resolve_reward,
        },
        progression::ProgressionRepository,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, record, recorded, replay, settle_in_tx},
};
use lh_domain::{
    DomainError,
    economy::{cn_day_number, cn_week_number},
    garden_activity::apply_battle_pass_exp,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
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

pub struct EventsAndActivities;

#[derive(Clone, Debug)]
pub struct ActivityStateRow {
    pub activity_id: u32,
    pub sub_key: String,
    pub progress: i64,
    pub claimed: bool,
    pub data_json: String,
    pub updated_at: i64,
}

#[derive(Clone, Debug)]
pub struct BattlePassRow {
    pub bp_id: u32,
    pub level: u32,
    pub current_exp: u32,
    pub total_exp: u32,
    pub week_exp: u32,
    pub is_paid: bool,
    pub claimed_free: Vec<u32>,
    pub claimed_paid: Vec<u32>,
    pub claimed_quests: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BattlePassSelectorRow {
    pub selected_bp_id: Option<u32>,
    pub rotation_mode: String,
    pub anchor_ym: i32,
    pub revision: u32,
    pub updated_at: i64,
}

impl Default for BattlePassSelectorRow {
    fn default() -> Self {
        Self {
            selected_bp_id: None,
            rotation_mode: "default".to_owned(),
            anchor_ym: 0,
            revision: 1,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveBattlePass {
    pub activity_id: u32,
    pub bp_id: u32,
    pub shop_id: u32,
    pub open_utc: i64,
    pub close_utc: i64,
    pub rotation_mode: String,
    pub revision: u32,
}

pub fn effective_bp_selector(mut row: BattlePassSelectorRow) -> BattlePassSelectorRow {
    if row.selected_bp_id.is_none() && row.rotation_mode == "default" {
        if let Ok(raw) = std::env::var("LH_BP_SEASON")
            && let Ok(bp_id) = raw.trim().parse::<u32>()
        {
            row.selected_bp_id = Some(bp_id);
        }
        if let Ok(mode) = std::env::var("LH_BP_ROTATION") {
            let trimmed = mode.trim();
            if matches!(trimmed, "default" | "manual" | "monthly") {
                row.rotation_mode = trimmed.to_owned();
            }
        }
        if let Ok(anchor) = std::env::var("LH_BP_ANCHOR_YM")
            && let Ok(ym) = anchor.trim().parse::<i32>()
        {
            row.anchor_ym = ym;
        }
    }
    row
}

pub async fn resolve_active_battle_pass(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
) -> Result<Option<ActiveBattlePass>, StoreError> {
    let selector = effective_bp_selector(store.load_bp_selector(player).await?);
    Ok(catalog
        .resolve_battle_pass_selection(
            client_seconds,
            selector.selected_bp_id,
            &selector.rotation_mode,
            selector.anchor_ym,
        )
        .map(
            |(activity_id, bp_id, shop_id, open_utc, close_utc)| ActiveBattlePass {
                activity_id,
                bp_id,
                shop_id,
                open_utc,
                close_utc,
                rotation_mode: selector.rotation_mode,
                revision: selector.revision,
            },
        ))
}

pub async fn resolve_active_battle_pass_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
) -> Result<Option<ActiveBattlePass>, StoreError> {
    let selector = effective_bp_selector(tx.load_bp_selector_tx(player).await?);
    Ok(catalog
        .resolve_battle_pass_selection(
            client_seconds,
            selector.selected_bp_id,
            &selector.rotation_mode,
            selector.anchor_ym,
        )
        .map(
            |(activity_id, bp_id, shop_id, open_utc, close_utc)| ActiveBattlePass {
                activity_id,
                bp_id,
                shop_id,
                open_utc,
                close_utc,
                rotation_mode: selector.rotation_mode,
                revision: selector.revision,
            },
        ))
}

#[derive(Clone, Debug)]
pub struct ActivityRecordRow {
    pub index: u32,
    pub item_id: u32,
    pub item_num: u32,
    pub draw_time: i64,
}

pub trait ActivitiesReader: Sync {
    fn list_turntable_records_page(
        &self,
        player: PlayerId,
        activity_id: u32,
        offset: u32,
        limit: u32,
    ) -> impl Future<Output = Result<(u32, Vec<ActivityRecordRow>), StoreError>> + Send;

    fn load_activity_state(
        &self,
        player: PlayerId,
        activity_id: u32,
        sub_key: &str,
    ) -> impl Future<Output = Result<Option<ActivityStateRow>, StoreError>> + Send;

    fn list_activity_states(
        &self,
        player: PlayerId,
        activity_id: u32,
    ) -> impl Future<Output = Result<Vec<ActivityStateRow>, StoreError>> + Send;

    fn list_battle_pass_rows(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<BattlePassRow>, StoreError>> + Send;

    #[expect(clippy::type_complexity)]
    fn list_bp_progress(
        &self,
        player: PlayerId,
        pass_id: u32,
        activity_id: u32,
        day_key: i64,
        week_key: i64,
    ) -> impl Future<Output = Result<(Vec<(u32, i64, u64)>, u64), StoreError>> + Send;

    fn load_bp_selector(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BattlePassSelectorRow, StoreError>> + Send;
}

pub trait ActivitiesRepository:
    crate::handlers::progression::ProgressionRepository + SettlementReceiptRepository
{
    fn load_activity_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        sub_key: &str,
    ) -> impl Future<Output = Result<Option<ActivityStateRow>, StoreError>> + Send;

    fn list_activity_states_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
    ) -> impl Future<Output = Result<Vec<ActivityStateRow>, StoreError>> + Send;

    fn save_activity_tx(
        &mut self,
        player: PlayerId,
        row: &ActivityStateRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_battle_pass_tx(
        &mut self,
        player: PlayerId,
        bp_id: u32,
    ) -> impl Future<Output = Result<BattlePassRow, StoreError>> + Send;

    fn save_battle_pass_tx(
        &mut self,
        player: PlayerId,
        row: &BattlePassRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn save_bp_selector_tx(
        &mut self,
        player: PlayerId,
        row: &BattlePassSelectorRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    #[expect(clippy::type_complexity)]
    fn list_bp_progress_tx(
        &mut self,
        player: PlayerId,
        pass_id: u32,
        activity_id: u32,
        day_key: i64,
        week_key: i64,
    ) -> impl Future<Output = Result<(Vec<(u32, i64, u64)>, u64), StoreError>> + Send;

    fn activity_record_counts_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
    ) -> impl Future<Output = Result<BTreeMap<u32, u32>, StoreError>> + Send;

    fn insert_activity_record_tx(
        &mut self,
        player: PlayerId,
        activity_id: u32,
        row: &ActivityRecordRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for EventsAndActivities
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository + EconomyRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::CREATE_PAY_ORDER_REQ,
        cmd::ACTIVITY_SIGN_IN_REQ,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        cmd::ACTIVITY_REGULAR_REWARD_REQ,
        cmd::ACTIVITY_GIFT_REWARD_REQ,
        cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ,
        cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ,
        cmd::ACTIVITY_TURNTABLE_DRAW_REQ,
        cmd::ACTIVITY_TURNTABLE_RECORD_REQ,
        cmd::RESTAURANT_GAME_INFO_REQ,
        cmd::RESTAURANT_GAME_OPERATE_REQ,
        cmd::RESTAURANT_GAME_EAT_REQ,
        cmd::RESTAURANT_GAME_QUEST_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_REWARD_REQ,
        cmd::ACTIVITY_SANDBAG_HIT_REQ,
        cmd::ACTIVITY_KOI_USE_ITEM_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::CREATE_PAY_ORDER_REQ => Ok(refuse_pay_order()),
            cmd::ACTIVITY_SIGN_IN_REQ => handle_sign_in(ctx, frame).await,
            cmd::ACTIVITY_QUEST_REWARD_REQ => handle_quest_reward(ctx, frame).await,
            cmd::ACTIVITY_REGULAR_REWARD_REQ => handle_regular_reward(ctx, frame).await,
            cmd::ACTIVITY_GIFT_REWARD_REQ => handle_gift_reward(ctx, frame).await,
            cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_REQ => handle_bp_buy_exp(ctx, frame).await,
            cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_REQ => {
                handle_bp_level_reward(ctx, frame).await
            }
            cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_REQ => {
                handle_bp_quest_reward(ctx, frame).await
            }
            cmd::ACTIVITY_TURNTABLE_DRAW_REQ => handle_turntable_draw(ctx, frame).await,
            cmd::ACTIVITY_TURNTABLE_RECORD_REQ => handle_turntable_record(ctx, frame).await,
            cmd::RESTAURANT_GAME_INFO_REQ => handle_restaurant_info(ctx, frame).await,
            cmd::RESTAURANT_GAME_OPERATE_REQ => handle_restaurant_operate(ctx, frame).await,
            cmd::RESTAURANT_GAME_EAT_REQ => handle_restaurant_eat(ctx, frame).await,
            cmd::RESTAURANT_GAME_QUEST_REWARD_REQ => handle_restaurant_quest(ctx, frame).await,
            cmd::ACTIVITY_SANDBAG_REWARD_REQ => handle_sandbag_reward(ctx, frame).await,
            cmd::ACTIVITY_SANDBAG_HIT_REQ => handle_sandbag_hit(ctx, frame).await,
            cmd::ACTIVITY_KOI_USE_ITEM_REQ => handle_koi_use_item(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClaimCadence {
    Once,
    Daily,
}

async fn consume_grant_items<S>(
    tx: &mut impl ActivitiesRepository,
    ctx: &CommandContext<'_, S>,
    grant: &GrantOutcome,
) -> Result<crate::progress_engine::Delta, ServiceError>
where
    S: UnitOfWork,
{
    let events = crate::handlers::item_ops::item_received_events(grant);
    crate::progress_engine::consume(tx, ctx, ctx.request_key, events).await
}

fn activity_instance_is_open(
    catalog: &lh_catalog::Catalog,
    table: &str,
    section: &str,
    required_type: Option<u32>,
    activity_id: u32,
    client_sec: i64,
) -> bool {
    catalog.rows("Activity", "activity").is_empty()
        || catalog
            .active_activity_ids_for(table, section, required_type, client_sec)
            .contains(&activity_id)
}

async fn grant_and_save_activity_claim(
    tx: &mut impl ActivitiesRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    activity_id: u32,
    sub_key: String,
    pairs: &[(u32, u32)],
    now: i64,
) -> Result<GrantOutcome, ServiceError> {
    let grant = if pairs.is_empty() {
        GrantOutcome::default()
    } else {
        grant_items(tx, catalog, player, pairs).await?
    };
    tx.save_activity_tx(
        player,
        &ActivityStateRow {
            activity_id,
            sub_key,
            progress: 1,
            claimed: true,
            data_json: "{}".into(),
            updated_at: now,
        },
    )
    .await?;
    Ok(grant)
}

fn activity_login_window(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    now: i64,
    client_sec: i64,
) -> crate::progress_engine::AchieveCheckWindow {
    let today = cn_day_number(now);
    let start_day = match catalog.activity_window(activity_id) {
        Some((start, _)) if start > 0 => {
            today - (cn_day_number(client_sec) - cn_day_number(start)).max(0)
        }
        _ => 0,
    };
    crate::progress_engine::AchieveCheckWindow::EventLogin { start_day, today }
}

async fn handle_sign_in<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivitySignInReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let payload = req.encode_to_vec();
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivitySignInRsp,
            GrantOutcome,
            Option<i64>,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if let Some(rsp) = recorded::<pb::ActivitySignInRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "activity_sign_in",
            &payload,
        )
        .await?
        {
            return Ok((rsp, GrantOutcome::default(), None, Default::default()));
        }
        let schedule = ctx.catalog.sign_schedule(req.activity_id);
        let id = schedule.map(|(id, _)| id).or_else(|| {
            ctx.catalog
                .rows("Activity", "activity")
                .is_empty()
                .then_some(req.activity_id)
        });
        let pairs = id
            .and_then(|id| ctx.catalog.activity_sign_rewards(id, req.day))
            .ok_or(ServiceError::Domain(DomainError::MissingConfig))?;
        let mut mask = 0;
        let mut client_seconds = None;
        if let Some((_, days)) = schedule {
            let now_client = ctx.clock.client_millis().div_euclid(1000);
            let info = sign_state(
                &mut tx,
                ctx.catalog,
                ctx.player,
                req.activity_id,
                days,
                now_client,
                now,
            )
            .await?;
            let Some(info) = info.filter(|info| req.day >= 1 && req.day <= info.login_day) else {
                return Err(DomainError::NotEligible.into());
            };
            mask = info.reward_id;
            client_seconds = Some(now_client);
        }
        let sub_key = format!("sign:{}", req.day);
        if tx
            .load_activity_tx(ctx.player, req.activity_id, &sub_key)
            .await?
            .is_some_and(|r| r.claimed)
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant = if pairs.is_empty() {
            GrantOutcome::default()
        } else {
            grant_items(&mut tx, ctx.catalog, ctx.player, &pairs).await?
        };
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key,
                progress: 1,
                claimed: true,
                data_json: "{}".into(),
                updated_at: now,
            },
        )
        .await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivitySignInRsp {
            status: OK,
            day: req.day,
            reward_id: mask | 1_u32.checked_shl(req.day).unwrap_or_default(),
            rewards: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, client_seconds, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, client_seconds, progress)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_SIGN_IN_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            if let Some(now_client) = client_seconds
                && let Some(notice) =
                    build_sign_notice(ctx.store, ctx.catalog, ctx.player, now_client, now).await?
            {
                out.push_notice(cmd::ACTIVITY_SIGN_IN_DATA_NOTICE, notice.encode_to_vec());
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_SIGN_IN_RSP,
                status,
                pb::ActivitySignInRsp {
                    status,
                    day: req.day,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

/// Strictly isolated from `Explore Dispatch` (`player_explore_dispatches`): `ActivityQuest1001` and all
/// activity quests live strictly inside `player_activities`.
async fn handle_quest_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivityQuestRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let payload = req.encode_to_vec();
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let result: Result<
        (
            pb::ActivityQuestRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = if req.is_progress {
        let Some((cond_id, cond_num, rew_id, rew_cnt)) = ctx
            .catalog
            .activity_quest_progress_reward(req.activity_id, req.param)
        else {
            let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
            return Ok(reply_bytes(
                cmd::ACTIVITY_QUEST_REWARD_RSP,
                status,
                pb::ActivityQuestRewardRsp {
                    status,
                    param: req.param,
                    is_progress: req.is_progress,
                    ..Default::default()
                }
                .encode_to_vec(),
            ));
        };
        let sub_key = format!("quest_progress:{}", req.param);
        let mut tx = ctx.store.begin().await?;
        let res: Result<
            (
                pb::ActivityQuestRewardRsp,
                GrantOutcome,
                crate::progress_engine::Delta,
                bool,
            ),
            ServiceError,
        > = async {
            if let Some(rsp) = recorded::<pb::ActivityQuestRewardRsp>(
                &mut tx,
                ctx.player,
                ctx.request_key,
                "activity_quest_progress",
                &payload,
            )
            .await?
            {
                return Ok((rsp, GrantOutcome::default(), Default::default(), true));
            }
            if !activity_instance_is_open(
                ctx.catalog,
                "ActivityQuest",
                "activity_quest",
                None,
                req.activity_id,
                client_sec,
            ) {
                return Err(StoreError::MissingConfig.into());
            }
            if tx
                .load_activity_tx(ctx.player, req.activity_id, &sub_key)
                .await?
                .is_some_and(|r| r.claimed)
            {
                return Err(DomainError::AlreadyClaimed.into());
            }
            if cond_id != 0 && cond_num > 0 {
                let bal = tx.stackable_balance(ctx.player, cond_id).await?;
                if bal < i64::from(cond_num) {
                    return Err(DomainError::NotEligible.into());
                }
            }
            let grant = grant_and_save_activity_claim(
                &mut tx,
                ctx.catalog,
                ctx.player,
                req.activity_id,
                sub_key,
                &[(rew_id, rew_cnt)],
                now,
            )
            .await?;
            let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
            let mut claimed = 0;
            for index in ctx.catalog.activity_quest_progress_indexes(req.activity_id) {
                let key = format!("quest_progress:{index}");
                if tx
                    .load_activity_tx(ctx.player, req.activity_id, &key)
                    .await?
                    .is_some_and(|row| row.claimed)
                {
                    claimed |= milestone_bit(index);
                }
            }
            let rsp = pb::ActivityQuestRewardRsp {
                status: OK,
                param: req.param,
                // The client reads this as every claimed milestone, one bit each, not as an item
                // (`ActivitySystem.OnSevenDayQuestAchieveReward`).
                reward_id: claimed,
                is_progress: true,
                rewards: grant.details.clone(),
            };
            let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
            Ok((rsp, grant, progress, false))
        }
        .await;
        finish(tx, res).await
    } else if let Some(pairs) = ctx
        .catalog
        .activity_quest_achieve_rewards(req.activity_id, req.param)
    {
        let sub_key = format!("quest:{}", req.param);
        let mut tx = ctx.store.begin().await?;
        let res: Result<
            (
                pb::ActivityQuestRewardRsp,
                GrantOutcome,
                crate::progress_engine::Delta,
                bool,
            ),
            ServiceError,
        > = async {
            if let Some(rsp) = recorded::<pb::ActivityQuestRewardRsp>(
                &mut tx,
                ctx.player,
                ctx.request_key,
                "activity_quest_achieve",
                &payload,
            )
            .await?
            {
                return Ok((rsp, GrantOutcome::default(), Default::default(), true));
            }
            if !activity_instance_is_open(
                ctx.catalog,
                "ActivityQuest",
                "activity_quest",
                None,
                req.activity_id,
                client_sec,
            ) {
                return Err(StoreError::MissingConfig.into());
            }
            if tx
                .load_activity_tx(ctx.player, req.activity_id, &sub_key)
                .await?
                .is_some_and(|r| r.claimed)
            {
                return Err(DomainError::AlreadyClaimed.into());
            }
            if !crate::progress_engine::is_achieve_satisfied(
                &mut tx,
                ctx.catalog,
                ctx.player,
                req.param,
                crate::progress_engine::AchieveCheckWindow::Permanent,
            )
            .await?
            {
                return Err(DomainError::NotEligible.into());
            }
            let grant = grant_and_save_activity_claim(
                &mut tx,
                ctx.catalog,
                ctx.player,
                req.activity_id,
                sub_key,
                &pairs,
                now,
            )
            .await?;
            let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
            let rsp = pb::ActivityQuestRewardRsp {
                status: OK,
                param: req.param,
                reward_id: req.param,
                is_progress: false,
                rewards: grant.details.clone(),
            };
            let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
            Ok((rsp, grant, progress, false))
        }
        .await;
        finish(tx, res).await
    } else if let Some(day_entries) = ctx
        .catalog
        .activity_quest_day_achieves(req.activity_id, req.param)
    {
        claim_activity_quest_day_batch(ctx, &req, &day_entries, &payload).await
    } else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::ACTIVITY_QUEST_REWARD_RSP,
            status,
            pb::ActivityQuestRewardRsp {
                status,
                param: req.param,
                is_progress: req.is_progress,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };

    match result {
        Ok((rsp, grant, progress, is_replay)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_QUEST_REWARD_RSP, OK, rsp.encode_to_vec());
            if !is_replay {
                push_grant_notices(&mut out, &grant);
                let client_sec = ctx.clock.client_millis().div_euclid(1_000);
                let states = ctx
                    .store
                    .list_activity_states(ctx.player, req.activity_id)
                    .await?;
                let notice =
                    (ctx.catalog.activity_quest_row(req.activity_id).is_some()).then(|| {
                        pb::ActivityQuestDataNotice {
                            status: OK,
                            info: vec![project_activity_quest(
                                ctx.catalog,
                                req.activity_id,
                                &states,
                                client_sec,
                            )],
                        }
                    });
                if let Some(notice) = notice {
                    out.push_notice(cmd::ACTIVITY_QUEST_DATA_NOTICE, notice.encode_to_vec());
                }
                if is_activity_quest_completed(ctx.catalog, req.activity_id, &states) {
                    out.push_notice(
                        cmd::ACTIVITY_CHANGE_NOTICE,
                        pb::ActivityChangeNotice {
                            status: OK,
                            is_open: false,
                            activity_id: vec![req.activity_id],
                        }
                        .encode_to_vec(),
                    );
                }
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_QUEST_REWARD_RSP,
                status,
                pb::ActivityQuestRewardRsp {
                    status,
                    param: req.param,
                    is_progress: req.is_progress,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn claim_activity_quest_day_batch<S>(
    ctx: &CommandContext<'_, S>,
    req: &pb::ActivityQuestRewardReq,
    day_entries: &[(u32, Vec<(u32, u32)>)],
    raw_payload: &[u8],
) -> Result<
    (
        pb::ActivityQuestRewardRsp,
        GrantOutcome,
        crate::progress_engine::Delta,
        bool,
    ),
    ServiceError,
>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivityQuestRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if let Some(rsp) = recorded::<pb::ActivityQuestRewardRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "activity_quest_day",
            raw_payload,
        )
        .await?
        {
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        if !activity_instance_is_open(
            ctx.catalog,
            "ActivityQuest",
            "activity_quest",
            None,
            req.activity_id,
            client_sec,
        ) {
            return Err(StoreError::MissingConfig.into());
        }
        let states = tx
            .list_activity_states_tx(ctx.player, req.activity_id)
            .await?;
        let claimed_set: BTreeSet<&str> = states
            .iter()
            .filter(|s| s.claimed)
            .map(|s| s.sub_key.as_str())
            .collect();
        let mut any_already_claimed = false;
        let mut newly_claimed = Vec::new();
        let mut totals: BTreeMap<u32, u32> = BTreeMap::new();
        for (aid, rewards) in day_entries {
            let sub_key = format!("quest:{aid}");
            if claimed_set.contains(sub_key.as_str()) {
                any_already_claimed = true;
                continue;
            }
            let eligible = crate::progress_engine::is_achieve_satisfied(
                &mut tx,
                ctx.catalog,
                ctx.player,
                *aid,
                crate::progress_engine::AchieveCheckWindow::Permanent,
            )
            .await?;
            if !eligible {
                continue;
            }
            newly_claimed.push((*aid, sub_key));
            for &(item_id, item_num) in rewards {
                if item_id != 0 && item_num > 0 {
                    let entry = totals.entry(item_id).or_insert(0);
                    *entry = entry.saturating_add(item_num);
                }
            }
        }
        if newly_claimed.is_empty() {
            return Err(if any_already_claimed {
                DomainError::AlreadyClaimed.into()
            } else {
                DomainError::NotEligible.into()
            });
        }
        let pairs: Vec<(u32, u32)> = totals.into_iter().collect();
        let grant = if pairs.is_empty() {
            GrantOutcome::default()
        } else {
            grant_items(&mut tx, ctx.catalog, ctx.player, &pairs).await?
        };
        for (_, sub_key) in newly_claimed {
            tx.save_activity_tx(
                ctx.player,
                &ActivityStateRow {
                    activity_id: req.activity_id,
                    sub_key,
                    progress: 1,
                    claimed: true,
                    data_json: "{}".into(),
                    updated_at: now,
                },
            )
            .await?;
        }
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivityQuestRewardRsp {
            status: OK,
            param: req.param,
            reward_id: 0,
            is_progress: false,
            rewards: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    finish(tx, res).await
}

async fn handle_regular_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivityRegularRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(pairs) =
        ctx.catalog
            .activity_regular_reward(req.activity_id, req.pool_type, req.param)
    else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::ACTIVITY_REGULAR_REWARD_RSP,
            status,
            pb::ActivityRegularRewardRsp {
                status,
                param: req.param,
                pool_type: req.pool_type,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let payload = req.encode_to_vec();
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let today = cn_day_number(now);
    let cadence = match req.pool_type {
        1 | 4 => ClaimCadence::Daily,
        _ => ClaimCadence::Once,
    };
    let window = match cadence {
        ClaimCadence::Daily => crate::progress_engine::AchieveCheckWindow::Daily { today },
        ClaimCadence::Once => activity_login_window(ctx.catalog, req.activity_id, now, client_sec),
    };
    let sub_key = format!("regular:{}:{}", req.pool_type, req.param);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivityRegularRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if let Some(rsp) = recorded::<pb::ActivityRegularRewardRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "activity_regular",
            &payload,
        )
        .await?
        {
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        if !activity_instance_is_open(
            ctx.catalog,
            "ActivityRegular",
            "activity_regular",
            None,
            req.activity_id,
            client_sec,
        ) {
            return Err(StoreError::MissingConfig.into());
        }
        if req.pool_type == 4
            && refresh_achieve_of_today(ctx.catalog, req.activity_id, client_sec) != Some(req.param)
        {
            return Err(DomainError::NotEligible.into());
        }
        // Single unified claimed check matching any legacy `regular:{u32}:{achieve_id}` (including `regular:0:...`).
        let states = tx
            .list_activity_states_tx(ctx.player, req.activity_id)
            .await?;
        if is_regular_claimed_in_states(
            &states,
            req.param,
            (cadence == ClaimCadence::Daily).then_some(today),
        ) {
            return Err(DomainError::AlreadyClaimed.into());
        }
        if !crate::progress_engine::is_achieve_satisfied(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.param,
            window,
        )
        .await?
        {
            return Err(DomainError::NotEligible.into());
        }
        let grant = grant_and_save_activity_claim(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.activity_id,
            sub_key,
            &pairs,
            now,
        )
        .await?;
        if cadence == ClaimCadence::Daily
            && let Some(mut ach) = tx.get_achieve(ctx.player, req.param).await?
        {
            ach.rewarded = true;
            tx.upsert_achieve(ctx.player, &ach).await?;
        }
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivityRegularRewardRsp {
            status: OK,
            param: req.param,
            pool_type: req.pool_type,
            rewards: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, is_replay)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_REGULAR_REWARD_RSP, OK, rsp.encode_to_vec());
            if !is_replay {
                push_grant_notices(&mut out, &grant);
                if let Some(notice) = build_activity_regular_notice_for(
                    ctx.store,
                    ctx.catalog,
                    ctx.player,
                    req.activity_id,
                    client_sec,
                    now,
                )
                .await?
                {
                    out.push_notice(cmd::ACTIVITY_REGULAR_DATA_NOTICE, notice.encode_to_vec());
                }
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_REGULAR_REWARD_RSP,
                status,
                pb::ActivityRegularRewardRsp {
                    status,
                    param: req.param,
                    pool_type: req.pool_type,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_gift_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivityGiftRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(pairs) = ctx
        .catalog
        .activity_gift_reward(req.activity_id, req.achieve_id)
    else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::ACTIVITY_GIFT_REWARD_RSP,
            status,
            pb::ActivityGiftRewardRsp {
                status,
                rewards: Vec::new(),
            }
            .encode_to_vec(),
        ));
    };
    let payload = req.encode_to_vec();
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let sub_key = format!("gift:{}", req.achieve_id);
    let window = activity_login_window(ctx.catalog, req.activity_id, now, client_sec);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivityGiftRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if let Some(rsp) = recorded::<pb::ActivityGiftRewardRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "activity_gift",
            &payload,
        )
        .await?
        {
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        if !ctx.catalog.rows("Activity", "activity").is_empty()
            && !ctx
                .catalog
                .active_gift_activities(client_sec)
                .iter()
                .any(|&(act_id, _, _, _)| act_id == req.activity_id)
        {
            return Err(StoreError::MissingConfig.into());
        }
        let already = tx
            .load_activity_tx(ctx.player, req.activity_id, &sub_key)
            .await?
            .is_some_and(|r| r.claimed);
        if already {
            return Err(DomainError::AlreadyClaimed.into());
        }
        if !crate::progress_engine::is_achieve_satisfied(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.achieve_id,
            window,
        )
        .await?
        {
            return Err(DomainError::NotEligible.into());
        }
        let grant = grant_and_save_activity_claim(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.activity_id,
            sub_key,
            &pairs,
            now,
        )
        .await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivityGiftRewardRsp {
            status: OK,
            rewards: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, is_replay)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_GIFT_REWARD_RSP, OK, rsp.encode_to_vec());
            if !is_replay {
                push_grant_notices(&mut out, &grant);
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_GIFT_REWARD_RSP,
                status,
                pb::ActivityGiftRewardRsp {
                    status,
                    rewards: Vec::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}

fn bp_buy_exp_params(catalog: &lh_catalog::Catalog) -> (u32, u32, u32) {
    if let Some(raw) = catalog.global_config_str("BattlePass_BuyExp_Currency") {
        let mut parts = raw.split(':').filter_map(|p| p.parse::<u32>().ok());
        if let (Some(cid), Some(cost), Some(exp)) = (parts.next(), parts.next(), parts.next()) {
            return (cid, cost.max(1), exp.max(1));
        }
    }
    (ITEM_STARSTONE, 50, 1000)
}

async fn handle_bp_buy_exp<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::ActivityBattlePassBuyExpReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let (cost_id, cost_num, add_exp) = bp_buy_exp_params(ctx.catalog);
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::ActivityBattlePassBuyExpRsp, bool), ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "bp_buy_exp", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, true));
        }
        let active = resolve_active_battle_pass_tx(&mut tx, ctx.catalog, ctx.player, client_sec)
            .await?
            .ok_or(DomainError::MissingConfig)?;
        let requested_bp = if req.activity_battle_pass_id == 0 {
            active.bp_id
        } else {
            ctx.catalog
                .battle_pass_id_from_activity(req.activity_battle_pass_id)
                .unwrap_or(req.activity_battle_pass_id)
        };
        if requested_bp != active.bp_id {
            return Err(DomainError::MissingConfig.into());
        }
        let bp_id = active.bp_id;
        let bp_row = ctx
            .catalog
            .battle_pass_row(bp_id)
            .ok_or(DomainError::MissingConfig)?;
        let max_lv = bp_row
            .get("battle_pass_level_ups")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().filter_map(|e| e.get("level")?.as_u64()).max())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(50);
        let mut bp = tx.load_battle_pass_tx(ctx.player, bp_id).await?;
        if bp.level >= max_lv {
            return Err(DomainError::MaxLevelReached.into());
        }
        settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::BattlePassBuyExp { bp_id },
                trigger: CostTrigger::BattlePassBuyExp,
                delivery: Delivery::None,
                cost: Some((cost_id, cost_num)),
            },
            &[],
            &mut debits,
        )
        .await?;
        let (new_lv, new_cur_exp) =
            apply_battle_pass_exp(bp.level, bp.current_exp, add_exp, add_exp, max_lv);
        bp.level = new_lv;
        bp.current_exp = new_cur_exp;
        bp.total_exp = bp.total_exp.saturating_add(add_exp);
        tx.save_battle_pass_tx(ctx.player, &bp).await?;
        let rsp = pb::ActivityBattlePassBuyExpRsp {
            status: OK,
            activity_battle_pass_id: req.activity_battle_pass_id,
            battle_pass_lv: bp.level,
            total_exp: bp.total_exp,
            current_exp: bp.current_exp,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, replayed)) => {
            let mut out = reply_bytes(
                cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            if !replayed {
                debits.push_notice(&mut out, ctx.catalog);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_BATTLE_PASS_BUY_EXP_RSP,
                status,
                pb::ActivityBattlePassBuyExpRsp {
                    status,
                    activity_battle_pass_id: req.activity_battle_pass_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_bp_level_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::GetActivityBattlePassLevelRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    if req.level == 0 {
        let mut tx = ctx.store.begin().await?;
        let res: Result<
            (
                pb::GetActivityBattlePassLevelRewardRsp,
                GrantOutcome,
                Option<pb::ActivityBattlePassInfoNotice>,
                crate::progress_engine::Delta,
                bool,
            ),
            ServiceError,
        > = async {
            if tx
                .claim(
                    ctx.player,
                    ctx.request_key,
                    "bp_level_reward",
                    frame.payload,
                )
                .await?
                == MutationEffect::AlreadyApplied
            {
                let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                    .await?
                    .ok_or(DomainError::AlreadyClaimed)?;
                return Ok((rsp, GrantOutcome::default(), None, Default::default(), true));
            }
            let active =
                resolve_active_battle_pass_tx(&mut tx, ctx.catalog, ctx.player, client_sec)
                    .await?
                    .ok_or(DomainError::MissingConfig)?;
            let requested_bp = if req.activity_battle_pass_id == 0 {
                active.bp_id
            } else {
                ctx.catalog
                    .battle_pass_id_from_activity(req.activity_battle_pass_id)
                    .unwrap_or(req.activity_battle_pass_id)
            };
            if requested_bp != active.bp_id || ctx.catalog.battle_pass_row(active.bp_id).is_none() {
                return Err(DomainError::MissingConfig.into());
            }
            let bp_id = active.bp_id;
            let mut bp = tx.load_battle_pass_tx(ctx.player, bp_id).await?;
            let mut pending = Vec::new();
            for lv in 1..=bp.level {
                if !bp.claimed_free.contains(&lv)
                    && let Some((item_id, item_num)) =
                        ctx.catalog.battle_pass_level_reward(bp_id, lv, true)
                {
                    bp.claimed_free.push(lv);
                    pending.push(PendingChestItem {
                        item_id,
                        count: item_num,
                        gear: None,
                    });
                }
                if bp.is_paid
                    && !bp.claimed_paid.contains(&lv)
                    && let Some((item_id, item_num)) =
                        ctx.catalog.battle_pass_level_reward(bp_id, lv, false)
                {
                    bp.claimed_paid.push(lv);
                    pending.push(PendingChestItem {
                        item_id,
                        count: item_num,
                        gear: None,
                    });
                }
            }
            if pending.is_empty() {
                return Err(DomainError::AlreadyClaimed.into());
            }
            let grant = settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::BattlePassLevelReward { bp_id, level: 0 },
                    trigger: CostTrigger::BattlePassLevelReward,
                    delivery: Delivery::Inventory,
                    cost: None,
                },
                &pending,
                &mut InventoryDebits::default(),
            )
            .await?;
            tx.save_battle_pass_tx(ctx.player, &bp).await?;
            let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
            let rsp = pb::GetActivityBattlePassLevelRewardRsp {
                status: OK,
                rewards: grant.details.clone(),
            };
            tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                .await?;
            let notice =
                build_battle_pass_notice_for_tx(&mut tx, ctx.catalog, ctx.player, &active, now)
                    .await?;
            Ok((rsp, grant, notice, progress, false))
        }
        .await;
        return match finish(tx, res).await {
            Ok((rsp, grant, notice, progress, replayed)) => {
                let mut out = reply_bytes(
                    cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
                    OK,
                    rsp.encode_to_vec(),
                );
                if !replayed {
                    push_grant_notices(&mut out, &grant);
                    if let Some(notice) = notice {
                        out.push_notice(
                            cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE,
                            notice.encode_to_vec(),
                        );
                    }
                    crate::progress_engine::publish(&mut out, progress);
                }
                Ok(out)
            }
            Err(err) => {
                let status = map_status(&err);
                Ok(reply_bytes(
                    cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
                    status,
                    pb::GetActivityBattlePassLevelRewardRsp {
                        status,
                        rewards: Vec::new(),
                    }
                    .encode_to_vec(),
                ))
            }
        };
    }
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::GetActivityBattlePassLevelRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "bp_level_reward",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        let active = resolve_active_battle_pass_tx(&mut tx, ctx.catalog, ctx.player, client_sec)
            .await?
            .ok_or(DomainError::MissingConfig)?;
        let requested_bp = if req.activity_battle_pass_id == 0 {
            active.bp_id
        } else {
            ctx.catalog
                .battle_pass_id_from_activity(req.activity_battle_pass_id)
                .unwrap_or(req.activity_battle_pass_id)
        };
        if requested_bp != active.bp_id {
            return Err(DomainError::MissingConfig.into());
        }
        let bp_id = active.bp_id;
        let (item_id, item_num) = ctx
            .catalog
            .battle_pass_level_reward(bp_id, req.level, req.is_get_free_reward)
            .ok_or(DomainError::MissingConfig)?;
        let mut bp = tx.load_battle_pass_tx(ctx.player, bp_id).await?;
        if bp.level < req.level || (!req.is_get_free_reward && !bp.is_paid) {
            return Err(DomainError::NotEligible.into());
        }
        let target_vec = if req.is_get_free_reward {
            &mut bp.claimed_free
        } else {
            &mut bp.claimed_paid
        };
        if target_vec.contains(&req.level) {
            return Err(DomainError::AlreadyClaimed.into());
        }
        target_vec.push(req.level);
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::BattlePassLevelReward {
                    bp_id,
                    level: req.level,
                },
                trigger: CostTrigger::BattlePassLevelReward,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &[PendingChestItem {
                item_id,
                count: item_num,
                gear: None,
            }],
            &mut InventoryDebits::default(),
        )
        .await?;
        tx.save_battle_pass_tx(ctx.player, &bp).await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::GetActivityBattlePassLevelRewardRsp {
            status: OK,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, replayed)) => {
            let mut out = reply_bytes(
                cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            if !replayed {
                push_grant_notices(&mut out, &grant);
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP,
                status,
                pb::GetActivityBattlePassLevelRewardRsp {
                    status,
                    rewards: Vec::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_bp_quest_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::GetActivityBattlePassQuestRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let client_sec = ctx.clock.client_millis().div_euclid(1_000);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::GetActivityBattlePassQuestRewardRsp,
            Option<pb::ActivityBattlePassInfoNotice>,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "battle_pass_quest",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, true));
        }
        let active = resolve_active_battle_pass_tx(&mut tx, ctx.catalog, ctx.player, client_sec)
            .await?
            .ok_or(DomainError::MissingConfig)?;
        let requested_bp = if req.activity_battle_pass_id == 0 {
            active.bp_id
        } else {
            ctx.catalog
                .battle_pass_id_from_activity(req.activity_battle_pass_id)
                .unwrap_or(req.activity_battle_pass_id)
        };
        if requested_bp != active.bp_id {
            return Err(DomainError::MissingConfig.into());
        }
        let bp_id = active.bp_id;
        let max_lv = ctx
            .catalog
            .battle_pass_row(bp_id)
            .and_then(|r| r.get("battle_pass_level_ups"))
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().filter_map(|e| e.get("level")?.as_u64()).max())
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(70);
        let (_, _, exp_per_lv) = bp_buy_exp_params(ctx.catalog);
        let mut bp = tx.load_battle_pass_tx(ctx.player, bp_id).await?;
        let eff_add = if req.achieve_id == 0 {
            let max_week_exp = ctx.catalog.battle_pass_max_week_exp(bp_id);
            let mut total_add = 0_u32;
            let mut claimed_any = false;
            for (period, achieve_id, _) in ctx.catalog.battle_pass_all_quests(bp_id) {
                if bp.claimed_quests.contains(&achieve_id) {
                    continue;
                }
                let Some((scope, add_exp)) = crate::progress_engine::pass_scope_for_active(
                    ctx.catalog,
                    &active,
                    achieve_id,
                    now,
                ) else {
                    continue;
                };
                let kind = ctx
                    .catalog
                    .achieve_row(achieve_id)
                    .and_then(|r| r["new_achieve_condition"].as_u64());
                let actual = if kind == Some(82) && period == 1 {
                    tx.login_days(ctx.player, scope.key, scope.key).await?
                } else {
                    tx.bp_progress(ctx.player, scope, achieve_id).await?
                };
                if crate::progress_engine::require_count(ctx.catalog, achieve_id, actual).is_err() {
                    continue;
                }
                if !tx.mark_bp_claim(ctx.player, scope, achieve_id).await? {
                    continue;
                }
                settle_in_tx(
                    &mut tx,
                    ctx.catalog,
                    ctx.player,
                    SettlementPlan {
                        source: RewardSource::ProgressClaim { id: achieve_id },
                        trigger: CostTrigger::ProgressClaim,
                        delivery: Delivery::None,
                        cost: None,
                    },
                    &[],
                    &mut InventoryDebits::default(),
                )
                .await?;
                bp.claimed_quests.push(achieve_id);
                let step_add = if scope.period != 0 {
                    max_week_exp.map_or(add_exp, |cap| add_exp.min(cap.saturating_sub(bp.week_exp)))
                } else {
                    add_exp
                };
                bp.week_exp = bp.week_exp.saturating_add(step_add);
                total_add = total_add.saturating_add(step_add);
                claimed_any = true;
            }
            if !claimed_any {
                return Err(DomainError::AlreadyClaimed.into());
            }
            total_add
        } else {
            let (scope, add_exp) = crate::progress_engine::pass_scope_for_active(
                ctx.catalog,
                &active,
                req.achieve_id,
                now,
            )
            .ok_or(DomainError::NotEligible)?;
            let kind = ctx
                .catalog
                .achieve_row(req.achieve_id)
                .and_then(|r| r["new_achieve_condition"].as_u64());
            let actual = if kind == Some(82) && scope.period == 1 {
                tx.login_days(ctx.player, scope.key, scope.key).await?
            } else {
                tx.bp_progress(ctx.player, scope, req.achieve_id).await?
            };
            crate::progress_engine::require_count(ctx.catalog, req.achieve_id, actual)?;
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::ProgressClaim { id: req.achieve_id },
                    trigger: CostTrigger::ProgressClaim,
                    delivery: Delivery::None,
                    cost: None,
                },
                &[],
                &mut InventoryDebits::default(),
            )
            .await?;
            if bp.claimed_quests.contains(&req.achieve_id)
                || !tx.mark_bp_claim(ctx.player, scope, req.achieve_id).await?
            {
                return Err(DomainError::AlreadyClaimed.into());
            }
            bp.claimed_quests.push(req.achieve_id);
            let step_add = if scope.period != 0 {
                ctx.catalog
                    .battle_pass_max_week_exp(bp_id)
                    .map_or(add_exp, |cap| add_exp.min(cap.saturating_sub(bp.week_exp)))
            } else {
                add_exp
            };
            bp.week_exp = bp.week_exp.saturating_add(step_add);
            step_add
        };
        let (new_lv, new_cur_exp) =
            apply_battle_pass_exp(bp.level, bp.current_exp, eff_add, exp_per_lv, max_lv);
        bp.level = new_lv;
        bp.current_exp = new_cur_exp;
        bp.total_exp = bp.total_exp.saturating_add(eff_add);
        tx.save_battle_pass_tx(ctx.player, &bp).await?;
        let rsp = pb::GetActivityBattlePassQuestRewardRsp {
            status: OK,
            add_exp: eff_add,
            current_lv: bp.level,
            current_week_exp: bp.week_exp,
            current_total_exp: bp.total_exp,
            current_exp: bp.current_exp,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        let notice =
            build_battle_pass_notice_for_tx(&mut tx, ctx.catalog, ctx.player, &active, now).await?;
        Ok((rsp, notice, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, notice, replayed)) => {
            let mut out = reply_bytes(
                cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            if !replayed && let Some(notice) = notice {
                out.push_notice(
                    cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE,
                    notice.encode_to_vec(),
                );
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP,
                status,
                pb::GetActivityBattlePassQuestRewardRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

/// Every top-up is refused: nothing is charged and nothing is given (owner's decision, 27/12/2026).
/// The client opens its payment screen only after `Ok`, so it never gets that far.
fn refuse_pay_order() -> HandlerOutput {
    let status = pb::StatusCode::NotPayment as i32;
    reply_bytes(
        cmd::CREATE_PAY_ORDER_RSP,
        status,
        pb::CreatePayOrderRsp {
            status,
            ..Default::default()
        }
        .encode_to_vec(),
    )
}

// Reject the short remainder of the u64 range to avoid modulo bias.
fn turntable_roll(weight: u64) -> Result<u64, StoreError> {
    let ceiling = u64::MAX - u64::MAX % weight;
    loop {
        let random = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        if random < ceiling {
            return Ok(random % weight);
        }
    }
}

async fn handle_turntable_draw<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::ActivityTurntableDrawReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let draw_times = req.draw_times;
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let result = async {
        if tx
            .claim(ctx.player, ctx.request_key, "turntable_draw", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, None, Default::default()));
        }
        if draw_times == 0 {
            return Err(StoreError::InvalidSceneRequest.into());
        }
        let now_s = ctx.clock.client_millis().div_euclid(1_000);
        let active = ctx.catalog.active_turntable_activities(now_s);
        if !ctx.catalog.rows("Activity", "activity").is_empty()
            && !active.iter().any(|row| row.0 == req.activity_id)
        {
            return Err(StoreError::MissingConfig.into());
        }
        let rule = ctx
            .catalog
            .turntable_rule(req.activity_id)
            .ok_or(StoreError::MissingConfig)?;
        let counts = tx
            .activity_record_counts_tx(ctx.player, rule.activity_id)
            .await?;
        let mut pool: Vec<_> = rule
            .slots
            .iter()
            .map(|slot| {
                (
                    slot,
                    slot.limit_num
                        .saturating_sub(counts.get(&slot.index).copied().unwrap_or(0)),
                )
            })
            .collect();
        if pool.iter().map(|&(_, count)| u64::from(count)).sum::<u64>() < u64::from(draw_times) {
            return Err(DomainError::LimitReached.into());
        }
        let has_special = pool.iter().any(|(s, _)| s.is_special);
        let mut selected = Vec::new();
        let mut pulls_executed = 0_u32;
        for _ in 0..draw_times {
            let weight: u64 = pool
                .iter()
                .filter(|(_, n)| *n != 0)
                .map(|(slot, _)| u64::from(slot.weight))
                .sum();
            if weight == 0 {
                break;
            }
            let mut roll = turntable_roll(weight)?;
            let (slot, stock) = pool
                .iter_mut()
                .filter(|(_, n)| *n != 0)
                .find(|(slot, _)| {
                    let weight = u64::from(slot.weight);
                    if roll < weight {
                        return true;
                    }
                    roll -= weight;
                    false
                })
                .ok_or(StoreError::MissingConfig)?;
            *stock -= 1;
            let picked = *slot;
            selected.push(picked);
            pulls_executed = pulls_executed.saturating_add(1);
            if rule.new_turntable_type == 1
                && has_special
                && pool
                    .iter()
                    .filter(|(s, _)| s.is_special)
                    .all(|(_, rem)| *rem == 0)
            {
                // All theme `is_special` prizes won -> grant all remaining non-zero balls
                // and stop charging further multi-draw pulls (refunding unused coins).
                for (rem_slot, rem_stock) in &mut pool {
                    for _ in 0..*rem_stock {
                        selected.push(*rem_slot);
                    }
                    *rem_stock = 0;
                }
                break;
            }
        }
        let (disc_id, disc_num) = ctx.catalog.turntable_first_single_cost();
        let single_discount = draw_times == 1 && counts.is_empty();
        let (cost_item, cost_num) = if single_discount && ctx.catalog.item_tag(disc_id).is_some() {
            (disc_id, disc_num)
        } else if single_discount {
            (rule.cost_item_id, rule.first_cost)
        } else {
            let total = rule
                .next_cost
                .checked_mul(pulls_executed.max(1))
                .ok_or(StoreError::MissingConfig)?;
            (rule.cost_item_id, total)
        };

        let items: Vec<_> = selected
            .iter()
            .map(|slot| PendingChestItem {
                item_id: slot.item_id,
                count: slot.item_num,
                gear: None,
            })
            .collect();
        let plan = SettlementPlan {
            source: RewardSource::ActivityTurntable {
                activity_id: rule.activity_id,
            },
            trigger: CostTrigger::TurntableDraw,
            delivery: Delivery::Inventory,
            cost: (cost_num != 0).then_some((cost_item, cost_num)),
        };
        let grant =
            settle_in_tx(&mut tx, ctx.catalog, ctx.player, plan, &items, &mut debits).await?;
        let now = ctx.clock.unix_seconds();
        for slot in &selected {
            tx.insert_activity_record_tx(
                ctx.player,
                rule.activity_id,
                &ActivityRecordRow {
                    index: slot.index,
                    item_id: slot.item_id,
                    item_num: slot.item_num,
                    draw_time: now,
                },
            )
            .await?;
        }
        let notice = turntable_snapshot(&mut tx, ctx.catalog, ctx.player, active).await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivityTurntableDrawRsp {
            status: OK,
            activity_id: req.activity_id,
            reward_indexes: selected.into_iter().map(|slot| slot.index).collect(),
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), notice, progress))
    }
    .await;
    match finish(tx, result).await {
        Ok((rsp, grant, notice, progress)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_TURNTABLE_DRAW_RSP, OK, rsp.encode_to_vec());
            if let Some(grant) = grant {
                debits.push_with_grants(&mut out, ctx.catalog, grant);
            }
            if let Some(snapshot) = notice {
                out.push_notice(
                    cmd::ACTIVITY_TURNTABLE_DATA_NOTICE,
                    snapshot.encode_to_vec(),
                );
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            let rsp = pb::ActivityTurntableDrawRsp {
                status,
                activity_id: req.activity_id,
                ..Default::default()
            };
            Ok(reply_bytes(
                cmd::ACTIVITY_TURNTABLE_DRAW_RSP,
                status,
                rsp.encode_to_vec(),
            ))
        }
    }
}

async fn handle_turntable_record<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivityTurntableRecordReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let page = req.page.max(1);
    // The history panel is the one of the gacha history and has room for as many rows.
    let limit = ctx
        .catalog
        .global_config_u32("Gacha_Record_Page_Count")
        .unwrap_or(5)
        .max(1);
    let offset = (page - 1).saturating_mul(limit);
    let act_id = ctx
        .catalog
        .turntable_rule(req.activity_id)
        .map_or(req.activity_id, |r| r.activity_id);
    let (total, rows) = ctx
        .store
        .list_turntable_records_page(ctx.player, act_id, offset, limit)
        .await?;
    let total_page = total.div_ceil(limit).max(1);
    let rsp = pb::ActivityTurntableRecordRsp {
        status: OK,
        activity_id: req.activity_id,
        page,
        total_page,
        records: rows
            .into_iter()
            .map(|r| pb::TurntableDrawRecord {
                index: r.index,
                item_id: r.item_id,
                item_num: r.item_num,
                draw_time: r.draw_time,
            })
            .collect(),
    };
    Ok(reply_bytes(
        cmd::ACTIVITY_TURNTABLE_RECORD_RSP,
        OK,
        rsp.encode_to_vec(),
    ))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RestaurantSlotState {
    index: u32,
    food: u32,
    unlocked: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RestaurantCustomerState {
    customer_index: u32,
    food: u32,
    satisfied: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RestaurantState {
    day_key: i64,
    dungeon_id: u32,
    cleared_dungeons: Vec<u32>,
    grids: Vec<RestaurantSlotState>,
    customers: Vec<RestaurantCustomerState>,
    claimed_quests: Vec<u32>,
}

impl RestaurantState {
    fn to_pb_grids(&self) -> Vec<pb::RestaurantGameGridInfo> {
        self.grids
            .iter()
            .map(|g| pb::RestaurantGameGridInfo {
                index: g.index,
                food: g.food,
                is_un_lock: g.unlocked,
            })
            .collect()
    }

    fn to_pb_dungeon(
        &self,
        catalog: &lh_catalog::Catalog,
        activity_id: u32,
    ) -> pb::RestaurantGameDungeonInfo {
        let question_info = catalog
            .restaurant_quests(activity_id)
            .into_iter()
            .map(|q| {
                let status = if self.claimed_quests.contains(&q.quest_id) {
                    3
                } else if q.param_dungeon_id == 0
                    || self.cleared_dungeons.contains(&q.param_dungeon_id)
                {
                    2
                } else {
                    1
                };
                pb::RestaurantGameQuestInfo {
                    quest_id: q.quest_id,
                    status,
                }
            })
            .collect();
        pb::RestaurantGameDungeonInfo {
            dungeon_id: self.dungeon_id,
            customer_list: self
                .customers
                .iter()
                .map(|c| pb::RestaurantGameCustomerInfo {
                    customer_index: c.customer_index,
                    food: c.food,
                    status: c.satisfied,
                })
                .collect(),
            question_info,
        }
    }
}

fn build_restaurant_customers(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    dungeon: &lh_catalog::RestaurantDungeonTemplate,
) -> Vec<RestaurantCustomerState> {
    let row_foods = catalog
        .row("RestaurantGame", "restaurant_game_food", activity_id)
        .and_then(|r| r.get("restaurant_game_food_group_info"))
        .and_then(Value::as_array);
    dungeon
        .orders
        .iter()
        .enumerate()
        .map(|(idx, &(ftype, flevel, _qty))| {
            let food_id = row_foods
                .into_iter()
                .flatten()
                .find(|e| {
                    e.get("food_type").and_then(Value::as_u64) == Some(u64::from(ftype))
                        && e.get("food_level").and_then(Value::as_u64) == Some(u64::from(flevel))
                })
                .and_then(|e| e.get("food_i_d").and_then(Value::as_u64))
                .and_then(|id| u32::try_from(id).ok())
                .unwrap_or(1);
            RestaurantCustomerState {
                customer_index: u32::try_from(idx).unwrap_or(0),
                food: food_id,
                satisfied: false,
            }
        })
        .collect()
}

fn load_or_init_restaurant(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    saved: Option<&str>,
    today: i64,
) -> Result<(RestaurantState, bool), ServiceError> {
    if !catalog.restaurant_has_activity(activity_id) {
        return Err(StoreError::MissingConfig.into());
    }
    let dungeons = catalog.restaurant_dungeons(activity_id);
    if let Some(raw) = saved
        && let Ok(mut state) = serde_json::from_str::<RestaurantState>(raw)
        && !state.grids.is_empty()
    {
        let mut changed = false;
        if state.day_key < today {
            state.day_key = today;
            changed = true;
            if let Some(d) = dungeons.iter().find(|d| d.id == state.dungeon_id)
                && (d.is_refresh || state.customers.is_empty())
            {
                state.customers = build_restaurant_customers(catalog, activity_id, d);
            }
        }
        return Ok((state, changed));
    }
    let Some(desk_bags) = catalog.restaurant_desk_bags(activity_id) else {
        return Err(StoreError::MissingConfig.into());
    };
    let grids = desk_bags
        .into_iter()
        .map(|(bag_id, unlock_dungeon)| RestaurantSlotState {
            index: bag_id,
            food: 0,
            unlocked: unlock_dungeon.is_none(),
        })
        .collect();
    let initial_dungeon = dungeons
        .iter()
        .find(|d| d.unlock_dungeon_id == 0)
        .or_else(|| dungeons.first())
        .ok_or(StoreError::MissingConfig)?;
    let customers = build_restaurant_customers(catalog, activity_id, initial_dungeon);
    Ok((
        RestaurantState {
            day_key: today,
            dungeon_id: initial_dungeon.id,
            cleared_dungeons: Vec::new(),
            grids,
            customers,
            claimed_quests: Vec::new(),
        },
        true,
    ))
}

fn restaurant_coin_item(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
) -> Result<u32, ServiceError> {
    catalog
        .restaurant_quests(activity_id)
        .first()
        .map(|q| q.coin_item_id)
        .ok_or_else(|| StoreError::MissingConfig.into())
}

fn activity_entropy_seed(player: PlayerId, request_key: &str, tag: u32, extra: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in player
        .0
        .to_le_bytes()
        .into_iter()
        .chain(tag.to_le_bytes())
        .chain(extra.to_le_bytes())
        .chain(request_key.bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    lh_catalog::reward_entropy(h, 0)
}

async fn handle_restaurant_info<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::RestaurantGameInfoReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let existing = ctx
        .store
        .load_activity_state(ctx.player, req.activity_id, "restaurant")
        .await?;
    let state = match load_or_init_restaurant(
        ctx.catalog,
        req.activity_id,
        existing.as_ref().map(|r| r.data_json.as_str()),
        today,
    ) {
        Ok((state, changed)) => {
            if changed {
                let mut tx = ctx.store.begin().await?;
                let res: Result<(), ServiceError> = async {
                    tx.save_activity_tx(
                        ctx.player,
                        &ActivityStateRow {
                            activity_id: req.activity_id,
                            sub_key: "restaurant".into(),
                            progress: i64::from(state.dungeon_id),
                            claimed: false,
                            data_json: serde_json::to_string(&state)
                                .map_err(|e| StoreError::Backend(Box::new(e)))?,
                            updated_at: now,
                        },
                    )
                    .await?;
                    Ok(())
                }
                .await;
                finish(tx, res).await?;
            }
            state
        }
        Err(err) => {
            let status = map_status(&err);
            return Ok(reply_bytes(
                cmd::RESTAURANT_GAME_INFO_RSP,
                status,
                pb::RestaurantGameInfoRsp {
                    status,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ));
        }
    };
    Ok(reply_bytes(
        cmd::RESTAURANT_GAME_INFO_RSP,
        OK,
        pb::RestaurantGameInfoRsp {
            status: OK,
            activity_id: req.activity_id,
            grid_list: state.to_pb_grids(),
            dungeon_info: Some(state.to_pb_dungeon(ctx.catalog, req.activity_id)),
        }
        .encode_to_vec(),
    ))
}

async fn handle_restaurant_operate<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::RestaurantGameOperateReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::RestaurantGameOperateRsp, GrantOutcome, bool), ServiceError> = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "restaurant_operate",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, GrantOutcome::default(), true));
        }
        let saved = tx
            .load_activity_tx(ctx.player, req.activity_id, "restaurant")
            .await?;
        let (mut state, _) = load_or_init_restaurant(
            ctx.catalog,
            req.activity_id,
            saved.as_ref().map(|r| r.data_json.as_str()),
            today,
        )?;
        let coin_item = restaurant_coin_item(ctx.catalog, req.activity_id)?;
        let mut grant = GrantOutcome::default();
        match req.r#type {
            1 => {
                // Buy from validated pool (LocalRules::RestaurantBuyCostV1)
                let pool = ctx
                    .catalog
                    .restaurant_random_pool(req.activity_id, req.buy_pool_id)
                    .ok_or(DomainError::MissingConfig)?;
                let slot_pos = state
                    .grids
                    .iter()
                    .position(|g| g.unlocked && g.food == 0)
                    .ok_or(DomainError::LimitReached)?;
                let seed = activity_entropy_seed(
                    ctx.player,
                    ctx.request_key,
                    req.activity_id,
                    u64::from(req.buy_pool_id),
                );
                let food_id = pool.food_ids[(seed % pool.food_ids.len() as u64) as usize];
                if ctx
                    .catalog
                    .restaurant_food(req.activity_id, food_id)
                    .is_none()
                {
                    return Err(StoreError::MissingConfig.into());
                }
                grant = settle_in_tx(
                    &mut tx,
                    ctx.catalog,
                    ctx.player,
                    SettlementPlan {
                        source: RewardSource::RestaurantOperate {
                            activity_id: req.activity_id,
                            op_type: 1,
                        },
                        trigger: CostTrigger::RestaurantOperate,
                        delivery: Delivery::None,
                        cost: Some((coin_item, pool.rate_min.max(1))),
                    },
                    &[],
                    &mut debits,
                )
                .await?;
                state.grids[slot_pos].food = food_id;
            }
            2 => {
                // Mix two distinct unlocked occupied slots of identical food ID
                if req.grid.len() != 2 || req.grid[0] == req.grid[1] {
                    return Err(DomainError::InvalidInput.into());
                }
                let pos_a = state
                    .grids
                    .iter()
                    .position(|g| g.index == req.grid[0])
                    .ok_or(DomainError::InvalidInput)?;
                let pos_b = state
                    .grids
                    .iter()
                    .position(|g| g.index == req.grid[1])
                    .ok_or(DomainError::InvalidInput)?;
                if !state.grids[pos_a].unlocked
                    || !state.grids[pos_b].unlocked
                    || state.grids[pos_a].food == 0
                    || state.grids[pos_b].food == 0
                    || state.grids[pos_a].food != state.grids[pos_b].food
                {
                    return Err(DomainError::NotEligible.into());
                }
                let food_tpl = ctx
                    .catalog
                    .restaurant_food(req.activity_id, state.grids[pos_a].food)
                    .ok_or(StoreError::MissingConfig)?;
                if food_tpl.synthetic_target == 0 {
                    return Err(DomainError::MaxLevelReached.into());
                }
                if ctx
                    .catalog
                    .restaurant_food(req.activity_id, food_tpl.synthetic_target)
                    .is_none()
                {
                    return Err(StoreError::MissingConfig.into());
                }
                state.grids[pos_a].food = food_tpl.synthetic_target;
                state.grids[pos_b].food = 0;
            }
            3 => {
                // Recycle distinct unlocked occupied slots for recycling_price_min coins
                if req.grid.is_empty() {
                    return Err(DomainError::InvalidInput.into());
                }
                let unique: BTreeSet<u32> = req.grid.iter().copied().collect();
                if unique.len() != req.grid.len() {
                    return Err(DomainError::InvalidInput.into());
                }
                let mut total_refund = 0_u32;
                let mut positions = Vec::with_capacity(req.grid.len());
                for &idx in &req.grid {
                    let pos = state
                        .grids
                        .iter()
                        .position(|g| g.index == idx)
                        .ok_or(DomainError::InvalidInput)?;
                    if !state.grids[pos].unlocked || state.grids[pos].food == 0 {
                        return Err(DomainError::NotEligible.into());
                    }
                    let food_tpl = ctx
                        .catalog
                        .restaurant_food(req.activity_id, state.grids[pos].food)
                        .ok_or(StoreError::MissingConfig)?;
                    total_refund = total_refund.saturating_add(food_tpl.recycling_price_min);
                    positions.push(pos);
                }
                if total_refund > 0 {
                    grant = settle_in_tx(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        SettlementPlan {
                            source: RewardSource::RestaurantOperate {
                                activity_id: req.activity_id,
                                op_type: 3,
                            },
                            trigger: CostTrigger::RestaurantOperate,
                            delivery: Delivery::Inventory,
                            cost: None,
                        },
                        &[PendingChestItem {
                            item_id: coin_item,
                            count: total_refund,
                            gear: None,
                        }],
                        &mut debits,
                    )
                    .await?;
                }
                for pos in positions {
                    state.grids[pos].food = 0;
                }
            }
            _ => return Err(DomainError::InvalidInput.into()),
        }
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "restaurant".into(),
                progress: i64::from(state.dungeon_id),
                claimed: false,
                data_json: serde_json::to_string(&state)
                    .map_err(|e| StoreError::Backend(Box::new(e)))?,
                updated_at: now,
            },
        )
        .await?;
        let rsp = pb::RestaurantGameOperateRsp {
            status: OK,
            activity_id: req.activity_id,
            grid: state.to_pb_grids(),
            item_details: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, replayed)) => {
            let mut out = reply_bytes(cmd::RESTAURANT_GAME_OPERATE_RSP, OK, rsp.encode_to_vec());
            if !replayed {
                debits.push_with_grants(&mut out, ctx.catalog, grant);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::RESTAURANT_GAME_OPERATE_RSP,
                status,
                pb::RestaurantGameOperateRsp {
                    status,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_restaurant_eat<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::RestaurantGameEatReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::RestaurantGameEatRsp,
            Option<pb::RestaurantGameDungeonInfo>,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "restaurant_eat", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, true));
        }
        let saved = tx
            .load_activity_tx(ctx.player, req.activity_id, "restaurant")
            .await?;
        let (mut state, _) = load_or_init_restaurant(
            ctx.catalog,
            req.activity_id,
            saved.as_ref().map(|r| r.data_json.as_str()),
            today,
        )?;
        let c_pos = state
            .customers
            .iter()
            .position(|c| c.customer_index == req.customer_index)
            .ok_or(DomainError::InvalidInput)?;
        if state.customers[c_pos].satisfied {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let s_pos = state
            .grids
            .iter()
            .position(|g| g.index == req.grid)
            .ok_or(DomainError::InvalidInput)?;
        if !state.grids[s_pos].unlocked || state.grids[s_pos].food == 0 {
            return Err(DomainError::NotEligible.into());
        }
        let served_id = state.grids[s_pos].food;
        let want_id = state.customers[c_pos].food;
        let matches = if served_id == want_id {
            true
        } else if let (Some(served_tpl), Some(want_tpl)) = (
            ctx.catalog.restaurant_food(req.activity_id, served_id),
            ctx.catalog.restaurant_food(req.activity_id, want_id),
        ) {
            served_tpl.food_type == want_tpl.food_type
                && served_tpl.food_level >= want_tpl.food_level
        } else {
            false
        };
        if !matches {
            return Err(DomainError::NotEligible.into());
        }
        state.grids[s_pos].food = 0;
        state.customers[c_pos].satisfied = true;

        let mut day_notice = None;
        if state.customers.iter().all(|c| c.satisfied) {
            let cleared_id = state.dungeon_id;
            if !state.cleared_dungeons.contains(&cleared_id) {
                state.cleared_dungeons.push(cleared_id);
            }
            if let Some(desk_bags) = ctx.catalog.restaurant_desk_bags(req.activity_id) {
                for (bag_id, gate) in desk_bags {
                    if gate == Some(cleared_id)
                        && let Some(slot) = state.grids.iter_mut().find(|g| g.index == bag_id)
                    {
                        slot.unlocked = true;
                    }
                }
            }
            let dungeons = ctx.catalog.restaurant_dungeons(req.activity_id);
            if let Some(next_d) = dungeons
                .iter()
                .find(|d| d.unlock_dungeon_id == cleared_id && !d.is_refresh)
                .or_else(|| dungeons.iter().find(|d| d.unlock_dungeon_id == cleared_id))
            {
                state.dungeon_id = next_d.id;
                state.customers = build_restaurant_customers(ctx.catalog, req.activity_id, next_d);
            }
            day_notice = Some(state.to_pb_dungeon(ctx.catalog, req.activity_id));
        }

        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "restaurant".into(),
                progress: i64::from(state.dungeon_id),
                claimed: false,
                data_json: serde_json::to_string(&state)
                    .map_err(|e| StoreError::Backend(Box::new(e)))?,
                updated_at: now,
            },
        )
        .await?;
        let dungeon_info = Some(state.to_pb_dungeon(ctx.catalog, req.activity_id));
        let rsp = pb::RestaurantGameEatRsp {
            status: OK,
            customer_index: req.customer_index,
            grid: state.to_pb_grids(),
            dungeon_info,
            activity_id: req.activity_id,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, day_notice, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, day_notice, replayed)) => {
            let mut out = reply_bytes(cmd::RESTAURANT_GAME_EAT_RSP, OK, rsp.encode_to_vec());
            if !replayed && let Some(info) = day_notice {
                out.push_notice(
                    cmd::RESTAURANT_GAME_DAY_NOTICE,
                    pb::RestaurantGameDayNotice {
                        status: OK,
                        dungeon_info: Some(info),
                        activity_id: req.activity_id,
                    }
                    .encode_to_vec(),
                );
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::RESTAURANT_GAME_EAT_RSP,
                status,
                pb::RestaurantGameEatRsp {
                    status,
                    customer_index: req.customer_index,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_restaurant_quest<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::RestaurantGameQuestRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::RestaurantGameQuestRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "restaurant_quest",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        let quest = ctx
            .catalog
            .restaurant_quests(req.activity_id)
            .into_iter()
            .find(|q| q.quest_id == req.quest_id)
            .ok_or(DomainError::MissingConfig)?;
        let saved = tx
            .load_activity_tx(ctx.player, req.activity_id, "restaurant")
            .await?;
        let (mut state, _) = load_or_init_restaurant(
            ctx.catalog,
            req.activity_id,
            saved.as_ref().map(|r| r.data_json.as_str()),
            today,
        )?;
        if quest.param_dungeon_id != 0 && !state.cleared_dungeons.contains(&quest.param_dungeon_id)
        {
            return Err(DomainError::NotEligible.into());
        }
        if state.claimed_quests.contains(&req.quest_id) {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let mut items = Vec::new();
        if quest.coin_item_id != 0 && quest.coin_num > 0 {
            items.push(PendingChestItem {
                item_id: quest.coin_item_id,
                count: quest.coin_num,
                gear: None,
            });
        }
        if quest.integral_item_id != 0 && quest.integral_num > 0 {
            items.push(PendingChestItem {
                item_id: quest.integral_item_id,
                count: quest.integral_num,
                gear: None,
            });
        }
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::RestaurantQuest {
                    activity_id: req.activity_id,
                    quest_id: req.quest_id,
                },
                trigger: CostTrigger::RestaurantQuest,
                delivery: if items.is_empty() {
                    Delivery::None
                } else {
                    Delivery::Inventory
                },
                cost: None,
            },
            &items,
            &mut InventoryDebits::default(),
        )
        .await?;
        state.claimed_quests.push(req.quest_id);
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "restaurant".into(),
                progress: i64::from(state.dungeon_id),
                claimed: false,
                data_json: serde_json::to_string(&state)
                    .map_err(|e| StoreError::Backend(Box::new(e)))?,
                updated_at: now,
            },
        )
        .await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::RestaurantGameQuestRewardRsp {
            status: OK,
            quest: Some(pb::RestaurantGameQuestInfo {
                quest_id: req.quest_id,
                status: 3,
            }),
            item_details: grant.details.clone(),
            activity_id: req.activity_id,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, replayed)) => {
            let mut out = reply_bytes(
                cmd::RESTAURANT_GAME_QUEST_REWARD_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            if !replayed {
                push_grant_notices(&mut out, &grant);
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::RESTAURANT_GAME_QUEST_REWARD_RSP,
                status,
                pb::RestaurantGameQuestRewardRsp {
                    status,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SandbagBoxState {
    seq: u32,
    pool_id: u32,
    item_id: u32,
    num: i64,
    use_status: bool,
    create_time: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SandbagState {
    day_key: i64,
    total_hits: i64,
    daily_hits: i64,
    next_seq: u32,
    boxes: Vec<SandbagBoxState>,
    claimed_server_milestones: Vec<u32>,
    daily_pool_counts: BTreeMap<u32, u32>,
    total_pool_counts: BTreeMap<u32, u32>,
}

impl SandbagState {
    fn roll_day(&mut self, today: i64) {
        if self.day_key < today {
            self.day_key = today;
            self.daily_hits = 0;
            self.daily_pool_counts.clear();
        }
    }

    fn to_pb(&self, activity_id: u32) -> pb::PlayerActivitySandbag {
        pb::PlayerActivitySandbag {
            activity_id,
            box_list: self
                .boxes
                .iter()
                .map(|b| pb::PlayerActivityDailyBox {
                    seq: b.seq,
                    item_id: b.item_id,
                    num: b.num,
                    use_status: b.use_status,
                    create_time: b.create_time,
                    pool_id: b.pool_id,
                })
                .collect(),
            server_reward: self.claimed_server_milestones.clone(),
            server_progress: self.total_hits,
        }
    }
}

fn load_sandbag_state(saved: Option<&ActivityStateRow>, today: i64) -> SandbagState {
    let mut state = saved
        .and_then(|r| serde_json::from_str::<SandbagState>(&r.data_json).ok())
        .unwrap_or_else(|| SandbagState {
            day_key: today,
            next_seq: 1,
            ..Default::default()
        });
    if state.next_seq == 0 {
        state.next_seq = 1;
    }
    state.roll_day(today);
    state
}

async fn handle_sandbag_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::ActivitySandbagRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivitySandbagRewardRsp,
            GrantOutcome,
            pb::PlayerActivitySandbag,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "sandbag_reward", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            let saved = tx
                .load_activity_tx(ctx.player, req.activity_id, "sandbag")
                .await?;
            let st = load_sandbag_state(saved.as_ref(), today);
            return Ok((
                rsp,
                GrantOutcome::default(),
                st.to_pb(req.activity_id),
                Default::default(),
                true,
            ));
        }
        let cfg = ctx
            .catalog
            .sandbag_activity(req.activity_id)
            .ok_or(StoreError::MissingConfig)?;
        if req.seq_list.is_empty() {
            return Err(DomainError::InvalidInput.into());
        }
        let unique: BTreeSet<u32> = req.seq_list.iter().copied().collect();
        if unique.len() != req.seq_list.len() {
            return Err(DomainError::InvalidInput.into());
        }
        let saved = tx
            .load_activity_tx(ctx.player, req.activity_id, "sandbag")
            .await?;
        let mut state = load_sandbag_state(saved.as_ref(), today);
        let mut reward_items: Vec<PendingChestItem> = Vec::new();
        match req.reward_type {
            0 => {
                for &seq in &req.seq_list {
                    let box_row = state
                        .boxes
                        .iter_mut()
                        .find(|b| b.seq == seq)
                        .ok_or(DomainError::NotEligible)?;
                    if box_row.use_status {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    let count =
                        u32::try_from(box_row.num).map_err(|_| DomainError::InvalidInput)?;
                    if box_row.item_id == 0 || count == 0 {
                        return Err(StoreError::MissingConfig.into());
                    }
                    box_row.use_status = true;
                    reward_items.push(PendingChestItem {
                        item_id: box_row.item_id,
                        count,
                        gear: None,
                    });
                }
            }
            1 => {
                for &seq in &req.seq_list {
                    let milestone = cfg
                        .server_milestones
                        .iter()
                        .find(|m| m.index == seq)
                        .ok_or(DomainError::MissingConfig)?;
                    if state.claimed_server_milestones.contains(&seq) {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    if state.total_hits < milestone.completion_count {
                        return Err(DomainError::NotEligible.into());
                    }
                    state.claimed_server_milestones.push(seq);
                    for &(item_id, count) in &milestone.rewards {
                        if item_id != 0 && count > 0 {
                            reward_items.push(PendingChestItem {
                                item_id,
                                count,
                                gear: None,
                            });
                        }
                    }
                }
            }
            _ => return Err(DomainError::InvalidInput.into()),
        }
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::SandbagReward {
                    activity_id: req.activity_id,
                    reward_type: req.reward_type,
                },
                trigger: CostTrigger::SandbagReward,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &reward_items,
            &mut InventoryDebits::default(),
        )
        .await?;
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "sandbag".into(),
                progress: state.total_hits,
                claimed: false,
                data_json: serde_json::to_string(&state)
                    .map_err(|e| StoreError::Backend(Box::new(e)))?,
                updated_at: now,
            },
        )
        .await?;
        let progress = consume_grant_items(&mut tx, ctx, &grant).await?;
        let rsp = pb::ActivitySandbagRewardRsp {
            status: OK,
            activity_id: req.activity_id,
            seq_list: req.seq_list,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, state.to_pb(req.activity_id), progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, info, progress, replayed)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_SANDBAG_REWARD_RSP, OK, rsp.encode_to_vec());
            if !replayed {
                push_grant_notices(&mut out, &grant);
                out.push_notice(
                    cmd::ACTIVITY_SANDBAG_NOTICE,
                    pb::ActivitySandbagNotice {
                        status: OK,
                        info: vec![info],
                    }
                    .encode_to_vec(),
                );
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_SANDBAG_REWARD_RSP,
                status,
                pb::ActivitySandbagRewardRsp {
                    status,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_sandbag_hit<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository + ExplorationRepository,
{
    let req = pb::ActivitySandbagHitReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let today = cn_day_number(now);
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::ActivitySandbagHitRsp,
            Option<pb::PlayerActivityDailyBox>,
        ),
        ServiceError,
    > = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "sandbag_hit",
            &payload,
        )
        .await?
        {
            return Ok((rsp, None));
        }
        let cfg = ctx
            .catalog
            .sandbag_activity(req.activity_id)
            .ok_or(StoreError::MissingConfig)?;
        if !(1..=100).contains(&req.hit_count) {
            return Err(DomainError::InvalidInput.into());
        }
        if req.npc_id != 0 && cfg.object_id != 0 && req.npc_id != cfg.object_id {
            return Err(DomainError::InvalidInput.into());
        }
        let saved = tx
            .load_activity_tx(ctx.player, req.activity_id, "sandbag")
            .await?;
        let mut state = load_sandbag_state(saved.as_ref(), today);
        state.total_hits = state.total_hits.saturating_add(i64::from(req.hit_count));
        state.daily_hits = state.daily_hits.saturating_add(i64::from(req.hit_count));
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let mut dropped = None;
        // LocalRules::SandbagDropV1 (L): spawns up to one box per hit report within pool output_ceiling.
        for pool in &cfg.pools {
            let used = if pool.reset_type == 1 {
                state
                    .daily_pool_counts
                    .get(&pool.index)
                    .copied()
                    .unwrap_or(0)
            } else {
                state
                    .total_pool_counts
                    .get(&pool.index)
                    .copied()
                    .unwrap_or(0)
            };
            if used >= pool.output_ceiling {
                continue;
            }
            let items = resolve_reward(
                &mut tx,
                ctx.catalog,
                ctx.player,
                pool.reward_pool_group_id,
                player_lv,
            )
            .await?
            .ok_or(StoreError::MissingConfig)?;
            let &(item_id, item_num) = items.first().ok_or(StoreError::MissingConfig)?;
            let seq = state.next_seq;
            state.next_seq = state.next_seq.saturating_add(1);
            if pool.reset_type == 1 {
                *state.daily_pool_counts.entry(pool.index).or_default() += 1;
            } else {
                *state.total_pool_counts.entry(pool.index).or_default() += 1;
            }
            let entry = SandbagBoxState {
                seq,
                pool_id: pool.index,
                item_id,
                num: i64::from(item_num),
                use_status: false,
                create_time: now,
            };
            dropped = Some(pb::PlayerActivityDailyBox {
                seq: entry.seq,
                item_id: entry.item_id,
                num: entry.num,
                use_status: false,
                create_time: entry.create_time,
                pool_id: entry.pool_id,
            });
            state.boxes.push(entry);
            break;
        }
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "sandbag".into(),
                progress: state.total_hits,
                claimed: false,
                data_json: serde_json::to_string(&state)
                    .map_err(|e| StoreError::Backend(Box::new(e)))?,
                updated_at: now,
            },
        )
        .await?;
        let rsp = pb::ActivitySandbagHitRsp {
            status: OK,
            activity_id: req.activity_id,
            npc_id: req.npc_id,
            hit_count: u32::try_from(state.daily_hits).unwrap_or(u32::MAX),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, dropped))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, dropped)) => {
            let mut out = reply_bytes(cmd::ACTIVITY_SANDBAG_HIT_RSP, OK, rsp.encode_to_vec());
            if let Some(box_entry) = dropped {
                out.push_notice(
                    cmd::ACTIVITY_SANDBAG_DROP_NOTICE,
                    pb::ActivitySandbagDropNotice {
                        status: OK,
                        activity_id: req.activity_id,
                        box_list: vec![box_entry],
                    }
                    .encode_to_vec(),
                );
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_SANDBAG_HIT_RSP,
                status,
                pb::ActivitySandbagHitRsp {
                    status,
                    activity_id: req.activity_id,
                    npc_id: req.npc_id,
                    hit_count: 0,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_koi_use_item<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + ActivitiesReader,
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let req = pb::ActivityKoiUseItemReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(row) = ctx.catalog.jinli_row(req.activity_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::ACTIVITY_KOI_USE_ITEM_RSP,
            status,
            pb::ActivityKoiUseItemRsp {
                status,
                activity_id: req.activity_id,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let count = req.num.max(1);
    let cost_item = row
        .get("params2")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(6044);
    let now = ctx.clock.unix_seconds();
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<pb::ActivityKoiUseItemRsp, ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "koi_use_item",
            &payload,
        )
        .await?
        {
            return Ok(rsp);
        }
        debits
            .spend(&mut tx, ctx.player, cost_item, i64::from(count))
            .await?;
        let prior = tx
            .load_activity_tx(ctx.player, req.activity_id, "koi")
            .await?
            .map_or(0, |r| r.progress);
        let mut codes = Vec::with_capacity(usize::try_from(count).unwrap_or(1));
        for i in 0..count {
            let ticket = prior.saturating_add(i64::from(i)).saturating_add(1);
            codes.push(format!("KOI-{}-{ticket:06}", ctx.player.0));
        }
        tx.save_activity_tx(
            ctx.player,
            &ActivityStateRow {
                activity_id: req.activity_id,
                sub_key: "koi".into(),
                progress: prior.saturating_add(i64::from(count)),
                claimed: false,
                data_json: "{}".into(),
                updated_at: now,
            },
        )
        .await?;
        let rsp = pb::ActivityKoiUseItemRsp {
            status: OK,
            num: count,
            codes,
            activity_id: req.activity_id,
        };
        record(&mut tx, ctx.player, ctx.request_key, rsp).await
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => {
            let mut out = reply_bytes(cmd::ACTIVITY_KOI_USE_ITEM_RSP, OK, rsp.encode_to_vec());
            debits.push_notice(&mut out, ctx.catalog);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::ACTIVITY_KOI_USE_ITEM_RSP,
                status,
                pb::ActivityKoiUseItemRsp {
                    status,
                    activity_id: req.activity_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

fn sign_mask(states: &[ActivityStateRow]) -> u32 {
    states
        .iter()
        .filter(|s| s.claimed)
        .filter_map(|s| s.sub_key.strip_prefix("sign:")?.parse::<u32>().ok())
        .filter(|&day| (1..32).contains(&day))
        .fold(0, |mask, day| mask | (1 << day))
}

async fn sign_state(
    tx: &mut impl ActivitiesRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    id: u32,
    days: u32,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::PlayerActivitySignIn>, StoreError> {
    let Some((start, end)) = catalog.activity_window(id) else {
        return Ok(None);
    };
    if client_seconds < start || (end != 0 && client_seconds > end) {
        return Ok(None);
    }
    let today = cn_day_number(now);
    let first = today - (cn_day_number(client_seconds) - cn_day_number(start));
    let logins = tx.login_days(player, first, today).await?;
    let states = tx.list_activity_states_tx(player, id).await?;
    Ok(Some(pb::PlayerActivitySignIn {
        activity_id: id,
        open_time: start * 1000,
        close_time: end * 1000,
        login_day: logins.clamp(1, u64::from(days)) as u32,
        reward_id: sign_mask(&states),
        init_time: start * 1000,
    }))
}

pub async fn build_sign_notice<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::ActivitySignInDataNotice>, StoreError>
where
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let mut info = Vec::new();
    let schedules: Vec<_> = catalog
        .active_activity_ids(client_seconds)
        .into_iter()
        .filter_map(|id| catalog.sign_schedule(id).map(|(_, days)| (id, days)))
        .collect();
    if schedules.is_empty() {
        return Ok(None);
    }
    let mut tx = store.begin().await?;
    for (id, days) in schedules {
        if let Some(entry) =
            sign_state(&mut tx, catalog, player, id, days, client_seconds, now).await?
        {
            info.push(entry);
        }
    }
    tx.commit().await?;
    Ok((!info.is_empty()).then_some(pb::ActivitySignInDataNotice { status: OK, info }))
}

fn to_wire_ms(secs: i64) -> i64 {
    if secs > 0 {
        secs.saturating_mul(1_000)
    } else {
        0
    }
}

pub fn build_activity_change_notice(
    catalog: &lh_catalog::Catalog,
    client_seconds: i64,
) -> Option<pb::ActivityChangeNotice> {
    // Sign models are activated by 1984 itself after their reward array
    // has been initialized. A bare 1982 leaves RewardState null.
    let mut activity_id = catalog.active_activity_ids(client_seconds);
    activity_id.retain(|&id| {
        !catalog
            .activity_row(id)
            .is_some_and(|r| matches!(r["new_activity_type"].as_u64(), Some(1 | 6 | 14)))
    });
    if let Some((act_id, _, _, _)) = catalog.active_battle_pass_activity(client_seconds)
        && !activity_id.contains(&act_id)
    {
        activity_id.push(act_id);
    }
    for (act_id, _, _, _) in catalog.active_turntable_activities(client_seconds) {
        if !activity_id.contains(&act_id) {
            activity_id.push(act_id);
        }
    }
    (!activity_id.is_empty()).then_some(pb::ActivityChangeNotice {
        status: OK,
        is_open: true,
        activity_id,
    })
}

pub async fn build_activity_change_notice_for(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
) -> Result<Option<pb::ActivityChangeNotice>, StoreError> {
    let Some(mut notice) = build_activity_change_notice(catalog, client_seconds) else {
        return Ok(None);
    };
    let mut keep = Vec::with_capacity(notice.activity_id.len());
    for id in notice.activity_id {
        if catalog
            .activity_row(id)
            .is_some_and(|r| r["new_activity_type"].as_u64() == Some(3))
        {
            continue;
        }
        if catalog.activity_quest_row(id).is_some() {
            let states = store.list_activity_states(player, id).await?;
            if is_activity_quest_completed(catalog, id, &states) {
                continue;
            }
        }
        keep.push(id);
    }
    if let Some(active) = resolve_active_battle_pass(store, catalog, player, client_seconds).await?
        && !keep.contains(&active.activity_id)
    {
        keep.push(active.activity_id);
    }
    notice.activity_id = keep;
    Ok((!notice.activity_id.is_empty()).then_some(notice))
}

fn is_activity_quest_completed(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    states: &[ActivityStateRow],
) -> bool {
    let indexes = catalog.activity_quest_progress_indexes(activity_id);
    let achieves = catalog.activity_quest_achieve_ids(activity_id);
    if indexes.is_empty() && achieves.is_empty() {
        return false;
    }
    indexes.iter().all(|idx| {
        states
            .iter()
            .any(|s| s.claimed && s.sub_key == format!("quest_progress:{idx}"))
    }) && achieves.iter().all(|aid| {
        states
            .iter()
            .any(|s| s.claimed && s.sub_key == format!("quest:{aid}"))
    })
}

/// Milestone `index` in the number the client keeps them in. They count from one.
fn milestone_bit(index: u32) -> u32 {
    match index {
        1..31 => 1 << index,
        _ => 0,
    }
}

fn project_activity_quest(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    states: &[ActivityStateRow],
    client_seconds: i64,
) -> pb::PlayerActivityQuest {
    let (open_time, close_time) = catalog.activity_window(activity_id).unwrap_or((0, 0));
    let mut progress_reward = 0_u32;
    let mut reward_achieve = Vec::new();
    for s in states {
        if !s.claimed {
            continue;
        }
        if let Some(idx) = s
            .sub_key
            .strip_prefix("quest_progress:")
            .and_then(|v| v.parse::<u32>().ok())
        {
            progress_reward |= milestone_bit(idx);
        } else if let Some(aid) = s
            .sub_key
            .strip_prefix("quest:")
            .and_then(|v| v.parse::<u32>().ok())
        {
            reward_achieve.push(aid);
        }
    }
    let open_day = if open_time > 0 {
        u32::try_from((cn_day_number(client_seconds) - cn_day_number(open_time) + 1).max(1))
            .unwrap_or(1)
    } else {
        1
    };
    pb::PlayerActivityQuest {
        activity_id,
        open_time: to_wire_ms(open_time),
        close_time: to_wire_ms(close_time),
        progress_reward,
        reward_achieve,
        open_day,
    }
}

pub async fn build_activity_quest_notice_for(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    activity_id: u32,
    client_seconds: i64,
) -> Result<Option<pb::ActivityQuestDataNotice>, StoreError> {
    if catalog.activity_quest_row(activity_id).is_none() {
        return Ok(None);
    }
    let states = store.list_activity_states(player, activity_id).await?;
    if is_activity_quest_completed(catalog, activity_id, &states) {
        return Ok(None);
    }
    Ok(Some(pb::ActivityQuestDataNotice {
        status: OK,
        info: vec![project_activity_quest(
            catalog,
            activity_id,
            &states,
            client_seconds,
        )],
    }))
}

pub async fn build_activity_quest_notice(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
) -> Result<Option<pb::ActivityQuestDataNotice>, StoreError> {
    let rows = catalog.rows("ActivityQuest", "activity_quest");
    if rows.is_empty() {
        return Ok(None);
    }
    let mut info = Vec::new();
    let has_activity_table = !catalog.rows("Activity", "activity").is_empty();
    if has_activity_table {
        for activity_id in
            catalog.active_activity_ids_for("ActivityQuest", "activity_quest", None, client_seconds)
        {
            let states = store.list_activity_states(player, activity_id).await?;
            if is_activity_quest_completed(catalog, activity_id, &states) {
                continue;
            }
            info.push(project_activity_quest(
                catalog,
                activity_id,
                &states,
                client_seconds,
            ));
        }
    } else {
        for row in rows {
            let Some(activity_id) = row
                .get("i_d")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
            else {
                continue;
            };
            let states = store.list_activity_states(player, activity_id).await?;
            if is_activity_quest_completed(catalog, activity_id, &states) {
                continue;
            }
            info.push(project_activity_quest(
                catalog,
                activity_id,
                &states,
                client_seconds,
            ));
        }
    }
    Ok((!info.is_empty()).then_some(pb::ActivityQuestDataNotice { status: OK, info }))
}

/// The task of a daily refresh pool that is open today, the only one of its pool that can be claimed.
fn refresh_achieve_of_today(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    client_seconds: i64,
) -> Option<u32> {
    let (start, _) = catalog.activity_window(activity_id)?;
    catalog.activity_regular_refresh_achieve(
        activity_id,
        cn_day_number(client_seconds) - cn_day_number(start),
    )
}

fn project_activity_regular(
    catalog: &lh_catalog::Catalog,
    activity_id: u32,
    states: &[ActivityStateRow],
    client_seconds: i64,
    today: i64,
) -> pb::PlayerActivityRegular {
    let (open_time, close_time) = catalog.activity_window(activity_id).unwrap_or((0, 0));
    let mut daily_map: BTreeMap<u32, bool> = BTreeMap::new();
    let mut daily_refresh_map: BTreeMap<u32, bool> = BTreeMap::new();
    let mut pool_map: BTreeMap<u32, bool> = BTreeMap::new();
    for s in states {
        if let Some(rest) = s.sub_key.strip_prefix("regular:")
            && let Some((ptype_str, aid_str)) = rest.split_once(':')
            && let (Ok(stored_pt), Ok(achieve_id)) =
                (ptype_str.parse::<u32>(), aid_str.parse::<u32>())
        {
            let real_pt = catalog
                .activity_regular_pool_type_for_achieve(activity_id, achieve_id)
                .unwrap_or(stored_pt);
            match real_pt {
                1 => {
                    let is_reward = s.claimed && cn_day_number(s.updated_at) >= today;
                    daily_map
                        .entry(achieve_id)
                        .and_modify(|v| *v |= is_reward)
                        .or_insert(is_reward);
                    // The client marks claimed tasks from this list only, whatever pool they are in. It
                    // reads the daily list for random pools alone (`ActivitySystem.OnRegularActivityInfo`).
                    if is_reward {
                        pool_map.insert(achieve_id, true);
                    }
                }
                2 => {
                    daily_refresh_map
                        .entry(achieve_id)
                        .and_modify(|v| *v |= s.claimed)
                        .or_insert(s.claimed);
                }
                // Only the task of the day is shown, below.
                4 => {}
                _ => {
                    pool_map
                        .entry(achieve_id)
                        .and_modify(|v| *v |= s.claimed)
                        .or_insert(s.claimed);
                }
            }
        }
    }
    for aid in catalog.activity_regular_daily_achieves(activity_id) {
        daily_map.entry(aid).or_insert(false);
    }
    // The client keeps no list of its own for this pool: SetRandomAchieveIDs shows what is sent here.
    if let Some(aid) = refresh_achieve_of_today(catalog, activity_id, client_seconds) {
        daily_refresh_map.insert(aid, is_regular_claimed_in_states(states, aid, Some(today)));
    }
    let to_vec = |map: BTreeMap<u32, bool>| {
        map.into_iter()
            .map(|(achieve_id, is_reward)| pb::ActivityRegularAchieve {
                achieve_id,
                is_reward,
            })
            .collect()
    };
    pb::PlayerActivityRegular {
        activity_id,
        open_time: to_wire_ms(open_time),
        close_time: to_wire_ms(close_time),
        daily_achieve: to_vec(daily_map),
        pool_achieve: to_vec(pool_map),
        daily_refresh_achieve: to_vec(daily_refresh_map),
        param1: client_seconds > 0,
    }
}

pub(crate) fn regular_sub_key_matches(sub_key: &str, achieve_id: u32) -> bool {
    sub_key
        .strip_prefix("regular:")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(pt, aid)| pt.parse::<u32>().is_ok() && aid.parse::<u32>() == Ok(achieve_id))
}

pub(crate) fn is_regular_claim_active(
    sub_key: &str,
    claimed: bool,
    updated_at: i64,
    achieve_id: u32,
    is_daily: bool,
    today: i64,
) -> bool {
    claimed
        && regular_sub_key_matches(sub_key, achieve_id)
        && (!is_daily || cn_day_number(updated_at) >= today)
}

pub async fn ensure_dessert_supply_daily_achieve_tx(
    tx: &mut impl ActivitiesRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    today: i64,
    now_secs: i64,
) -> Result<Vec<pb::Achieve>, StoreError> {
    let achieves = catalog.activity_regular_daily_achieves(4008);
    if achieves.is_empty() {
        return Ok(Vec::new());
    }
    let states = tx.list_activity_states_tx(player, 4008).await?;
    let mut ready = Vec::new();
    for aid in achieves {
        let claimed_today = is_regular_claimed_in_states(&states, aid, Some(today));
        tx.upsert_achieve(
            player,
            &crate::handlers::progression::AchieveRow {
                achieve_id: aid,
                count: 1,
                finished: true,
                finish_time: now_secs,
                rewarded: claimed_today,
            },
        )
        .await?;
        ready.push(pb::Achieve {
            achieve_id: aid,
            count: 1,
        });
    }
    Ok(ready)
}

fn is_regular_claimed_in_states(
    states: &[ActivityStateRow],
    achieve_id: u32,
    daily_today: Option<i64>,
) -> bool {
    let (is_daily, today) = match daily_today {
        Some(t) => (true, t),
        None => (false, 0),
    };
    states.iter().any(|s| {
        is_regular_claim_active(
            &s.sub_key,
            s.claimed,
            s.updated_at,
            achieve_id,
            is_daily,
            today,
        )
    })
}

/// The count the client gets for an activity task at login. It starts every task at zero, and shows a
/// claimed one as claimed only once its count is full (seen in the game: claimed tasks read `未完成`
/// after the next login). A claimed task is therefore never sent below its goal.
fn shown_count(catalog: &lh_catalog::Catalog, achieve_id: u32, count: u64, claimed: bool) -> u64 {
    if claimed {
        count.max(u64::from(catalog.achieve_count_param(achieve_id)))
    } else {
        count
    }
}

pub async fn collect_activity_achieves_tx(
    tx: &mut impl ActivitiesRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
    now_secs: i64,
) -> Result<Vec<pb::Achieve>, StoreError> {
    let today = cn_day_number(now_secs);
    let mut seen = BTreeSet::new();
    let mut out =
        ensure_dessert_supply_daily_achieve_tx(tx, catalog, player, today, now_secs).await?;
    for aid in catalog.activity_regular_daily_achieves(4008) {
        seen.insert(aid);
    }

    for act_id in
        catalog.active_activity_ids_for("ActivityQuest", "activity_quest", None, client_seconds)
    {
        let states = tx.list_activity_states_tx(player, act_id).await?;
        if is_activity_quest_completed(catalog, act_id, &states) {
            continue;
        }
        for aid in catalog.activity_quest_achieve_ids(act_id) {
            let quest_key = format!("quest:{aid}");
            let claimed = states.iter().any(|s| s.claimed && s.sub_key == quest_key);
            let count = crate::progress_engine::effective_achieve_count(
                tx,
                catalog,
                player,
                aid,
                crate::progress_engine::AchieveCheckWindow::Permanent,
            )
            .await?;
            let count = shown_count(catalog, aid, count, claimed);
            if count > 0 && seen.insert(aid) {
                out.push(pb::Achieve {
                    achieve_id: aid,
                    count,
                });
            }
        }
    }

    for act_id in catalog.active_activity_ids_for(
        "ActivityRegular",
        "activity_regular",
        Some(4),
        client_seconds,
    ) {
        let states = tx.list_activity_states_tx(player, act_id).await?;
        for pool_type in [1_u32, 4, 2, 3] {
            let is_daily = matches!(pool_type, 1 | 4);
            let window = if is_daily {
                crate::progress_engine::AchieveCheckWindow::Daily { today }
            } else {
                activity_login_window(catalog, act_id, now_secs, client_seconds)
            };
            for aid in catalog.activity_regular_pool_achieves(act_id, pool_type) {
                let claimed = is_regular_claimed_in_states(&states, aid, is_daily.then_some(today));
                let count = crate::progress_engine::effective_achieve_count(
                    tx, catalog, player, aid, window,
                )
                .await?;
                let count = shown_count(catalog, aid, count, claimed);
                if (is_daily || count > 0) && seen.insert(aid) {
                    out.push(pb::Achieve {
                        achieve_id: aid,
                        count,
                    });
                }
            }
        }
    }
    Ok(out)
}

pub async fn build_activity_regular_notice_for(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    activity_id: u32,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::ActivityRegularDataNotice>, StoreError> {
    if catalog.activity_regular_row(activity_id).is_none() {
        return Ok(None);
    }
    let today = cn_day_number(now);
    let states = store.list_activity_states(player, activity_id).await?;
    Ok(Some(pb::ActivityRegularDataNotice {
        status: OK,
        info: vec![project_activity_regular(
            catalog,
            activity_id,
            &states,
            client_seconds,
            today,
        )],
    }))
}

pub async fn build_activity_regular_notice(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::ActivityRegularDataNotice>, StoreError> {
    let rows = catalog.rows("ActivityRegular", "activity_regular");
    if rows.is_empty() {
        return Ok(None);
    }
    let today = cn_day_number(now);
    let has_activity_table = !catalog.rows("Activity", "activity").is_empty();
    let mut info = Vec::new();
    let mut seen_ids = BTreeSet::new();
    if has_activity_table {
        for activity_id in catalog.active_activity_ids_for(
            "ActivityRegular",
            "activity_regular",
            Some(4),
            client_seconds,
        ) {
            if seen_ids.insert(activity_id) {
                let states = store.list_activity_states(player, activity_id).await?;
                info.push(project_activity_regular(
                    catalog,
                    activity_id,
                    &states,
                    client_seconds,
                    today,
                ));
            }
        }
    }
    for row in rows {
        let Some(activity_id) = row
            .get("i_d")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
        else {
            continue;
        };
        if seen_ids.contains(&activity_id) {
            continue;
        }
        let states = store.list_activity_states(player, activity_id).await?;
        let is_open = catalog
            .activity_window(activity_id)
            .is_some_and(|(s, e)| client_seconds >= s && (e == 0 || client_seconds <= e));
        if !has_activity_table || is_open || !states.is_empty() {
            seen_ids.insert(activity_id);
            info.push(project_activity_regular(
                catalog,
                activity_id,
                &states,
                client_seconds,
                today,
            ));
        }
    }
    Ok((!info.is_empty()).then_some(pb::ActivityRegularDataNotice { status: OK, info }))
}

#[expect(clippy::too_many_arguments)]
fn project_battle_pass_entry(
    catalog: &lh_catalog::Catalog,
    bp: &BattlePassRow,
    wire_activity_id: u32,
    open_time: i64,
    close_time: i64,
    progress_rows: &[(u32, i64, u64)],
    login_today: u64,
    day_key: i64,
    week_key: i64,
    quest_info_out: &mut Vec<pb::Achieve>,
    seen_achieves: &mut BTreeSet<u32>,
) -> pb::PlayerActivityBattlePass {
    let mut daily = Vec::new();
    let mut weekly = Vec::new();
    let mut season = Vec::new();
    for &qid in &bp.claimed_quests {
        match catalog.battle_pass_quest(bp.bp_id, qid).map(|(p, _)| p) {
            Some(1) => daily.push(qid),
            Some(2) => weekly.push(qid),
            _ => season.push(qid),
        }
    }
    for (period, achieve_id, _) in catalog.battle_pass_all_quests(bp.bp_id) {
        if !seen_achieves.insert(achieve_id) {
            continue;
        }
        let kind = catalog
            .achieve_row(achieve_id)
            .and_then(|r| r["new_achieve_condition"].as_u64());
        let expected_key = match period {
            1 => day_key,
            2 => week_key,
            _ => 0,
        };
        let count = if kind == Some(82) && period == 1 {
            login_today
        } else {
            progress_rows
                .iter()
                .find(|&&(id, pk, _)| id == achieve_id && pk == expected_key)
                .map_or(0, |&(_, _, c)| c)
        };
        quest_info_out.push(pb::Achieve { achieve_id, count });
    }
    pb::PlayerActivityBattlePass {
        activity_id: wire_activity_id,
        open_time: to_wire_ms(open_time),
        close_time: to_wire_ms(close_time),
        daily_achieve_reward_lst: daily,
        weekly_achieve_reward_lst: weekly,
        season_achieve_reward_lst: season,
        level: bp.level,
        total_exp: bp.total_exp,
        week_exp: bp.week_exp,
        has_buy: bp.is_paid,
        free_lv_reward_lst: bp.claimed_free.clone(),
        payment_lv_reward_lst: bp.claimed_paid.clone(),
        current_exp: bp.current_exp,
    }
}

fn default_battle_pass_row(bp_id: u32) -> BattlePassRow {
    BattlePassRow {
        bp_id,
        level: 1,
        current_exp: 0,
        total_exp: 0,
        week_exp: 0,
        is_paid: false,
        claimed_free: Vec::new(),
        claimed_paid: Vec::new(),
        claimed_quests: Vec::new(),
    }
}

pub async fn build_battle_pass_notice(
    store: &impl ActivitiesReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::ActivityBattlePassInfoNotice>, StoreError> {
    let Some(active) = resolve_active_battle_pass(store, catalog, player, client_seconds).await?
    else {
        return Ok(None);
    };
    let bp = store
        .list_battle_pass_rows(player)
        .await?
        .into_iter()
        .find(|r| r.bp_id == active.bp_id)
        .unwrap_or_else(|| default_battle_pass_row(active.bp_id));
    let day_key = cn_day_number(now);
    let week_key = cn_week_number(now);
    let (progress_rows, login_today) = store
        .list_bp_progress(player, active.bp_id, active.activity_id, day_key, week_key)
        .await?;
    let mut quest_info_lst = Vec::new();
    let mut seen_achieves = BTreeSet::new();
    let entry = project_battle_pass_entry(
        catalog,
        &bp,
        active.activity_id,
        active.open_utc,
        active.close_utc,
        &progress_rows,
        login_today,
        day_key,
        week_key,
        &mut quest_info_lst,
        &mut seen_achieves,
    );
    Ok(Some(pb::ActivityBattlePassInfoNotice {
        status: OK,
        info: vec![entry],
        quest_info_lst,
    }))
}

pub async fn build_battle_pass_notice_for_tx<R: ActivitiesRepository>(
    tx: &mut R,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    active: &ActiveBattlePass,
    now: i64,
) -> Result<Option<pb::ActivityBattlePassInfoNotice>, StoreError> {
    let day_key = cn_day_number(now);
    let week_key = cn_week_number(now);
    let bp = tx.load_battle_pass_tx(player, active.bp_id).await?;
    let (progress_rows, login_today) = tx
        .list_bp_progress_tx(player, active.bp_id, active.activity_id, day_key, week_key)
        .await?;
    let mut quest_info_lst = Vec::new();
    let mut seen_achieves = BTreeSet::new();
    let entry = project_battle_pass_entry(
        catalog,
        &bp,
        active.activity_id,
        active.open_utc,
        active.close_utc,
        &progress_rows,
        login_today,
        day_key,
        week_key,
        &mut quest_info_lst,
        &mut seen_achieves,
    );
    Ok(Some(pb::ActivityBattlePassInfoNotice {
        status: OK,
        info: vec![entry],
        quest_info_lst,
    }))
}

fn project_turntable_entry(
    rule: &lh_catalog::TurntableRule,
    counts: &BTreeMap<u32, u32>,
    open_s: i64,
    close_s: i64,
) -> pb::PlayerActivityTurntable {
    let items = rule
        .slots
        .iter()
        .map(|slot| {
            let used = counts.get(&slot.index).copied().unwrap_or(0);
            let remain_count = i32::try_from(slot.limit_num.saturating_sub(used)).unwrap_or(0);
            (
                slot.index,
                pb::TurntableItem {
                    index: slot.index,
                    item_id: slot.item_id,
                    item_num: slot.item_num,
                    remain_count,
                    is_special: slot.is_special,
                },
            )
        })
        .collect();
    pb::PlayerActivityTurntable {
        activity_id: rule.activity_id,
        open_time: to_wire_ms(open_s),
        close_time: to_wire_ms(close_s),
        items,
        single_discount: counts.is_empty(),
    }
}

pub async fn build_turntable_data_notice<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
) -> Result<Option<pb::ActivityTurntableDataNotice>, StoreError>
where
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let active = catalog.active_turntable_activities(client_seconds);
    if active.is_empty() {
        return Ok(None);
    }
    let mut tx = store.begin().await?;
    let notice = turntable_snapshot(&mut tx, catalog, player, active).await?;
    tx.commit().await?;
    Ok(notice)
}

async fn turntable_snapshot(
    tx: &mut impl ActivitiesRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    active: Vec<(u32, u32, i64, i64)>,
) -> Result<Option<pb::ActivityTurntableDataNotice>, StoreError> {
    let mut activities = Vec::with_capacity(active.len());
    for (id, _, start, end) in active {
        let rule = catalog
            .turntable_rule(id)
            .ok_or(StoreError::MissingConfig)?;
        let counts = tx.activity_record_counts_tx(player, id).await?;
        activities.push(project_turntable_entry(&rule, &counts, start, end));
    }
    Ok(
        (!activities.is_empty()).then_some(pb::ActivityTurntableDataNotice {
            status: OK,
            activities,
        }),
    )
}

pub async fn build_activity_gift_notice<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_seconds: i64,
    now: i64,
) -> Result<Option<pb::ActivityGiftDataNotice>, StoreError>
where
    for<'a> S::Transaction<'a>: ActivitiesRepository,
{
    let active = catalog.active_gift_activities(client_seconds);
    if active.is_empty() {
        return Ok(None);
    }
    let mut tx = store.begin().await?;
    let mut info = Vec::with_capacity(active.len());
    let mut quest_info_lst = Vec::new();
    for (act_id, cfg_id, open_s, close_s) in active {
        let states = tx.list_activity_states_tx(player, act_id).await?;
        let mut rewarded = Vec::new();
        for s in &states {
            if s.claimed
                && let Some(aid) = s
                    .sub_key
                    .strip_prefix("gift:")
                    .and_then(|v| v.parse::<u32>().ok())
                && !rewarded.contains(&aid)
            {
                rewarded.push(aid);
            }
        }
        let window = activity_login_window(catalog, act_id, now, client_seconds);
        for aid in catalog.activity_gift_achieves(cfg_id) {
            let count = crate::progress_engine::effective_achieve_count(
                &mut tx, catalog, player, aid, window,
            )
            .await?;
            quest_info_lst.push(pb::Achieve {
                achieve_id: aid,
                count,
            });
        }
        info.push(pb::PlayerActivityGift {
            activity_id: act_id,
            open_time: to_wire_ms(open_s),
            close_time: to_wire_ms(close_s),
            rewarded_id_lst: rewarded,
            has_buy: false,
        });
    }
    tx.commit().await?;
    Ok((!info.is_empty()).then_some(pb::ActivityGiftDataNotice {
        status: OK,
        info,
        quest_info_lst,
    }))
}

#[test]
fn seven_day_sign_mask_uses_one_based_day_bits() {
    let state = |key: &str, claimed| ActivityStateRow {
        activity_id: 260730105,
        sub_key: key.to_owned(),
        claimed,
        progress: 1,
        data_json: "{}".into(),
        updated_at: 0,
    };
    assert_eq!(sign_mask(&[]), 0);
    assert_eq!(
        sign_mask(&[
            state("sign:1", true),
            state("sign:7", true),
            state("sign:3", false),
            state("sign:0", true),
            state("sign:32", true),
            state("quest:2", true),
        ]),
        0b10000010
    );
}
