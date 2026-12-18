//! Dungeon rewards are authorized by the active, completed run.
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        exploration::{
            ExplorationRepository, PendingChestItem, TreasureBoxRow, build_pending_chest_items,
            pending_item_to_detail,
        },
        item_ops::{InventoryDebits, OK, map_status},
    },
    ports::{CommandContext, HandlerOutput, OutboundCommand, Repository, StoreError, UnitOfWork},
    settlement::{
        LocalRules, SettlementReceiptRepository, replay_run, settle_in_tx, training_plan,
    },
};
use lh_catalog::{ConsumptionTrigger, DungeonCostRule};
use lh_domain::{
    DomainError,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::{commands as cmd, pb};
use lh_types::PlayerId;
use prost::Message;

pub struct ChestRun {
    pub dungeon_id: u32,
    pub run_id: String,
    pub cleared: bool,
    pub fee_paid: bool,
    pub reward_rate: u32,
    pub dungeon_finish_granted_pool: Option<u32>,
}

struct Chest {
    run: ChestRun,
    index: u32,
    box_id: u32,
    reward_type: u32,
    cost: DungeonCostRule,
    training: bool,
}

impl Chest {
    fn charges_fee(&self) -> bool {
        !self.run.fee_paid
            && match self.cost.trigger {
                ConsumptionTrigger::FirstPickup => true,
                ConsumptionTrigger::SpecifiedTreasure {
                    box_index, box_id, ..
                } => box_index == self.index && box_id == self.box_id,
                _ => false,
            }
    }
}

async fn resolve<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    tx: &mut impl ExplorationRepository,
    kind: i32,
    index: u32,
) -> Result<Chest, ServiceError> {
    if kind != pb::TreasureBoxType::Static as i32 {
        return Err(StoreError::MissingConfig.into());
    }
    let run = tx
        .active_chest_run(ctx.player)
        .await?
        .ok_or(DomainError::NotEligible)?;
    let placements = ctx
        .catalog
        .dungeon_treasure_boxes(run.dungeon_id)
        .ok_or(StoreError::MissingConfig)?;
    let (index, box_id) = placements
        .iter()
        .copied()
        .find(|&(i, _)| i == index)
        .or_else(|| placements.iter().copied().find(|&(_, id)| id == index))
        .ok_or(StoreError::MissingConfig)?;
    let box_row = ctx
        .catalog
        .treasure_box_row(box_id)
        .ok_or(StoreError::MissingConfig)?;
    let cost = ctx.catalog.dungeon_cost_rule(run.dungeon_id)?;
    let training = ctx
        .catalog
        .dungeon_row(run.dungeon_id)
        .is_some_and(|r| r["new_mission_type"] == 7);
    let reward_type = box_row["new_treasure_box_reward_type"]
        .as_u64()
        .unwrap_or(0) as u32;
    let chest = Chest {
        run,
        index,
        box_id,
        reward_type,
        cost,
        training,
    };
    // Side exploration / secret chests (Normal=1 or DungeonSpecial=4 with no stamina fee)
    // can be opened before the final boss clear trigger fires.
    let triggers_fee = match chest.cost.trigger {
        ConsumptionTrigger::FirstPickup => true,
        ConsumptionTrigger::SpecifiedTreasure {
            box_index, box_id, ..
        } => box_index == chest.index && box_id == chest.box_id,
        _ => false,
    };
    let is_preclear_side_chest = matches!(reward_type, 1 | 4) && !triggers_fee;
    if !is_preclear_side_chest && !chest.run.cleared {
        tracing::warn!(
            player_id = ctx.player.0,
            dungeon_id = chest.run.dungeon_id,
            run_id = %chest.run.run_id,
            box_index = chest.index,
            box_id = chest.box_id,
            reward_type,
            reason = "chest requires dungeon clear before opening",
            "dungeon chest resolve rejected"
        );
        return Err(DomainError::NotEligible.into());
    }
    Ok(chest)
}

pub(crate) fn session_key(key: &str) -> Result<&str, StoreError> {
    key.rsplit_once('-')
        .map(|(namespace, _)| namespace)
        .ok_or(StoreError::InvalidSceneRequest)
}

async fn current_box(
    tx: &mut impl ExplorationRepository,
    player: PlayerId,
    chest: &Chest,
) -> Result<Option<TreasureBoxRow>, StoreError> {
    Ok(tx
        .load_treasure_box(player, chest.run.dungeon_id, 1, 0, chest.index)
        .await?
        .filter(|row| row.run_id.as_deref() == Some(&chest.run.run_id)))
}

fn merge_scaled_pending_items(
    catalog: &lh_catalog::Catalog,
    rolled_all: Vec<PendingChestItem>,
    rate: u32,
) -> Vec<PendingChestItem> {
    if rate <= 1 {
        return rolled_all;
    }
    let mut merged: Vec<PendingChestItem> = Vec::with_capacity(rolled_all.len());
    for item in rolled_all {
        if item.gear.is_none()
            && !matches!(catalog.item_tag(item.item_id), Some(2 | 3))
            && let Some(existing) = merged
                .iter_mut()
                .find(|m| m.gear.is_none() && m.item_id == item.item_id)
        {
            existing.count = existing.count.saturating_add(item.count);
        } else {
            merged.push(item);
        }
    }
    merged
}

async fn roll<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    tx: &mut impl ExplorationRepository,
    chest: &Chest,
) -> Result<Vec<PendingChestItem>, ServiceError> {
    let id = chest.run.dungeon_id;
    let seed = getrandom::u64().map_err(|e| StoreError::Backend(Box::new(e)))?;
    let rate = if chest.charges_fee() {
        chest.run.reward_rate.clamp(1, 3)
    } else {
        1
    };
    if chest.training {
        let rule = ctx.catalog.dungeon_reward_rule(id)?;
        let mut rolled_all = Vec::new();
        for roll_idx in 0..rate {
            let roll_seed =
                seed.wrapping_add((roll_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            rolled_all.extend(LocalRules::TrainingRewardV1.resolve(
                ctx.catalog,
                &rule,
                roll_seed,
            )?);
        }
        return Ok(merge_scaled_pending_items(ctx.catalog, rolled_all, rate));
    }
    if ctx.catalog.hidden_chest(chest.box_id)
        && !matches!(
            chest.cost.trigger,
            ConsumptionTrigger::SpecifiedTreasure { .. }
        )
    {
        let items = if let Some(pool) = ctx.catalog.treasure_box_explicit_pool(chest.box_id)
            && chest.run.dungeon_finish_granted_pool != Some(pool)
        {
            let (level, _) = tx.player_level_and_exp(ctx.player).await?;
            crate::handlers::item_ops::resolve_reward(tx, ctx.catalog, ctx.player, pool, level)
                .await?
                .filter(|items| items.len() == 1)
                .ok_or(StoreError::MissingConfig)?
        } else {
            LocalRules::hidden_chest_v1(tx, ctx.catalog, ctx.player, chest.box_id, seed).await?
        };
        let gear_level = ctx
            .catalog
            .dungeon_row(id)
            .and_then(|row| row["monster_lv"].as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(1);
        return Ok(build_pending_chest_items(ctx.catalog, &items, gear_level, gear_level, seed)?.0);
    }
    let (level, _) = tx.player_level_and_exp(ctx.player).await?;
    let mut rolled_all = Vec::new();
    for roll_idx in 0..rate {
        let roll_seed = seed.wrapping_add((roll_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (items, gear_level) = match chest.cost.trigger {
            ConsumptionTrigger::SpecifiedTreasure {
                box_index, box_id, ..
            } if (box_index, box_id) == (chest.index, chest.box_id) => {
                let rule = ctx.catalog.dungeon_reward_rule(id)?;
                if matches!(
                    rule.reward,
                    lh_catalog::RewardSpec::Pool(pool_id)
                        if chest.run.dungeon_finish_granted_pool == Some(pool_id)
                ) {
                    return Err(DomainError::AlreadyClaimed.into());
                }
                (
                    ctx.catalog.verified_dungeon_pool(&rule, level)?,
                    rule.monster_level,
                )
            }
            ConsumptionTrigger::Success
                if chest.run.dungeon_finish_granted_pool.is_some()
                    && matches!(chest.reward_type, 2 | 3) =>
            {
                return Err(DomainError::AlreadyClaimed.into());
            }
            _ => {
                if let Some(pool) = ctx.catalog.treasure_box_explicit_pool(chest.box_id) {
                    if chest.run.dungeon_finish_granted_pool == Some(pool) {
                        if matches!(chest.reward_type, 2 | 3) {
                            return Err(DomainError::AlreadyClaimed.into());
                        }
                        let world = tx.player_world_level(ctx.player).await?;
                        let unlocked = tx.load_unlocked_item_ids(ctx.player).await?;
                        ctx.catalog.dungeon_side_chest_loot_v1(
                            id,
                            chest.box_id,
                            chest.reward_type,
                            world,
                            roll_seed,
                            &unlocked,
                        )
                    } else {
                        let monster_lv = ctx
                            .catalog
                            .dungeon_row(id)
                            .and_then(|r| r["monster_lv"].as_u64())
                            .and_then(|n| u32::try_from(n).ok())
                            .unwrap_or(1)
                            .max(1);
                        let items = ctx
                            .catalog
                            .reward_items(pool, level)
                            .filter(|items| !items.is_empty())
                            .ok_or(StoreError::MissingConfig)?;
                        (items, monster_lv)
                    }
                } else {
                    let world = tx.player_world_level(ctx.player).await?;
                    let unlocked = tx.load_unlocked_item_ids(ctx.player).await?;
                    ctx.catalog.dungeon_side_chest_loot_v1(
                        id,
                        chest.box_id,
                        chest.reward_type,
                        world,
                        roll_seed,
                        &unlocked,
                    )
                }
            }
        };
        if items.is_empty()
            || items
                .iter()
                .any(|&(id, n)| n == 0 || ctx.catalog.item_tag(id).is_none())
        {
            return Err(StoreError::MissingConfig.into());
        }
        rolled_all.extend(
            build_pending_chest_items(ctx.catalog, &items, gear_level, gear_level, roll_seed)?.0,
        );
    }
    Ok(merge_scaled_pending_items(ctx.catalog, rolled_all, rate))
}

pub(crate) async fn open<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    req: pb::TreasureBoxOpenReq,
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let chest = resolve(ctx, &mut tx, req.box_type, req.treasure_box_index).await?;
        let run = &chest.run.run_id;
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "treasure_box_open",
                &req.encode_to_vec(),
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((
                replay_run(&mut tx, ctx.player, ctx.request_key, run).await?,
                Default::default(),
            ));
        }
        let mut progress = crate::progress_engine::Delta::default();
        let row = if let Some(row) = current_box(&mut tx, ctx.player, &chest).await? {
            if row.pending_items.is_empty() {
                return Err(DomainError::AlreadyClaimed.into());
            }
            row
        } else {
            let row = TreasureBoxRow {
                dynamic: None,
                run_id: Some(run.clone()),
                scope_id: chest.run.dungeon_id,
                loc_type: 1,
                box_type: 0,
                box_index: chest.index,
                opened: true,
                pending_items: roll(ctx, &mut tx, &chest).await?,
                ..Default::default()
            };
            tx.upsert_treasure_box(ctx.player, &row).await?;
            if chest.reward_type == 4 {
                tx.mark_dungeon_secret_box_opened(ctx.player, chest.run.dungeon_id)
                    .await?;
            }
            progress = crate::progress_engine::consume(
                &mut tx,
                ctx,
                &format!("chest_open:{run}:{}", chest.index),
                vec![
                    lh_domain::progress_fact::ProgressEvent::DungeonChestOpened {
                        dungeon_id: chest.run.dungeon_id,
                        reward_type: chest.reward_type,
                    },
                ],
            )
            .await?;
            row
        };
        tx.remember_chest_view(
            ctx.player,
            session_key(ctx.request_key)?,
            run,
            chest.index,
            row.pending_items.len() as u32,
        )
        .await?;
        let response = pb::TreasureBoxOpenRsp {
            status: OK,
            next_refresh_time: 0,
            items: row
                .pending_items
                .iter()
                .map(|i| pending_item_to_detail(ctx.catalog, i))
                .collect(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(run),
            response.encode_to_vec(),
        )
        .await?;
        Ok((response, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_OPEN_RSP,
                OK,
                &response,
            ));
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            tracing::warn!(
                player_id = ctx.player.0,
                box_type = req.box_type,
                box_index = req.treasure_box_index,
                reason = %e,
                "treasure_box_open rejected"
            );
            let status = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_OPEN_RSP,
                status,
                &pb::TreasureBoxOpenRsp {
                    status,
                    ..Default::default()
                },
            )))
        }
    }
}

pub(crate) async fn pickup<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    req: pb::TreasureBoxPickupReq,
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        let chest = resolve(ctx, &mut tx, req.box_type, req.box_index).await?;
        let run = &chest.run.run_id;
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "treasure_box_pickup",
                &req.encode_to_vec(),
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((
                replay_run(&mut tx, ctx.player, ctx.request_key, run).await?,
                Default::default(),
            ));
        }
        let mut row = current_box(&mut tx, ctx.player, &chest)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.pending_items.is_empty() {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let ns = session_key(ctx.request_key)?;
        if tx
            .chest_view_count(ctx.player, ns, run, chest.index)
            .await?
            != Some(row.pending_items.len() as u32)
        {
            return Err(DomainError::NotEligible.into());
        }
        let selected = if req.pick_index == -1 {
            std::mem::take(&mut row.pending_items)
        } else {
            tracing::info!(
                msg_id = 1747,
                loc_type = req.loc_type,
                box_type = req.box_type,
                pick_index = req.pick_index,
                pending_len = row.pending_items.len(),
                "treasure_box_pickup_single"
            );
            let i = usize::try_from(req.pick_index).map_err(|_| DomainError::InvalidInput)?;
            if i >= row.pending_items.len() {
                return Err(DomainError::NotEligible.into());
            }
            vec![row.pending_items.remove(i)]
        };
        let charge = chest.charges_fee();
        let scaled_cost = if charge {
            crate::settlement::scale_cost(chest.cost.cost, chest.run.reward_rate)
        } else {
            None
        };
        let plan = if chest.training {
            let rule = ctx.catalog.dungeon_reward_rule(chest.run.dungeon_id)?;
            training_plan(
                &rule,
                CostTrigger::ChestPickup,
                !charge,
                chest.run.reward_rate,
            )
        } else {
            SettlementPlan {
                source: RewardSource::DungeonChest {
                    dungeon_id: chest.run.dungeon_id,
                },
                trigger: CostTrigger::ChestPickup,
                delivery: Delivery::BattleBag,
                cost: scaled_cost,
            }
        };
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            plan,
            &selected,
            &mut debits,
        )
        .await?;
        if charge {
            tx.mark_chest_fee_paid(ctx.player, run).await?;
        }
        tx.upsert_treasure_box(ctx.player, &row).await?;
        tx.remember_chest_view(
            ctx.player,
            ns,
            run,
            chest.index,
            row.pending_items.len() as u32,
        )
        .await?;
        let response = pb::TreasureBoxPickupRsp {
            status: OK,
            items: grant.details.clone(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(run),
            response.encode_to_vec(),
        )
        .await?;
        Ok((response, grant))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, grant)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_PICKUP_RSP,
                OK,
                &response,
            ));
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            Ok(out)
        }
        Err(e) => {
            tracing::warn!(
                player_id = ctx.player.0,
                box_type = req.box_type,
                box_index = req.box_index,
                pick_index = req.pick_index,
                reason = %e,
                "treasure_box_pickup rejected"
            );
            let status = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_PICKUP_RSP,
                status,
                &pb::TreasureBoxPickupRsp {
                    status,
                    items: vec![],
                },
            )))
        }
    }
}
