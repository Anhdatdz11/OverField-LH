use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        exploration::{ExplorationRepository, PendingChestItem},
        item_ops::{
            BatchInventoryRepository, FAIL, GrantOutcome, InventoryDebits, OK, map_status,
            push_grant_notices, push_pack_notice, reply_bytes,
        },
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, OutboundCommand, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, record, recorded, replay, settle_in_tx},
};
use lh_catalog::Catalog;
use lh_domain::{
    DomainError,
    companions::{
        CompanionsLocalRules, RIFT_CHANCE_PERCENT, TICKET, catch_chance_bps, explore_finds_ticket,
        explore_item_count, interval_rewards, rift_of_difficulty,
    },
    garden_activity::validate_pet_name,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
    world_clock::HostCivilTime,
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use std::{collections::BTreeMap, future::Future};

pub struct CompanionsAndDispatch;

#[derive(Clone, Debug)]
pub struct ExploreDispatchRow {
    pub is_activity: bool,
    pub explore_id: u32,
    pub times: u32,
    pub start_time: i64,
    pub is_quick_finish: bool,
    pub collect_items: Vec<u32>,
    pub collect_reward: bool,
}

/// The rift of a player, all times in milliseconds.
///
/// Found but not opened: `start_time` is when it was found, `end_time` when it closes again.
/// Opened: `start_time` is when it was opened, `end_time` when its reward is ready.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntervalStateRow {
    pub interval_id: u32,
    pub explore_id: u32,
    pub start_time: i64,
    pub end_time: i64,
    pub is_start: bool,
}

impl IntervalStateRow {
    pub fn found(rift_id: u32, now_ms: i64, retention_ms: i64) -> Self {
        Self {
            interval_id: rift_id,
            explore_id: rift_id,
            start_time: now_ms,
            end_time: now_ms.saturating_add(retention_ms),
            is_start: false,
        }
    }

    pub fn can_open(&self, now_ms: i64) -> bool {
        !self.is_start && self.explore_id != 0 && now_ms < self.end_time
    }
}

#[derive(Clone, Debug)]
pub struct PetRow {
    pub instance_id: u32,
    pub item_id: u32,
    pub name: String,
    pub level: u32,
    pub nature_id: u32,
    pub special_color: bool,
    pub integrity_id: u32,
    pub integrity: Vec<(i32, u32)>,
    pub star: u32,
    pub catch_scene_id: u32,
    pub catch_area_id: u32,
    pub catch_time: i64,
    pub size: u32,
    pub weight: u32,
    pub badge_id: u32,
    pub badge_ids: Vec<u32>,
    pub is_active: bool,
}

pub trait CompanionsReader: Sync {
    fn list_explore_dispatches(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<ExploreDispatchRow>, StoreError>> + Send;

    fn load_interval_state(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<IntervalStateRow, StoreError>> + Send;

    fn list_pets_range(
        &self,
        player: PlayerId,
        start_index: u32,
        end_index: u32,
    ) -> impl Future<Output = Result<(u32, Vec<PetRow>), StoreError>> + Send;
}

pub trait CompanionsRepository:
    BatchInventoryRepository
    + crate::handlers::progression::ProgressionRepository
    + SettlementReceiptRepository
{
    fn load_explore_dispatch_tx(
        &mut self,
        player: PlayerId,
        is_activity: bool,
        explore_id: u32,
    ) -> impl Future<Output = Result<Option<ExploreDispatchRow>, StoreError>> + Send;

    fn list_explore_dispatches_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<ExploreDispatchRow>, StoreError>> + Send;

    fn save_explore_dispatch_tx(
        &mut self,
        player: PlayerId,
        row: &ExploreDispatchRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_interval_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<IntervalStateRow, StoreError>> + Send;

    fn save_interval_tx(
        &mut self,
        player: PlayerId,
        row: &IntervalStateRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn pet_count_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn insert_pet_tx(
        &mut self,
        player: PlayerId,
        row: &PetRow,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn rename_pet_tx(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        name: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn delete_pets_tx(
        &mut self,
        player: PlayerId,
        instance_ids: &[u32],
    ) -> impl Future<Output = Result<Vec<(u32, u32)>, StoreError>> + Send;

    fn clear_active_pet_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn set_active_pet_tx(
        &mut self,
        player: PlayerId,
        instance_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for CompanionsAndDispatch
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::EXPLORE_REQ,
        cmd::EXPLORE_QUICK_FINISH_REQ,
        cmd::EXPLORE_REWARD_REQ,
        cmd::EXPLORE_CANCEL_REQ,
        cmd::EXPLORE_COLLECT_REWARD_REQ,
        cmd::INTERVAL_START_REQ,
        cmd::INTERVAL_JOIN_REQ,
        cmd::INTERVAL_QUICK_REQ,
        cmd::INTERVAL_REWARD_REQ,
        cmd::PET_CAPTURE_REQ,
        cmd::PET_RENAME_REQ,
        cmd::PET_DECOMPOSE_REQ,
        cmd::GET_PET_REQ,
        cmd::CHANGE_PET_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::EXPLORE_REQ => handle_explore_start(ctx, frame).await,
            cmd::EXPLORE_QUICK_FINISH_REQ => handle_explore_quick(ctx, frame).await,
            cmd::EXPLORE_REWARD_REQ => handle_explore_reward(ctx, frame).await,
            cmd::EXPLORE_CANCEL_REQ => handle_explore_cancel(ctx, frame).await,
            cmd::EXPLORE_COLLECT_REWARD_REQ => handle_explore_collect(ctx, frame).await,
            cmd::INTERVAL_START_REQ => handle_interval_start(ctx).await,
            cmd::INTERVAL_JOIN_REQ => handle_interval_join(frame).await,
            cmd::INTERVAL_QUICK_REQ => handle_interval_quick(ctx).await,
            cmd::INTERVAL_REWARD_REQ => handle_interval_reward(ctx, frame).await,
            cmd::PET_CAPTURE_REQ => handle_pet_capture(ctx, frame).await,
            cmd::PET_RENAME_REQ => handle_pet_rename(ctx, frame).await,
            cmd::PET_DECOMPOSE_REQ => handle_pet_decompose(ctx, frame).await,
            cmd::GET_PET_REQ => handle_get_pets(ctx, frame).await,
            cmd::CHANGE_PET_REQ => handle_change_pet(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

enum ExploreCfg {
    Area(lh_catalog::ExploreAreaTemplate),
    Activity(lh_catalog::ExploreActivityTemplate),
}

impl ExploreCfg {
    fn load(catalog: &Catalog, is_activity: bool, explore_id: u32) -> Option<Self> {
        if is_activity {
            catalog
                .explore_activity_config(explore_id)
                .map(Self::Activity)
        } else {
            catalog.explore_area_config(explore_id).map(Self::Area)
        }
    }

    fn need_time_ms(&self) -> i64 {
        match self {
            Self::Area(a) => a.need_time_ms,
            Self::Activity(a) => a.need_time_ms,
        }
    }

    fn quick_cost(&self) -> (u32, u32) {
        match self {
            Self::Area(a) => (a.quick_need_item, a.quick_need_item_count),
            Self::Activity(a) => (a.quick_need_item, a.quick_need_item_count),
        }
    }

    fn item_ids(&self) -> &[u32] {
        match self {
            Self::Area(a) => &a.item_ids,
            Self::Activity(a) => &a.item_ids,
        }
    }

    fn special_reward_item_id(&self) -> Option<u32> {
        match self {
            Self::Area(a) => a.special_reward_item_id,
            Self::Activity(a) => a.special_reward_item_id,
        }
    }
}

pub fn explore_to_pb(row: &ExploreDispatchRow) -> pb::PlayerExploreInfo {
    pb::PlayerExploreInfo {
        explore_id: row.explore_id,
        times: row.times,
        start_time: row.start_time,
        is_quick_finish: row.is_quick_finish,
        collect_item_id: row.collect_items.clone(),
        collect_reward: row.collect_reward,
    }
}

fn explore_reward_pending(
    catalog: &Catalog,
    cfg: &ExploreCfg,
    entropy: u64,
) -> Vec<PendingChestItem> {
    let minutes = u32::try_from(cfg.need_time_ms() / 60_000).unwrap_or(0);
    let mut items: Vec<PendingChestItem> = cfg
        .item_ids()
        .iter()
        .copied()
        .filter(|&id| catalog.item_tag(id).is_some() && catalog.item_is_released(id))
        .map(|item_id| PendingChestItem {
            item_id,
            count: explore_item_count(item_id, minutes),
            gear: None,
        })
        .collect();
    if items.is_empty() {
        items.push(PendingChestItem {
            item_id: 101,
            count: 200,
            gear: None,
        });
    }
    if explore_finds_ticket(minutes, entropy) && catalog.item_tag(TICKET).is_some() {
        items.push(PendingChestItem {
            item_id: TICKET,
            count: 1,
            gear: None,
        });
    }
    items
}

fn explore_collect_reward_item(catalog: &Catalog, cfg: &ExploreCfg) -> (u32, u32) {
    match cfg.special_reward_item_id() {
        Some(item_id)
            if catalog.item_tag(item_id).is_some() && catalog.item_is_released(item_id) =>
        {
            (
                item_id,
                CompanionsLocalRules::EXPLORE_SPECIAL_REWARD_COUNT_V1,
            )
        }
        _ => CompanionsLocalRules::EXPLORE_PERFECT_REWARD_DEFAULT_V1,
    }
}

async fn handle_explore_start<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req = pb::ExploreReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(cfg) = ExploreCfg::load(ctx.catalog, req.is_activity, req.explore_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::EXPLORE_RSP,
            status,
            pb::ExploreRsp {
                status,
                is_activity: req.is_activity,
                explore: None,
            }
            .encode_to_vec(),
        ));
    };
    let now_ms = ctx.clock.unix_millis();
    let max_concurrent = ctx.catalog.explore_processing_max_count();
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::ExploreRsp, ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "explore_start",
            &payload,
        )
        .await?
        {
            return Ok(rsp);
        }
        match &cfg {
            ExploreCfg::Area(area) => {
                let (player_level, _) = tx.player_level_and_exp(ctx.player).await?;
                if player_level < area.need_player_level {
                    return Err(DomainError::NotEligible.into());
                }
                if area.need_item != 0 {
                    let req_count = i64::from(area.need_item_count.max(1));
                    if tx.stackable_balance(ctx.player, area.need_item).await? < req_count {
                        return Err(DomainError::NotEligible.into());
                    }
                }
            }
            ExploreCfg::Activity(act) => {
                let existing = tx
                    .load_explore_dispatch_tx(ctx.player, true, req.explore_id)
                    .await?;
                if act.max_times > 0 && existing.as_ref().is_some_and(|r| r.times >= act.max_times)
                {
                    return Err(DomainError::LimitReached.into());
                }
            }
        }
        let all = tx.list_explore_dispatches_tx(ctx.player).await?;
        if all.iter().any(|d| {
            d.is_activity == req.is_activity && d.explore_id == req.explore_id && d.start_time > 0
        }) {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let active_count = all.iter().filter(|d| d.start_time > 0).count();
        if active_count >= max_concurrent {
            return Err(DomainError::LimitReached.into());
        }
        let mut row = all
            .into_iter()
            .find(|d| d.is_activity == req.is_activity && d.explore_id == req.explore_id)
            .unwrap_or(ExploreDispatchRow {
                is_activity: req.is_activity,
                explore_id: req.explore_id,
                times: 0,
                start_time: 0,
                is_quick_finish: false,
                collect_items: Vec::new(),
                collect_reward: false,
            });
        row.start_time = now_ms;
        row.is_quick_finish = false;
        tx.save_explore_dispatch_tx(ctx.player, &row).await?;
        let rsp = pb::ExploreRsp {
            status: OK,
            is_activity: req.is_activity,
            explore: Some(explore_to_pb(&row)),
        };
        record(&mut tx, ctx.player, ctx.request_key, rsp).await
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(reply_bytes(cmd::EXPLORE_RSP, OK, rsp.encode_to_vec())),
        Err(err) => {
            let status =
                super::item_ops::map_limit_or_status(&err, pb::StatusCode::ExploreNumLimit);
            Ok(reply_bytes(
                cmd::EXPLORE_RSP,
                status,
                pb::ExploreRsp {
                    status,
                    is_activity: req.is_activity,
                    explore: None,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_explore_quick<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req = pb::ExploreQuickFinishReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(cfg) = ExploreCfg::load(ctx.catalog, req.is_activity, req.explore_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::EXPLORE_QUICK_FINISH_RSP,
            status,
            pb::ExploreQuickFinishRsp {
                status,
                is_activity: req.is_activity,
                explore: None,
            }
            .encode_to_vec(),
        ));
    };
    let (cost_id, cost_cnt) = cfg.quick_cost();
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<pb::ExploreQuickFinishRsp, ServiceError> = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "explore_quick_finish",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        let mut row = tx
            .load_explore_dispatch_tx(ctx.player, req.is_activity, req.explore_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.start_time == 0 || row.is_quick_finish {
            return Err(DomainError::NotEligible.into());
        }
        settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::ExploreQuickFinish {
                    is_activity: req.is_activity,
                    explore_id: req.explore_id,
                },
                trigger: CostTrigger::ExploreQuickFinish,
                delivery: Delivery::None,
                cost: (cost_id != 0 && cost_cnt != 0).then_some((cost_id, cost_cnt)),
            },
            &[],
            &mut debits,
        )
        .await?;
        row.is_quick_finish = true;
        tx.save_explore_dispatch_tx(ctx.player, &row).await?;
        let rsp = pb::ExploreQuickFinishRsp {
            status: OK,
            is_activity: req.is_activity,
            explore: Some(explore_to_pb(&row)),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => {
            let mut out = reply_bytes(cmd::EXPLORE_QUICK_FINISH_RSP, OK, rsp.encode_to_vec());
            debits.push_notice(&mut out, ctx.catalog);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::EXPLORE_QUICK_FINISH_RSP,
                status,
                pb::ExploreQuickFinishRsp {
                    status,
                    is_activity: req.is_activity,
                    explore: None,
                }
                .encode_to_vec(),
            ))
        }
    }
}

/// Lets a finished expedition find a rift. A player has one rift at a time; it stays open for
/// `Explore.explore_interval.retention_time`. Returns the found rift, or 0.
pub async fn discover_rift_tx(
    tx: &mut impl CompanionsRepository,
    catalog: &Catalog,
    player: PlayerId,
    difficulty: u32,
    now_ms: i64,
    chance_percent: u64,
    entropy: u64,
) -> Result<u32, StoreError> {
    if entropy % 100 >= chance_percent {
        return Ok(0);
    }
    let Some(rift) = catalog.explore_interval_config(rift_of_difficulty(difficulty)) else {
        return Ok(0);
    };
    let current = tx.load_interval_tx(player).await?;
    if current.is_start || current.can_open(now_ms) {
        return Ok(0);
    }
    let found = IntervalStateRow::found(rift.interval_id, now_ms, rift.retention_time_ms);
    tx.save_interval_tx(player, &found).await?;
    Ok(rift.interval_id)
}

async fn handle_explore_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req =
        pb::ExploreRewardReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(cfg) = ExploreCfg::load(ctx.catalog, req.is_activity, req.explore_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::EXPLORE_REWARD_RSP,
            status,
            pb::ExploreRewardRsp {
                status,
                is_activity: req.is_activity,
                explore_id: req.explore_id,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let need_time_ms = cfg.need_time_ms();
    let now_ms = ctx.clock.unix_millis();
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<
        (
            pb::ExploreRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "explore_reward", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp: pb::ExploreRewardRsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(ServiceError::Domain(DomainError::AlreadyClaimed))?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let mut row = tx
            .load_explore_dispatch_tx(ctx.player, req.is_activity, req.explore_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.start_time == 0
            || (!row.is_quick_finish && now_ms < row.start_time.saturating_add(need_time_ms))
        {
            return Err(DomainError::NotEligible.into());
        }
        let entropy = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        let items = explore_reward_pending(ctx.catalog, &cfg, entropy);
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::ExploreCollectReward {
                    is_activity: req.is_activity,
                    explore_id: req.explore_id,
                },
                trigger: CostTrigger::ExploreCollectReward,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &items,
            &mut debits,
        )
        .await?;
        for &item_id in cfg.item_ids() {
            if !row.collect_items.contains(&item_id) {
                row.collect_items.push(item_id);
            }
        }
        // An area without a catalog list counts as explored once anything was found there.
        if cfg.item_ids().is_empty() {
            for item in &items {
                if !row.collect_items.contains(&item.item_id) {
                    row.collect_items.push(item.item_id);
                }
            }
        }
        row.start_time = 0;
        row.is_quick_finish = false;
        row.times = row.times.saturating_add(1);
        tx.save_explore_dispatch_tx(ctx.player, &row).await?;
        let interval_id = match &cfg {
            ExploreCfg::Area(area) => {
                discover_rift_tx(
                    &mut tx,
                    ctx.catalog,
                    ctx.player,
                    area.difficulty,
                    now_ms,
                    RIFT_CHANCE_PERCENT,
                    getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?,
                )
                .await?
            }
            ExploreCfg::Activity(_) => 0,
        };
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::ExploreRewardRsp {
            status: OK,
            is_activity: req.is_activity,
            explore_id: req.explore_id,
            explore: Some(explore_to_pb(&row)),
            reward_item: grant.details.clone(),
            interval_id,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(cmd::EXPLORE_REWARD_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            if rsp.interval_id != 0 {
                // Makes an open expedition page ask for the rift; it reads nothing but the player.
                out.notices.push(OutboundCommand::message(
                    cmd::INTERVAL_CHANGE_NOTICE,
                    OK,
                    &pb::IntervalChangeNotice {
                        status: OK,
                        player_id: ctx.player.0,
                        interval_id: rsp.interval_id,
                        finish_time: 0,
                    },
                ));
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::EXPLORE_REWARD_RSP,
                status,
                pb::ExploreRewardRsp {
                    status,
                    is_activity: req.is_activity,
                    explore_id: req.explore_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_explore_cancel<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository,
{
    let req =
        pb::ExploreCancelReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::ExploreCancelRsp, ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "explore_cancel",
            &payload,
        )
        .await?
        {
            return Ok(rsp);
        }
        let mut row = tx
            .load_explore_dispatch_tx(ctx.player, req.is_activity, req.explore_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.start_time == 0 {
            return Err(DomainError::NotEligible.into());
        }
        row.start_time = 0;
        row.is_quick_finish = false;
        tx.save_explore_dispatch_tx(ctx.player, &row).await?;
        let rsp = pb::ExploreCancelRsp {
            status: OK,
            explore_id: req.explore_id,
            is_activity: req.is_activity,
            explore: Some(explore_to_pb(&row)),
        };
        record(&mut tx, ctx.player, ctx.request_key, rsp).await
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(reply_bytes(
            cmd::EXPLORE_CANCEL_RSP,
            OK,
            rsp.encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::EXPLORE_CANCEL_RSP,
                status,
                pb::ExploreCancelRsp {
                    status,
                    explore_id: req.explore_id,
                    is_activity: req.is_activity,
                    explore: None,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_explore_collect<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req = pb::ExploreCollectRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(cfg) = ExploreCfg::load(ctx.catalog, req.is_activity, req.explore_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::EXPLORE_COLLECT_REWARD_RSP,
            status,
            pb::ExploreCollectRewardRsp {
                status,
                is_activity: req.is_activity,
                explore_id: req.explore_id,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let (rew_id, rew_count) = explore_collect_reward_item(ctx.catalog, &cfg);
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<
        (
            pb::ExploreCollectRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "explore_collect_reward",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp: pb::ExploreCollectRewardRsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(ServiceError::Domain(DomainError::AlreadyClaimed))?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let mut row = tx
            .load_explore_dispatch_tx(ctx.player, req.is_activity, req.explore_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.collect_reward {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let collection_complete = if cfg.item_ids().is_empty() {
            !row.collect_items.is_empty()
        } else {
            cfg.item_ids()
                .iter()
                .all(|id| row.collect_items.contains(id))
        };
        if !collection_complete {
            return Err(DomainError::NotEligible.into());
        }
        row.collect_reward = true;
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::ExploreCollectReward {
                    is_activity: req.is_activity,
                    explore_id: req.explore_id,
                },
                trigger: CostTrigger::ExploreCollectReward,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &[PendingChestItem {
                item_id: rew_id,
                count: rew_count,
                gear: None,
            }],
            &mut debits,
        )
        .await?;
        tx.save_explore_dispatch_tx(ctx.player, &row).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::ExploreCollectRewardRsp {
            status: OK,
            is_activity: req.is_activity,
            explore_id: req.explore_id,
            explore: Some(explore_to_pb(&row)),
            reward_item: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(cmd::EXPLORE_COLLECT_REWARD_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::EXPLORE_COLLECT_REWARD_RSP,
                status,
                pb::ExploreCollectRewardRsp {
                    status,
                    is_activity: req.is_activity,
                    explore_id: req.explore_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_interval_start<S>(
    ctx: &CommandContext<'_, S>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let now_ms = ctx.clock.unix_millis();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::IntervalStartRsp, _), ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "interval_start", &[])
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, Default::default()));
        }
        let mut interval = tx.load_interval_tx(ctx.player).await?;
        if interval.is_start {
            return Err(DomainError::AlreadyClaimed.into());
        }
        if !interval.can_open(now_ms) {
            return Err(DomainError::NotEligible.into());
        }
        let cfg = ctx
            .catalog
            .explore_interval_config(interval.explore_id)
            .ok_or(DomainError::MissingConfig)?;
        let duration_ms = cfg.time_ms;
        let cost = (cfg.need_item_id != 0 && cfg.captain_count != 0)
            .then_some((cfg.need_item_id, cfg.captain_count));
        if cost.is_some() {
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::IntervalClaim {
                        interval_id: interval.interval_id,
                        explore_id: interval.explore_id,
                    },
                    trigger: CostTrigger::IntervalClaim,
                    delivery: Delivery::None,
                    cost,
                },
                &[],
                &mut debits,
            )
            .await?;
        }
        interval.start_time = now_ms;
        interval.end_time = now_ms.saturating_add(duration_ms);
        interval.is_start = true;
        tx.save_interval_tx(ctx.player, &interval).await?;
        let rsp = pb::IntervalStartRsp {
            status: OK,
            explore_id: interval.explore_id,
            finish_time: ctx.clock.client_deadline_ms(interval.end_time),
        };
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, Vec::new()).await?;
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, progress)) => {
            let mut out = reply_bytes(cmd::INTERVAL_START_RSP, OK, rsp.encode_to_vec());
            debits.push_notice(&mut out, ctx.catalog);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::INTERVAL_START_RSP,
                status,
                pb::IntervalStartRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

/// Explicitly rejects friend-hosted interval join in single-player local sessions (zero fake success stubs).
async fn handle_interval_join(frame: &InboundCommand<'_>) -> Result<HandlerOutput, ServiceError> {
    let req =
        pb::IntervalJoinReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    Ok(reply_bytes(
        cmd::INTERVAL_JOIN_RSP,
        FAIL,
        pb::IntervalJoinRsp {
            status: FAIL,
            friend_id: req.friend_id.to_string(),
            explore_id: 0,
            finish_time: 0,
        }
        .encode_to_vec(),
    ))
}

async fn handle_interval_quick<S>(
    ctx: &CommandContext<'_, S>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let now_ms = ctx.clock.unix_millis();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<pb::IntervalQuickRsp, ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "interval_quick", &[])
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        let mut interval = tx.load_interval_tx(ctx.player).await?;
        if !interval.is_start {
            return Err(DomainError::NotEligible.into());
        }
        let cfg = ctx.catalog.explore_interval_config(interval.explore_id);
        let cost = cfg
            .as_ref()
            .filter(|c| c.quick_need_item != 0 && c.quick_need_item_count != 0)
            .map(|c| (c.quick_need_item, c.quick_need_item_count))
            .or(Some((102, 10)));
        settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::IntervalClaim {
                    interval_id: interval.interval_id,
                    explore_id: interval.explore_id,
                },
                trigger: CostTrigger::IntervalClaim,
                delivery: Delivery::None,
                cost,
            },
            &[],
            &mut debits,
        )
        .await?;
        interval.end_time = now_ms;
        tx.save_interval_tx(ctx.player, &interval).await?;
        let rsp = pb::IntervalQuickRsp {
            status: OK,
            explore_id: interval.explore_id,
            finish_time: ctx.clock.client_deadline_ms(now_ms),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => {
            let mut out = reply_bytes(cmd::INTERVAL_QUICK_RSP, OK, rsp.encode_to_vec());
            debits.push_notice(&mut out, ctx.catalog);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::INTERVAL_QUICK_RSP,
                status,
                pb::IntervalQuickRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_interval_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req = pb::IntervalRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let now_ms = ctx.clock.unix_millis();
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<
        (
            pb::IntervalRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "interval_reward", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp: pb::IntervalRewardRsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(ServiceError::Domain(DomainError::AlreadyClaimed))?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let mut interval = tx.load_interval_tx(ctx.player).await?;
        if !interval.is_start || now_ms < interval.end_time {
            return Err(DomainError::NotEligible.into());
        }
        let interval_id = interval.interval_id;
        let explore_id = interval.explore_id;
        interval.is_start = false;
        interval.start_time = 0;
        interval.end_time = 0;
        tx.save_interval_tx(ctx.player, &interval).await?;
        let mut entropy = [0; 3];
        for value in &mut entropy {
            *value = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        }
        // Rifts 101, 102 and 103 are the low, middle and high tier.
        let tier = explore_id.saturating_sub(101) as usize;
        let rewards: Vec<_> = interval_rewards(tier, entropy)
            .into_iter()
            .filter(|&(item_id, _)| ctx.catalog.item_tag(item_id).is_some())
            .map(|(item_id, count)| PendingChestItem {
                item_id,
                count,
                gear: None,
            })
            .collect();
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::IntervalClaim {
                    interval_id,
                    explore_id,
                },
                trigger: CostTrigger::IntervalClaim,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &rewards,
            &mut debits,
        )
        .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::IntervalRewardRsp {
            status: OK,
            friend_id: req.friend_id,
            explore_id,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(cmd::INTERVAL_REWARD_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::INTERVAL_REWARD_RSP,
                status,
                pb::IntervalRewardRsp {
                    status,
                    friend_id: req.friend_id,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_pet_capture<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository,
{
    let req =
        pb::PetCaptureReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let template = match ctx.catalog.pet_template_by_monster(req.monster_id) {
        Some(t) => Some(t),
        None if !ctx.catalog.rows("Pet", "pet").is_empty() => {
            let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
            return Ok(reply_bytes(
                cmd::PET_CAPTURE_RSP,
                status,
                pb::PetCaptureRsp {
                    status,
                    success: false,
                    items: Vec::new(),
                }
                .encode_to_vec(),
            ));
        }
        None => None,
    };
    let pet_item_id = template
        .as_ref()
        .map_or(req.monster_id.max(1), |t| t.item_id);
    let now_secs = ctx.clock.unix_seconds();
    let nature_ids = ctx.catalog.pet_nature_ids();
    let completeness_ids = ctx.catalog.pet_completeness_ids();
    let seed = (ctx.player.0 as u64).wrapping_mul(6_364_136_223_846_793_005)
        ^ u64::from(req.monster_id)
        ^ (now_secs as u64);
    let nature_id = nature_ids[usize::try_from(seed % (nature_ids.len() as u64)).unwrap_or(0)];
    let integrity_id = completeness_ids
        [usize::try_from((seed >> 8) % (completeness_ids.len() as u64)).unwrap_or(0)];
    let integrity = match &template {
        Some(t) => vec![
            (pb::PetAttribute::Hp as i32, t.hp),
            (pb::PetAttribute::Pow as i32, t.pow),
            (pb::PetAttribute::Str as i32, t.str_val),
            (pb::PetAttribute::Int as i32, t.int_val),
            (pb::PetAttribute::Dex as i32, t.dex),
            (pb::PetAttribute::Luc as i32, t.luc),
        ],
        None => (0..6).map(|attr| (attr, 50)).collect(),
    };
    let now_ms = ctx.clock.unix_millis();
    let season = HostCivilTime::from_unix_millis(now_ms, HostCivilTime::CN_OFFSET_SECS).season_type;
    // The price is `None` for anything that is not a catcher, so nothing else can be spent here.
    let throw = ctx
        .catalog
        .catcher_cost(req.catcher_id)
        .zip(catch_chance_bps(req.catcher_id, req.hp, req.max_hp, season));
    let entropy = ctx
        .request_key
        .bytes()
        .fold(seed ^ now_ms as u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let (size, weight) = CompanionsLocalRules::PET_DEFAULT_SIZE_WEIGHT_V1;
    let bag_cap = u32::try_from(ctx.catalog.pet_bag_capacity()).unwrap_or(u32::MAX);
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::PetCaptureRsp, bool), ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "pet_capture",
            &payload,
        )
        .await?
        {
            return Ok((rsp, false));
        }
        if tx.pet_count_tx(ctx.player).await? >= bag_cap {
            return Err(DomainError::LimitReached.into());
        }
        let (cost, chance_bps) = throw.ok_or(DomainError::InvalidInput)?;
        debits
            .spend(&mut tx, ctx.player, req.catcher_id, cost.into())
            .await?;
        if lh_catalog::reward_entropy(entropy, 0) % 10_000 >= u64::from(chance_bps) {
            let missed = pb::PetCaptureRsp {
                status: OK,
                success: false,
                items: Vec::new(),
            };
            let rsp = record(&mut tx, ctx.player, ctx.request_key, missed).await?;
            return Ok((rsp, true));
        }
        let mut pet = PetRow {
            instance_id: 0,
            item_id: pet_item_id,
            name: String::new(),
            level: 1,
            nature_id,
            special_color: false,
            integrity_id,
            integrity,
            star: 1,
            catch_scene_id: ctx.room.scene_id,
            catch_area_id: req.catch_area_id,
            catch_time: now_secs,
            size,
            weight,
            badge_id: 0,
            badge_ids: Vec::new(),
            is_active: false,
        };
        pet.instance_id = tx.insert_pet_tx(ctx.player, &pet).await?;
        let item = pb::ItemDetail {
            main_item: Some(pb::ItemInfo {
                item_id: pet.item_id,
                item_tag: pb::EBagItemTag::Pet as i32,
                item: Some(pb::item_info::Item::Pet(pet_to_wire(&pet))),
                ..Default::default()
            }),
            ..Default::default()
        };
        let rsp = pb::PetCaptureRsp {
            status: OK,
            success: true,
            items: vec![item],
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, true))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, first_delivery)) => {
            let mut out = reply_bytes(cmd::PET_CAPTURE_RSP, OK, rsp.encode_to_vec());
            if first_delivery {
                let mut items = debits.details(ctx.catalog);
                items.extend(rsp.items);
                push_pack_notice(&mut out, items, false);
            }
            Ok(out)
        }
        Err(err) => {
            let status = super::item_ops::map_limit_or_status(&err, pb::StatusCode::PetGridFull);
            Ok(reply_bytes(
                cmd::PET_CAPTURE_RSP,
                status,
                pb::PetCaptureRsp {
                    status,
                    success: false,
                    items: Vec::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_pet_rename<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository,
{
    let req =
        pb::PetRenameReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let mut tx = ctx.store.begin().await?;
    let res: Result<String, ServiceError> = async {
        let name = validate_pet_name(&req.name)?;
        if !tx
            .rename_pet_tx(ctx.player, req.pet_instance_id, &name)
            .await?
        {
            return Err(DomainError::InvalidInput.into());
        }
        Ok(name)
    }
    .await;
    match finish(tx, res).await {
        Ok(name) => Ok(reply_bytes(
            cmd::PET_RENAME_RSP,
            OK,
            pb::PetRenameRsp {
                status: OK,
                pet_instance_id: req.pet_instance_id,
                name,
            }
            .encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::PET_RENAME_RSP,
                status,
                pb::PetRenameRsp {
                    status,
                    pet_instance_id: req.pet_instance_id,
                    name: String::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_pet_decompose<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository + ExplorationRepository,
{
    let req =
        pb::PetDecomposeReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    if req.pet_instance_ids.is_empty() {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::PET_DECOMPOSE_RSP,
            status,
            pb::PetDecomposeRsp {
                status,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::PetDecomposeRsp, GrantOutcome), ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "pet_decompose", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp: pb::PetDecomposeRsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(ServiceError::Domain(DomainError::AlreadyClaimed))?;
            return Ok((rsp, GrantOutcome::default()));
        }
        let removed_pets = tx.delete_pets_tx(ctx.player, &req.pet_instance_ids).await?;
        if removed_pets.len() != req.pet_instance_ids.len() {
            return Err(DomainError::InvalidInput.into());
        }
        let mut counts = BTreeMap::<u32, u32>::new();
        for (item_id, star) in removed_pets {
            let rew = ctx.catalog.pet_release_rewards_for_star(item_id, star);
            if rew.is_empty() {
                let (fb_id, fb_cnt) = CompanionsLocalRules::PET_RELEASE_REWARD_FALLBACK_V1;
                *counts.entry(fb_id).or_default() += fb_cnt;
            } else {
                for (rid, rcnt) in rew {
                    *counts.entry(rid).or_default() += rcnt;
                }
            }
        }
        let items: Vec<PendingChestItem> = counts
            .into_iter()
            .map(|(item_id, count)| PendingChestItem {
                item_id,
                count,
                gear: None,
            })
            .collect();
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::PetRelease {
                    count: u32::try_from(req.pet_instance_ids.len()).unwrap_or(0),
                },
                trigger: CostTrigger::PetRelease,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &items,
            &mut debits,
        )
        .await?;
        let rsp = pb::PetDecomposeRsp {
            status: OK,
            pet_instance_ids: req.pet_instance_ids.clone(),
            items: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant)) => {
            let mut out = reply_bytes(cmd::PET_DECOMPOSE_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::PET_DECOMPOSE_RSP,
                status,
                pb::PetDecomposeRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

pub fn pet_to_wire(p: &PetRow) -> pb::PetInstance {
    pb::PetInstance {
        item_id: p.item_id,
        instance_id: p.instance_id,
        name: p.name.clone(),
        level: p.level,
        nature_id: p.nature_id,
        special_color: p.special_color,
        integrity_id: p.integrity_id,
        integrity: p
            .integrity
            .iter()
            .map(|&(attr, value)| pb::PetIntegrityData { attr, value })
            .collect(),
        star: p.star,
        catch_scene_id: p.catch_scene_id,
        catch_area_id: p.catch_area_id,
        catch_time: p.catch_time,
        size: p.size,
        weight: p.weight,
        badge_id: p.badge_id,
        badge_ids: p.badge_ids.clone(),
    }
}

async fn handle_get_pets<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository,
{
    let req = pb::GetPetReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let (total_num, rows) = ctx
        .store
        .list_pets_range(ctx.player, req.start_index, req.end_index)
        .await?;
    let end_index = req
        .start_index
        .saturating_add(u32::try_from(rows.len()).unwrap_or(0));
    let rsp = pb::GetPetRsp {
        status: OK,
        pets: rows.iter().map(pet_to_wire).collect(),
        total_num,
        end_index,
    };
    Ok(reply_bytes(cmd::GET_PET_RSP, OK, rsp.encode_to_vec()))
}

async fn handle_change_pet<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + CompanionsReader,
    for<'a> S::Transaction<'a>: CompanionsRepository,
{
    let req =
        pb::ChangePetReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let mut tx = ctx.store.begin().await?;
    let res: Result<(), ServiceError> = async {
        if req.pet_instance_id == 0 {
            tx.clear_active_pet_tx(ctx.player).await?;
        } else if !tx
            .set_active_pet_tx(ctx.player, req.pet_instance_id)
            .await?
        {
            return Err(DomainError::InvalidInput.into());
        }
        Ok(())
    }
    .await;
    match finish(tx, res).await {
        Ok(()) => Ok(reply_bytes(
            cmd::CHANGE_PET_RSP,
            OK,
            pb::ChangePetRsp {
                status: OK,
                pet_instance_id: req.pet_instance_id,
            }
            .encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::CHANGE_PET_RSP,
                status,
                pb::ChangePetRsp {
                    status,
                    pet_instance_id: req.pet_instance_id,
                }
                .encode_to_vec(),
            ))
        }
    }
}
