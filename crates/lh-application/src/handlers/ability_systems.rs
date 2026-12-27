use crate::handlers::{
    exploration::{ExplorationRepository, PendingChestItem},
    item_ops::resolve_reward,
    progression::ProgressionRepository,
};
use crate::settlement::{SettlementReceiptRepository, replay, settle_in_tx};
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::item_ops::{
        BatchInventoryRepository, GrantOutcome, InventoryDebits, OK, grant_items, map_status,
        push_grant_notices,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, OutboundCommand, Repository,
        StoreError, SubsystemHandler, UnitOfWork,
    },
};
use lh_domain::{
    DomainError,
    ability::{
        validate_ability_next_level, validate_badge_box_activation, validate_bless_tree_unlock,
    },
    progress_fact::ProgressEvent,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

pub struct AbilitySystems;

#[derive(Clone, Debug, Default)]
pub struct BadgePageRow {
    pub page_id: u32,
    pub is_rewarded: bool,
    pub active_box_ids: Vec<u32>,
}

pub trait AbilitySystemsRepository:
    BatchInventoryRepository
    + crate::handlers::progression::ProgressionRepository
    + SettlementReceiptRepository
{
    fn ability_level(
        &mut self,
        player: PlayerId,
        ability_id: u32,
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn upsert_ability(
        &mut self,
        player: PlayerId,
        ability_id: u32,
        level: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_badge_page(
        &mut self,
        player: PlayerId,
        page_id: u32,
    ) -> impl Future<Output = Result<Option<BadgePageRow>, StoreError>> + Send;

    fn save_badge_page(
        &mut self,
        player: PlayerId,
        row: &BadgePageRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn claim_badge_achieve(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn is_achieve_finished(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn list_bless_nodes(
        &mut self,
        player: PlayerId,
        def_id: u32,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;

    fn list_all_bless_nodes(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeMap<u32, Vec<u32>>, StoreError>> + Send;

    fn insert_bless_node(
        &mut self,
        player: PlayerId,
        def_id: u32,
        tree_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn read_bless_tree_cutover_nodes(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<Vec<(u32, u32)>>, StoreError>> + Send;

    fn record_bless_tree_cutover(
        &mut self,
        player: PlayerId,
        source_rows: usize,
        applied: usize,
        already_equal: usize,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for AbilitySystems
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository
        + ExplorationRepository
        + ProgressionRepository
        + SettlementReceiptRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        cmd::ABILITY_BADGE_PAGE_REWARD_REQ,
        cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
        cmd::BLESS_TREE_REQ,
        cmd::BLESS_TREE_UNLOCK_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ => handle_ability_level_up(ctx, frame.payload).await,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ => {
                handle_badge_box_active(ctx, frame.payload).await
            }
            cmd::ABILITY_BADGE_PAGE_REWARD_REQ => {
                handle_badge_page_reward(ctx, frame.payload).await
            }
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ => {
                handle_badge_achieve_reward(ctx, frame.payload).await
            }
            cmd::BLESS_TREE_REQ => handle_bless_tree_read(ctx, frame.payload).await,
            cmd::BLESS_TREE_UNLOCK_REQ => handle_bless_tree_unlock(ctx, frame.payload).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

async fn handle_ability_level_up<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository
        + ExplorationRepository
        + ProgressionRepository
        + SettlementReceiptRepository,
{
    let req: pb::PlayerAbilityLevelUpReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        let cur = tx
            .ability_level(ctx.player, req.ability_id)
            .await?
            .unwrap_or(0);
        if tx
            .claim(ctx.player, ctx.request_key, "ability_level_up", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp: pb::PlayerAbilityLevelUpRsp =
                crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                    .await?
                    .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, false, crate::progress_engine::Delta::default()));
        }
        ctx.catalog
            .ability_row(req.ability_id)
            .ok_or(StoreError::MissingConfig)?;
        if let Some(need_item_id) = ctx.catalog.ability_need_item_id(req.ability_id)
            && tx.stackable_balance(ctx.player, need_item_id).await? <= 0
        {
            return Err(DomainError::NotEligible.into());
        }
        let next = cur.saturating_add(1);
        validate_ability_next_level(cur, next)?;
        let step = ctx
            .catalog
            .ability_level_entry(req.ability_id, next)
            .ok_or(DomainError::MaxLevelReached)?;
        let mut reward_items = Vec::new();
        if step.reward_item_id != 0 {
            if ctx.catalog.item_tag(step.reward_item_id).is_none()
                || (!ctx
                    .catalog
                    .rows("PlayerAbility", "player_ability")
                    .is_empty()
                    && ctx
                        .catalog
                        .player_ability_row(step.reward_item_id)
                        .is_none())
            {
                return Err(StoreError::MissingConfig.into());
            }
            // Client PlayerModel::UpdatePlayerAbility triggers on PackNotice (1400)
            // for AbilityItem (tag 23); skip granting a second copy if already owned.
            if tx
                .stackable_balance(ctx.player, step.reward_item_id)
                .await?
                <= 0
            {
                reward_items.push(PendingChestItem {
                    item_id: step.reward_item_id,
                    count: 1,
                    gear: None,
                });
            }
        }
        let cost = (step.cost_item_id != 0 && step.cost_count != 0)
            .then_some((step.cost_item_id, step.cost_count));
        let grant = crate::settlement::settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::AbilityLevelUp {
                    ability_id: req.ability_id,
                    level: next,
                },
                trigger: CostTrigger::AbilityLevelUp,
                delivery: if reward_items.is_empty() {
                    Delivery::None
                } else {
                    Delivery::Inventory
                },
                cost,
            },
            &reward_items,
            &mut debits,
        )
        .await?;
        tx.upsert_ability(ctx.player, req.ability_id, next).await?;
        let mut progress_events = vec![ProgressEvent::AbilityPromoted {
            ability_id: req.ability_id,
            level: next,
        }];
        if step.reward_item_id != 0 {
            progress_events.push(ProgressEvent::ItemReceived {
                item_id: step.reward_item_id,
                quantity: 1,
            });
        }
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, progress_events).await?;
        let mut items = debits.details(ctx.catalog);
        items.extend(grant.details.clone());
        let rsp = pb::PlayerAbilityLevelUpRsp {
            status: OK,
            ability: Some(pb::PlayerAbility {
                ability_id: req.ability_id,
                level: next,
            }),
            items,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), cur == 0, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, unlocked_now, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::PLAYER_ABILITY_LEVEL_UP_RSP,
                OK,
                &rsp,
            ));
            if unlocked_now {
                out.push_notice(
                    cmd::PLAYER_ABILITY_UNLOCK_NOTICE,
                    pb::PlayerAbilityUnlockNotice {
                        status: OK,
                        ability_id: req.ability_id,
                    }
                    .encode_to_vec(),
                );
            }
            if let Some(grant) = grant {
                debits.push_with_grants(&mut out, ctx.catalog, grant);
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::PLAYER_ABILITY_LEVEL_UP_RSP,
                code,
                &pb::PlayerAbilityLevelUpRsp {
                    status: code,
                    ability: None,
                    items: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_badge_box_active<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository + ProgressionRepository,
{
    let req: pb::AbilityBadgePageBoxActiveReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "badge_box_active", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            if let Some(rsp) =
                replay::<pb::AbilityBadgePageBoxActiveRsp>(&mut tx, ctx.player, ctx.request_key)
                    .await?
            {
                return Ok((
                    rsp,
                    GrantOutcome::default(),
                    crate::progress_engine::Delta::default(),
                ));
            }
            return Ok((
                pb::AbilityBadgePageBoxActiveRsp {
                    status: OK,
                    page: req.page,
                    box_id: req.box_id,
                    items: Vec::new(),
                },
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
            ));
        }
        let tpl = ctx
            .catalog
            .moonstone_box_entry(req.page, req.box_id)
            .ok_or(StoreError::MissingConfig)?;
        let mut page = tx
            .load_badge_page(ctx.player, req.page)
            .await?
            .unwrap_or(BadgePageRow {
                page_id: req.page,
                is_rewarded: false,
                active_box_ids: Vec::new(),
            });
        let active_set: BTreeSet<u32> = page.active_box_ids.iter().copied().collect();
        validate_badge_box_activation(req.box_id, &active_set, &tpl.relate_box_ids)?;
        for aid in tpl.unlock_achieves {
            if !tx.is_achieve_finished(ctx.player, aid).await? {
                return Err(DomainError::NotEligible.into());
            }
        }
        let rewards = if tpl.icon_id != 0 {
            let Some(rewards) =
                ctx.catalog
                    .star_node_rewards(req.page, req.box_id)
                    .filter(|items| {
                        items
                            .iter()
                            .all(|&(id, _)| ctx.catalog.item_is_released(id))
                    })
            else {
                tracing::warn!(
                    player_id = ctx.player.0,
                    page = req.page,
                    box_id = req.box_id,
                    icon_id = tpl.icon_id,
                    "star tree node promises an item the catalog lacks; stopping before debit"
                );
                return Err(StoreError::MissingConfig.into());
            };
            rewards
        } else {
            Vec::new()
        };
        if tpl.cost_item_id != 0 && tpl.cost_count != 0 {
            debits
                .spend(
                    &mut tx,
                    ctx.player,
                    tpl.cost_item_id,
                    i64::from(tpl.cost_count),
                )
                .await?;
        }
        page.active_box_ids.push(req.box_id);
        tx.save_badge_page(ctx.player, &page).await?;
        let grant = if rewards.is_empty() {
            GrantOutcome::default()
        } else {
            grant_items(&mut tx, ctx.catalog, ctx.player, &rewards).await?
        };
        let mut events = vec![ProgressEvent::StarSymbolUnlocked];
        events.extend(
            rewards
                .iter()
                .filter(|&&(item_id, count)| item_id != 0 && count != 0)
                .map(|&(item_id, quantity)| ProgressEvent::ItemReceived { item_id, quantity }),
        );
        if let Some((new_lv, _)) = grant.player_level_exp {
            events.push(ProgressEvent::PlayerLevelReached { level: new_lv });
        }
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::AbilityBadgePageBoxActiveRsp {
            status: OK,
            page: req.page,
            box_id: req.box_id,
            items: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
                OK,
                &rsp,
            ));
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
                code,
                &pb::AbilityBadgePageBoxActiveRsp {
                    status: code,
                    page: req.page,
                    box_id: req.box_id,
                    items: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_badge_page_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository,
{
    let req: pb::AbilityBadgePageRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "badge_page_reward", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((GrantOutcome::default(), Default::default()));
        }
        ctx.catalog
            .moonstone_area_for_page(req.page)
            .ok_or(StoreError::MissingConfig)?;
        let mut page = tx
            .load_badge_page(ctx.player, req.page)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if page.active_box_ids.is_empty() {
            return Err(DomainError::NotEligible.into());
        }
        if page.is_rewarded {
            return Err(DomainError::AlreadyClaimed.into());
        }
        page.is_rewarded = true;
        tx.save_badge_page(ctx.player, &page).await?;
        let Some(reward_id) = ctx
            .catalog
            .global_config_u32("MoonStone_ChangeReward")
            .filter(|&r| r != 0)
        else {
            return Ok((GrantOutcome::default(), Default::default()));
        };
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let Some(items) =
            resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv).await?
        else {
            return Ok((
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
            ));
        };
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress = if events.is_empty() {
            Default::default()
        } else {
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
        };
        Ok((grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::ABILITY_BADGE_PAGE_REWARD_RSP,
                OK,
                &pb::AbilityBadgePageRewardRsp {
                    status: OK,
                    page: req.page,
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
                cmd::ABILITY_BADGE_PAGE_REWARD_RSP,
                code,
                &pb::AbilityBadgePageRewardRsp {
                    status: code,
                    page: req.page,
                    items: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_badge_achieve_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository + ProgressionRepository,
{
    let req: pb::AbilityBadgeAchieveRewardReq = decode(raw)?;
    if req.achieve_ids.is_empty() {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
            pb::StatusCode::BadReq as i32,
            &pb::AbilityBadgeAchieveRewardRsp {
                status: pb::StatusCode::BadReq as i32,
                ..Default::default()
            },
        )));
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "badge_achieve_reward",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((
                req.achieve_ids.clone(),
                GrantOutcome::default(),
                Default::default(),
            ));
        }
        let mut claimed = Vec::new();
        let mut saw_already_claimed = false;
        let mut ineligible = false;
        for &aid in &req.achieve_ids {
            if !ctx.catalog.moonstone_achieve_exists(aid) {
                return Err(StoreError::MissingConfig.into());
            }
            let goal = u64::from(ctx.catalog.achieve_count_param(aid));
            let ach_row = tx.get_achieve(ctx.player, aid).await?;
            let finished = ach_row
                .as_ref()
                .is_some_and(|r| r.finished || r.count >= goal)
                || tx.is_achieve_finished(ctx.player, aid).await?;
            if !finished {
                ineligible = true;
                continue;
            }
            if ach_row.as_ref().is_some_and(|r| r.rewarded)
                || !tx.claim_badge_achieve(ctx.player, aid).await?
            {
                saw_already_claimed = true;
                continue;
            }
            tx.mark_achieve_rewarded(ctx.player, aid).await?;
            claimed.push(aid);
        }
        if claimed.is_empty() {
            if ineligible && !saw_already_claimed {
                return Err(DomainError::NotEligible.into());
            }
            return Err(DomainError::AlreadyClaimed.into());
        }
        let mut grant = GrantOutcome::default();
        if let Some(reward_id) = ctx
            .catalog
            .global_config_u32("MoonStone_ChangeReward")
            .filter(|&r| r != 0)
        {
            let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
            if let Some(items) =
                resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv).await?
            {
                grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
            }
        }
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress = if events.is_empty() {
            Default::default()
        } else {
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
        };
        Ok((claimed, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((achieve_ids, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
                OK,
                &pb::AbilityBadgeAchieveRewardRsp {
                    status: OK,
                    achieve_ids,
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
                cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
                code,
                &pb::AbilityBadgeAchieveRewardRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn ensure_bless_tree_cutover_tx<T: AbilitySystemsRepository>(
    tx: &mut T,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<(), ServiceError> {
    let Some(legacy_nodes) = tx.read_bless_tree_cutover_nodes(player).await? else {
        return Ok(());
    };
    if legacy_nodes.is_empty() {
        return Ok(());
    }
    let mut applied = 0usize;
    let mut already_equal = 0usize;
    for (def_id, level) in &legacy_nodes {
        for tree_id in catalog.bless_tree_root_chain(*def_id, *level) {
            if tx.insert_bless_node(player, *def_id, tree_id).await? {
                applied += 1;
            } else {
                already_equal += 1;
            }
        }
    }
    tx.record_bless_tree_cutover(player, legacy_nodes.len(), applied, already_equal)
        .await?;
    Ok(())
}

pub async fn ensure_bless_tree_cutover<S>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository,
{
    let mut tx = store.begin().await?;
    let res = ensure_bless_tree_cutover_tx(&mut tx, catalog, player).await;
    finish(tx, res).await
}

pub async fn build_bless_tree_boot_notice<S>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    client_secs: i64,
) -> Result<Option<pb::BlessTreeNotice>, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository,
{
    if catalog.rows("BlessingTree", "blessing_tree").is_empty() {
        return Ok(None);
    }
    ensure_bless_tree_cutover(store, catalog, player).await?;
    let mut tx = store.begin().await?;
    let saved = tx.list_all_bless_nodes(player).await;
    tx.rollback().await.ok();
    let saved = saved?;
    let mut tress = BTreeMap::new();
    for def_id in catalog.open_bless_tree_ids(client_secs) {
        tress.insert(
            def_id,
            pb::PlayerBlessTreeInfo {
                tree_ids: saved.get(&def_id).cloned().unwrap_or_default(),
            },
        );
    }
    for (def_id, tree_ids) in saved {
        if !tree_ids.is_empty() {
            tress
                .entry(def_id)
                .or_insert(pb::PlayerBlessTreeInfo { tree_ids });
        }
    }
    Ok((!tress.is_empty()).then_some(pb::BlessTreeNotice { status: OK, tress }))
}

async fn handle_bless_tree_read<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository,
{
    let req: pb::BlessTreeReq = decode(raw)?;
    ensure_bless_tree_cutover(ctx.store, ctx.catalog, ctx.player).await?;
    let mut tx = ctx.store.begin().await?;
    let res = async {
        ctx.catalog
            .blessing_tree_row(req.def_id)
            .ok_or(StoreError::MissingConfig)?;
        tx.list_bless_nodes(ctx.player, req.def_id)
            .await
            .map_err(Into::into)
    }
    .await;
    match finish(tx, res).await {
        Ok(tree_ids) => Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::BLESS_TREE_RSP,
            OK,
            &pb::BlessTreeRsp {
                status: OK,
                def_id: req.def_id,
                tress: Some(pb::PlayerBlessTreeInfo { tree_ids }),
            },
        ))),
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::BLESS_TREE_RSP,
                code,
                &pb::BlessTreeRsp {
                    status: code,
                    def_id: req.def_id,
                    tress: None,
                },
            )))
        }
    }
}

async fn handle_bless_tree_unlock<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: AbilitySystemsRepository + ExplorationRepository,
{
    let req: pb::BlessTreeUnlockReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let client_secs = ctx.clock.client_millis().div_euclid(1_000);
    ensure_bless_tree_cutover(ctx.store, ctx.catalog, ctx.player).await?;
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "bless_tree_unlock", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = if let Some(cached) =
                replay::<pb::BlessTreeUnlockRsp>(&mut tx, ctx.player, ctx.request_key).await?
            {
                cached
            } else {
                pb::BlessTreeUnlockRsp {
                    status: OK,
                    def_id: req.def_id,
                    tree_id: req.tree_id,
                    rewards: Vec::new(),
                }
            };
            let tree_ids = tx.list_bless_nodes(ctx.player, req.def_id).await?;
            return Ok((rsp, tree_ids, GrantOutcome::default(), Default::default()));
        }
        ctx.catalog
            .blessing_tree_row(req.def_id)
            .ok_or(StoreError::MissingConfig)?;
        if !ctx.catalog.bless_tree_window_open(req.def_id, client_secs) {
            return Err(DomainError::NotEligible.into());
        }
        let node = ctx
            .catalog
            .blessing_tree_node(req.def_id, req.tree_id)
            .ok_or(StoreError::MissingConfig)?;
        let existing: BTreeSet<u32> = tx
            .list_bless_nodes(ctx.player, req.def_id)
            .await?
            .into_iter()
            .collect();
        validate_bless_tree_unlock(req.tree_id, &existing, node.relate_box_id)?;
        let items = if node.reward_item_id != 0 && node.reward_item_count != 0 {
            vec![PendingChestItem {
                item_id: node.reward_item_id,
                count: node.reward_item_count,
                gear: None,
            }]
        } else {
            Vec::new()
        };
        let cost = (node.cost_item_id != 0 && node.cost_count != 0)
            .then_some((node.cost_item_id, node.cost_count));
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::BlessTreeUnlock {
                    def_id: req.def_id,
                    tree_id: req.tree_id,
                },
                trigger: CostTrigger::BlessTreeUnlock,
                delivery: if items.is_empty() {
                    Delivery::None
                } else {
                    Delivery::Inventory
                },
                cost,
            },
            &items,
            &mut debits,
        )
        .await?;
        if !tx
            .insert_bless_node(ctx.player, req.def_id, req.tree_id)
            .await?
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress = if events.is_empty() {
            Default::default()
        } else {
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
        };
        let rsp = pb::BlessTreeUnlockRsp {
            status: OK,
            def_id: req.def_id,
            tree_id: req.tree_id,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        let tree_ids = tx.list_bless_nodes(ctx.player, req.def_id).await?;
        Ok((rsp, tree_ids, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, tree_ids, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::BLESS_TREE_UNLOCK_RSP,
                OK,
                &rsp,
            ));
            let mut tress = BTreeMap::new();
            tress.insert(req.def_id, pb::PlayerBlessTreeInfo { tree_ids });
            out.push_notice(
                cmd::BLESS_TREE_NOTICE,
                pb::BlessTreeNotice { status: OK, tress }.encode_to_vec(),
            );
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::BLESS_TREE_UNLOCK_RSP,
                code,
                &pb::BlessTreeUnlockRsp {
                    status: code,
                    def_id: req.def_id,
                    tree_id: req.tree_id,
                    rewards: Vec::new(),
                },
            ));
            if matches!(e, ServiceError::Domain(DomainError::AlreadyClaimed))
                && let Ok(mut rtx) = ctx.store.begin().await
            {
                let tree_ids = rtx
                    .list_bless_nodes(ctx.player, req.def_id)
                    .await
                    .unwrap_or_default();
                rtx.rollback().await.ok();
                let mut tress = BTreeMap::new();
                tress.insert(req.def_id, pb::PlayerBlessTreeInfo { tree_ids });
                out.push_notice(
                    cmd::BLESS_TREE_NOTICE,
                    pb::BlessTreeNotice { status: OK, tress }.encode_to_vec(),
                );
            }
            Ok(out)
        }
    }
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}
