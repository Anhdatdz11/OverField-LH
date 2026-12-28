use crate::{
    MutationEffect, ServiceError,
    boot::SUPPLY_TOKEN,
    finish,
    handlers::exploration::{ExplorationRepository, PendingChestItem},
    handlers::item_ops::{
        BAD_REQ, BatchInventoryRepository, FAIL, GrantOutcome, ITEM_ENERGY, ITEM_GAME_COIN,
        ITEM_STARSTONE, ITEM_VITALITY, InventoryDebits, NewGear, OK,
        build_scaled_gear_with_profile, gear_to_item_detail, gear_to_item_info, grant_gear,
        grant_items, map_status, push_grant_notices, push_pack_notice, resolve_reward,
        stack_detail, stack_tag,
    },
    handlers::progression::ProgressionRepository,
    ports::{
        CommandContext, HandlerOutput, InboundCommand, OutboundCommand, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, record, recorded, replay, replay_run, settle_in_tx},
    state::Gear,
};
use lh_domain::{
    DomainError,
    economy::{
        cn_day_number, cn_day_start, next_supply_deadline, parse_buy_tier, parse_currency_pair,
        shop_reset_after,
    },
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde_json::{Value, json};
use std::{collections::BTreeSet, future::Future};

pub struct EconomyAndInventory;

async fn store_temp_pack_in_tx(
    tx: &mut (impl ExplorationRepository + EconomyRepository),
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<GrantOutcome, ServiceError> {
    let entries = EconomyRepository::list_temp_pack(tx, player).await?;
    if entries.is_empty() {
        return Ok(GrantOutcome::default());
    }
    let mut combined = GrantOutcome::default();
    for entry in &entries {
        tx.record_collected_item(player, entry.item_id).await?;
        if let Some(cat) = &entry.gear_category {
            let id = tx
                .insert_instanced_gear(
                    player,
                    &NewGear {
                        gear_category: cat.clone(),
                        config_id: entry.item_id,
                        level: entry.level,
                        rank: entry.rank,
                        main_stats: entry.main_stats.clone(),
                        sub_stats: entry.sub_stats.clone(),
                    },
                )
                .await?;
            let gear = Gear {
                instance_id: id,
                gear_category: cat.clone(),
                config_id: entry.item_id,
                level: entry.level,
                rank: entry.rank,
                locked: false,
                equipped_character_id: None,
                main_stats: entry.main_stats.clone(),
                sub_stats: entry.sub_stats.clone(),
            };
            let detail = crate::handlers::item_ops::gear_to_item_detail(&gear);
            combined.details.push(detail.clone());
            combined.pack_items.push(detail);
        } else {
            let cnt = u32::try_from(entry.count).unwrap_or(u32::MAX);
            let g = grant_items(tx, catalog, player, &[(entry.item_id, cnt)]).await?;
            combined.details.extend(g.details);
            combined.pack_items.extend(g.pack_items);
            combined.new_unlock_functions.extend(g.new_unlock_functions);
            if g.player_level_exp.is_some() {
                combined.player_level_exp = g.player_level_exp;
            }
        }
    }
    tx.replace_temp_pack(player, &[]).await?;
    combined.clear_temp_pack = true;
    Ok(combined)
}

pub async fn flush_temp_pack_to_inventory<S>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<GrantOutcome, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository + EconomyRepository,
{
    let mut tx = store.begin().await?;
    let res = store_temp_pack_in_tx(&mut tx, catalog, player).await;
    finish(tx, res).await
}

#[derive(Clone, Debug)]
pub struct EnergyVitalityState {
    pub energy: i64,
    pub energy_buy_num: u32,
    pub energy_buy_day: i64,
    pub energy_updated_at: i64,
    pub vitality: i64,
    pub vitality_buy_num: u32,
    pub vitality_buy_day: i64,
    pub vitality_updated_at: i64,
    pub month_card_overdue_time: i64,
    pub month_card_reward_days: u32,
    pub month_card_last_claim_day: i64,
}

#[derive(Clone, Debug)]
pub struct SupplyBoxState {
    pub box_state: String,
    pub next_reward_time: i64,
    pub unlocked: bool,
    /// Boxes taken, as `day:count`.
    pub claims: String,
}

const SUPPLY_DAILY_LIMIT: u32 = 10;
/// Local rule: the wiki only calls the ten-stone box a small chance.
const SUPPLY_RARE_PERCENT: u64 = 5;

/// Any other content, such as the timestamps older servers wrote here, counts as none taken.
fn supply_taken_today(claims: &str, today: i64) -> u32 {
    claims
        .split_once(':')
        .filter(|(day, _)| day.parse() == Ok(today))
        .and_then(|(_, count)| count.parse().ok())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Default)]
pub struct ShopPurchaseRow {
    pub grid_id: u32,
    pub buy_times: u32,
    pub update_time: i64,
    pub pool_id: u32,
    pub pool_index: u32,
    pub expires_at: i64,
}

/// QuickAccessButton passes the awarded quantity; DiamondButton passes batch count.
fn item_sweep_quote(
    count: u32,
    vitality: bool,
    output_per_batch: u32,
    price: u32,
) -> Result<(u32, u32), DomainError> {
    if count == 0 || count > i32::MAX as u32 || output_per_batch == 0 || price == 0 {
        return Err(DomainError::InvalidInput);
    }
    let batches = if vitality {
        if !count.is_multiple_of(output_per_batch) {
            return Err(DomainError::InvalidInput);
        }
        count / output_per_batch
    } else {
        count
    };
    let checked = |unit: u32| {
        unit.checked_mul(batches)
            .filter(|&n| n <= i32::MAX as u32)
            .ok_or(DomainError::InvalidInput)
    };
    Ok((checked(output_per_batch)?, checked(price)?))
}

#[cfg(test)]
#[test]
fn item_sweep_native_count_units_and_overflow() {
    assert_eq!(item_sweep_quote(1602, true, 801, 3), Ok((1602, 6)));
    assert_eq!(item_sweep_quote(18, true, 9, 1), Ok((18, 2)));
    assert_eq!(item_sweep_quote(2, false, 801, 6), Ok((1602, 12)));
    for count in [0, 2, 1601, u32::MAX] {
        assert!(item_sweep_quote(count, true, 801, 3).is_err());
    }
    assert!(item_sweep_quote(i32::MAX as u32, false, 801, 6).is_err());
}

fn sweep_cost(
    is_sweep: bool,
    tier: lh_catalog::QuickObtainingTier,
) -> Result<(u32, u32), StoreError> {
    // Native QuickAccess sets isSweep. DiamondButton passes 102 and
    // count * needSpecialcurrency to OnCheckEnoughStarItem.
    let cost = if is_sweep {
        (ITEM_VITALITY, tier.vitality)
    } else {
        (ITEM_STARSTONE, tier.special_currency)
    };
    (cost.1 > 0)
        .then_some(cost)
        .ok_or(StoreError::MissingConfig)
}

async fn collect_dungeon_coin<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>:
        ExplorationRepository + crate::handlers::progression::ProgressionRepository,
{
    let req: pb::CollectCoinReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let run = tx
            .active_chest_run(ctx.player)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if tx
            .claim(ctx.player, ctx.request_key, "collect_dungeon_coin", raw)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let reply = replay_run(&mut tx, ctx.player, ctx.request_key, &run.run_id).await?;
            return Ok((reply, None, crate::progress_engine::Delta::default()));
        }
        if ctx
            .catalog
            .dungeon_coin_placement(run.dungeon_id, req.coin_index)
            .is_none()
        {
            tracing::warn!(
                player_id = ctx.player.0,
                dungeon_id = run.dungeon_id,
                run_id = %run.run_id,
                coin_index = req.coin_index,
                reason = "missing CoinInfos placement for dungeon coin",
                "collect_dungeon_coin rejected"
            );
            return Err(StoreError::MissingConfig.into());
        }
        let rewards = if let Some(pool) = ctx
            .catalog
            .dungeon_coin_pool(run.dungeon_id, req.coin_index)
        {
            let (level, _) = tx.player_level_and_exp(ctx.player).await?;
            resolve_reward(&mut tx, ctx.catalog, ctx.player, pool, level).await?
        } else {
            None
        };
        if !tx
            .record_dungeon_coin(ctx.player, run.dungeon_id, req.coin_index)
            .await?
        {
            tracing::warn!(
                player_id = ctx.player.0,
                dungeon_id = run.dungeon_id,
                run_id = %run.run_id,
                coin_index = req.coin_index,
                reason = "coin already collected",
                "collect_dungeon_coin rejected"
            );
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant = if let Some(rewards) = rewards
            && !rewards.is_empty()
        {
            let items: Vec<_> = rewards
                .into_iter()
                .map(|(item_id, count)| PendingChestItem {
                    item_id,
                    count,
                    gear: None,
                })
                .collect();
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::DungeonCoin {
                        dungeon_id: run.dungeon_id,
                        index: req.coin_index,
                    },
                    trigger: CostTrigger::CoinPickup,
                    delivery: Delivery::Inventory,
                    cost: None,
                },
                &items,
                &mut InventoryDebits::default(),
            )
            .await?
        } else {
            GrantOutcome::default()
        };
        let mut events = vec![
            lh_domain::progress_fact::ProgressEvent::DungeonCoinCollected {
                dungeon_id: run.dungeon_id,
            },
        ];
        events.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::CollectCoinRsp {
            status: OK,
            coin_index: req.coin_index,
            rewards: grant.details.clone(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(&run.run_id),
            rsp.encode_to_vec(),
        )
        .await?;
        let maybe_grant =
            (!grant.details.is_empty() || !grant.pack_items.is_empty()).then_some(grant);
        Ok((rsp, maybe_grant, progress))
    }
    .await;
    let (rsp, grant, progress) = finish(tx, res).await.unwrap_or_else(|err| {
        tracing::warn!(
            player_id = ctx.player.0,
            coin_index = req.coin_index,
            reason = %err,
            "collect_dungeon_coin failed"
        );
        (
            pb::CollectCoinRsp {
                status: map_status(&err),
                coin_index: req.coin_index,
                ..Default::default()
            },
            None,
            Default::default(),
        )
    });
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::COLLECT_COIN_RSP,
        rsp.status,
        &rsp,
    ));
    if let Some(grant) = grant {
        push_grant_notices(&mut out, &grant);
    }
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

async fn claim_gameplay_reward<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::GamePlayRewardReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let mut log_lookup = "attempt";
    let mut log_box_id = 0_u32;
    let mut log_index = 0_u32;
    let res = async {
        let new_account =
            crate::newcomer::is_new_account(tx.load_onboarding(ctx.player).await?.as_ref());
        if ctx.room.scene_id == crate::newcomer::GUIDE_SCENE_ID && new_account {
            if let Some(box_id) = crate::newcomer::guide_battle_chest(ctx.catalog, req.reward_id) {
                log_box_id = box_id;
                log_lookup = "guide_battle_chest";
                if tx
                    .claim(ctx.player, ctx.request_key, "scene100_gameplay_box", raw)
                    .await?
                    == MutationEffect::AlreadyApplied
                {
                    let rsp: pb::GamePlayRewardRsp = replay(&mut tx, ctx.player, ctx.request_key)
                        .await?
                        .ok_or(DomainError::AlreadyClaimed)?;
                    if let Some(info) = &rsp.dynamic_treasure_box_info {
                        log_index = info.index;
                    }
                    return Ok((rsp, None, Default::default()));
                }
                let index = tx.next_dynamic_treasure_box_index(ctx.player).await?;
                let effect_key = format!("scene100_gameplay_box:{}", req.reward_id);
                let receipt_meta = serde_json::json!({
                    "reward_id": req.reward_id,
                    "box_id": box_id,
                    "index": index,
                })
                .to_string();
                if !tx
                    .claim_onboarding_effect(ctx.player, 1, &effect_key, &receipt_meta)
                    .await?
                {
                    return Err(DomainError::AlreadyClaimed.into());
                }
                let now_secs = ctx.clock.unix_seconds();
                // The catalog has no pool for these chests, so they hold what any normal chest of
                // the first world level does.
                let seed = getrandom::u64().unwrap_or(0) ^ u64::from(box_id);
                let unlocked = tx.load_unlocked_item_ids(ctx.player).await?;
                let loot = ctx.catalog.world_chest_loot_with_modifiers(
                    ctx.room.scene_id,
                    index,
                    box_id,
                    true,
                    1,
                    seed,
                    &unlocked,
                    lh_catalog::ChestLootModifiers {
                        account_first_open: true,
                        daily_first_open: false,
                        daily_opens_so_far: 0,
                    },
                );
                let (pending_items, max_quality) =
                    crate::handlers::exploration::build_pending_chest_items_with_profile(
                        ctx.catalog,
                        &loot,
                        1,
                        1,
                        seed,
                        lh_catalog::GearRollProfile::NormalChest,
                    )?;
                let disappear_seconds = ctx
                    .catalog
                    .encounter_treasure_box_disappear(box_id)
                    .1
                    .max(5);
                tx.upsert_treasure_box(
                    ctx.player,
                    &crate::handlers::exploration::TreasureBoxRow {
                        run_id: None,
                        dynamic: Some(crate::handlers::exploration::WorldChestRoll {
                            kind: crate::handlers::exploration::WorldRewardKind::Encounter,
                            source_id: req.reward_id,
                            box_id,
                            pool: None,
                            rule: crate::handlers::exploration::WorldLootRule::CatalogPoolV1,
                            seed,
                            channel_id: ctx.room.channel_id,
                            reward_day: cn_day_number(now_secs),
                            phase: crate::handlers::exploration::WorldChestPhase::Staged,
                            disappear_seconds,
                            disappear_at: None,
                        }),
                        scope_id: ctx.room.scene_id,
                        loc_type: pb::TreasureBoxLocType::Scene as i32,
                        box_type: pb::TreasureBoxType::Dynamic as i32,
                        box_index: index,
                        opened: false,
                        picked_mask: 0,
                        next_refresh_time: now_secs.saturating_add(3_600),
                        pending_items,
                    },
                )
                .await?;
                log_index = index;
                let rsp = pb::GamePlayRewardRsp {
                    status: OK,
                    dynamic_treasure_box_info: Some(pb::DynamicTreasureBoxBaseData {
                        index,
                        box_id,
                        max_quality,
                    }),
                    items: Vec::new(),
                };
                tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                    .await?;
                return Ok((rsp, None, Default::default()));
            }
            log_lookup = "guide_battle_chest_miss";
            return Err(StoreError::MissingConfig.into());
        }

        // Only a previously earned, server-authored attempt can name a pool.
        let attempt = tx
            .gameplay_reward_attempt(ctx.player, ctx.room, req.reward_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if tx
            .claim(ctx.player, ctx.request_key, "gameplay_attempt_claim", raw)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let reply =
                replay_run(&mut tx, ctx.player, ctx.request_key, &attempt.attempt_id).await?;
            return Ok((reply, None, Default::default()));
        }
        if attempt.consumed {
            return Err(DomainError::AlreadyClaimed.into());
        }
        if req.num != attempt.quantity {
            return Err(DomainError::InvalidInput.into());
        }
        let (level, _) = tx.player_level_and_exp(ctx.player).await?;
        let rewards = resolve_reward(&mut tx, ctx.catalog, ctx.player, attempt.pool_id, level)
            .await?
            .ok_or(StoreError::MissingConfig)?;
        let items = rewards
            .into_iter()
            .map(|(item_id, count)| {
                Ok(PendingChestItem {
                    item_id,
                    count: count
                        .checked_mul(attempt.quantity)
                        .ok_or(DomainError::InvalidInput)?,
                    gear: None,
                })
            })
            .collect::<Result<Vec<_>, ServiceError>>()?;
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::Gameplay {
                    reward_id: req.reward_id,
                },
                trigger: CostTrigger::GameplayClaim,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &items,
            &mut InventoryDebits::default(),
        )
        .await?;
        tx.consume_gameplay_reward(ctx.player, &attempt.attempt_id)
            .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::GamePlayRewardRsp {
            status: OK,
            items: grant.details.clone(),
            ..Default::default()
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(&attempt.attempt_id),
            rsp.encode_to_vec(),
        )
        .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    let (rsp, grant, progress) = finish(tx, res).await.unwrap_or_else(|err| {
        (
            pb::GamePlayRewardRsp {
                status: map_status(&err),
                ..Default::default()
            },
            None,
            Default::default(),
        )
    });
    tracing::info!(
        msg_id = 1451,
        packet_id = %ctx.request_key,
        scene = ctx.room.scene_id,
        reward_id = req.reward_id,
        num = req.num,
        lookup = log_lookup,
        box_id = log_box_id,
        index = log_index,
        status = rsp.status,
        "gameplay_reward_1451"
    );
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::GAME_PLAY_REWARD_RSP,
        rsp.status,
        &rsp,
    ));
    if let Some(grant) = grant {
        push_grant_notices(&mut out, &grant);
    }
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

fn shop_slot(
    catalog: &lh_catalog::Catalog,
    shop_id: u32,
    config: &Value,
    level: u32,
    saved: Option<&ShopPurchaseRow>,
    now: i64,
) -> Option<(lh_catalog::ShopOffer, pb::ShopGrid)> {
    let grid_id = u32::try_from(config["grid_i_d"].as_u64()?).ok()?;
    let refresh = config["new_shop_refresh_type"].as_u64().unwrap_or(0) as u32;
    let reset = shop_reset_after(now, refresh);
    let active = saved.filter(|row| {
        reset == 0
            || if row.expires_at > 0 {
                row.expires_at > now
            } else {
                row.update_time > 0 && shop_reset_after(row.update_time, refresh) > now
            }
    });
    let prior = active.map_or(0, |row| row.buy_times);
    let selection = active
        .filter(|row| row.pool_id != 0 && row.pool_index != 0)
        .map(|row| (row.pool_id, row.pool_index));
    let offer = catalog.shop_offer(shop_id, grid_id, level, prior, selection)?;
    let wire = pb::ShopGrid {
        id: shop_id,
        grid_id,
        pool_id: offer.pool_id,
        pool_index: offer.pool_index,
        buy_times: prior,
        update_time: active
            .filter(|row| row.expires_at > 0)
            .map_or(reset, |row| row.expires_at)
            * 1_000,
    };
    Some((offer, wire))
}

/// The pool a shop slot offers this player right now, as the shop shows it.
/// `None` when the slot is not on sale.
pub(crate) async fn current_shop_pool<S: UnitOfWork>(
    tx: &mut impl EconomyRepository,
    ctx: &CommandContext<'_, S>,
    shop_id: u32,
    grid_id: u32,
) -> Result<Option<u32>, ServiceError> {
    let Some(config) = ctx.catalog.shop_grid_rows(shop_id).and_then(|rows| {
        rows.iter()
            .find(|row| row["grid_i_d"].as_u64() == Some(grid_id.into()))
    }) else {
        return Ok(None);
    };
    let (level, _) = tx.player_level_and_exp(ctx.player).await?;
    let saved = tx.shop_purchase(ctx.player, shop_id, grid_id).await?;
    let now = ctx.clock.unix_seconds();
    Ok(
        shop_slot(ctx.catalog, shop_id, config, level, saved.as_ref(), now)
            .map(|(offer, _)| offer.pool_id),
    )
}

pub fn shop_grids(
    catalog: &lh_catalog::Catalog,
    shop_id: u32,
    level: u32,
    purchases: &[ShopPurchaseRow],
    now: i64,
) -> Option<Vec<pb::ShopGrid>> {
    Some(
        catalog
            .shop_grid_rows(shop_id)?
            .iter()
            .filter_map(|config| {
                let saved = purchases
                    .iter()
                    .find(|row| config["grid_i_d"].as_u64() == Some(row.grid_id.into()));
                shop_slot(catalog, shop_id, config, level, saved, now).map(|(_, wire)| wire)
            })
            .collect(),
    )
}

#[derive(Clone, Debug)]
pub struct TempPackEntry {
    pub slot_index: u32,
    pub item_id: u32,
    pub item_tag: i32,
    pub count: i64,
    pub gear_category: Option<String>,
    pub level: u32,
    pub rank: u32,
    pub main_stats: Value,
    pub sub_stats: Value,
}

pub trait EconomyReader: Sync {
    fn energy_vitality_state(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<EnergyVitalityState, StoreError>> + Send;

    fn shop_purchases(
        &self,
        player: PlayerId,
        shop_id: u32,
    ) -> impl Future<Output = Result<Vec<ShopPurchaseRow>, StoreError>> + Send;
}

pub trait EconomyRepository: crate::handlers::progression::ProgressionRepository {
    fn energy_vitality_for_update(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<EnergyVitalityState, StoreError>> + Send;

    fn save_energy_vitality(
        &mut self,
        player: PlayerId,
        state: &EnergyVitalityState,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn supply_box_for_update(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<SupplyBoxState>, StoreError>> + Send;

    fn save_supply_box(
        &mut self,
        player: PlayerId,
        box_state: &str,
        next_reward_time: i64,
        updated_utc: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn unlock_character_master(
        &mut self,
        player: PlayerId,
        character: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn shop_purchase(
        &mut self,
        player: PlayerId,
        shop_id: u32,
        grid_id: u32,
    ) -> impl Future<Output = Result<Option<ShopPurchaseRow>, StoreError>> + Send;

    fn record_shop_purchase(
        &mut self,
        player: PlayerId,
        shop_id: u32,
        purchase: &ShopPurchaseRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list_temp_pack(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<TempPackEntry>, StoreError>> + Send;

    fn delete_temp_pack_slot(
        &mut self,
        player: PlayerId,
        slot_index: u32,
    ) -> impl Future<Output = Result<Option<TempPackEntry>, StoreError>> + Send;

    fn replace_temp_pack(
        &mut self,
        player: PlayerId,
        entries: &[TempPackEntry],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn equip_temp_gear_on_character(
        &mut self,
        player: PlayerId,
        char_id: u32,
        category: &str,
        instance_id: u32,
        armor_slot: Option<i32>,
    ) -> impl Future<Output = Result<Vec<Gear>, StoreError>> + Send;

    #[expect(clippy::type_complexity)]
    fn battle_bag_capacity_inputs(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(Vec<(u32, u32)>, Vec<(u32, Vec<u32>)>), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for EconomyAndInventory
where
    S: UnitOfWork + EconomyReader,
    for<'a> S::Transaction<'a>: EconomyRepository
        + ExplorationRepository
        + SettlementReceiptRepository
        + crate::handlers::wish_list::WishListRepository
        + crate::handlers::progression::ProgressionRepository
        + crate::handlers::life_and_crafting::LifeRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::PLAYER_ENERGY_INFO_REQ,
        cmd::PLAYER_ENERGY_BUY_REQ,
        cmd::COLLECT_COIN_REQ,
        cmd::ITEM_SWEEP_REQ,
        cmd::TEMP_PACK_ITEM_DROP_REQ,
        cmd::TEMP_PACK_ITEM_STORE_REQ,
        cmd::TEMP_PACK_SORT_REQ,
        cmd::TEMP_PACK_WEAR_EQUIP_REQ,
        cmd::GAME_PLAY_REWARD_REQ,
        cmd::PLAYER_VITALITY_REQ,
        cmd::PLAYER_VITALITY_BUY_REQ,
        cmd::SHOP_INFO_REQ,
        cmd::SHOP_BUY_REQ,
        cmd::SUPPLY_BOX_REWARD_REQ,
        cmd::ITEM_USE_REQ,
        cmd::MONTH_CARD_REWARD_REQ,
        cmd::BUY_GAME_COIN_REQ,
        cmd::WISH_LIST_OPERATE_REQ,
        cmd::WISH_LIST_BY_SHOP_ID_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        let now_secs = ctx.clock.unix_seconds();
        let today = cn_day_number(now_secs);
        match frame.msg_id {
            cmd::PLAYER_ENERGY_INFO_REQ => {
                let _: pb::PlayerEnergyInfoReq = decode(frame.payload)?;
                let st = ctx.store.energy_vitality_state(ctx.player).await?;
                let buy_num = if st.energy_buy_day >= today {
                    st.energy_buy_num
                } else {
                    0
                };
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::PLAYER_ENERGY_INFO_RSP,
                    OK,
                    &pb::PlayerEnergyInfoRsp {
                        status: OK,
                        energy_buy_num: buy_num,
                        energy_item: Some(stack_detail(ctx.catalog, ITEM_ENERGY, st.energy)),
                    },
                )))
            }
            cmd::PLAYER_ENERGY_BUY_REQ => {
                let req: pb::PlayerEnergyBuyReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    let effect = tx
                        .claim(ctx.player, ctx.request_key, "player_energy_buy", &payload)
                        .await?;
                    if effect == MutationEffect::AlreadyApplied {
                        let st = tx.energy_vitality_for_update(ctx.player).await?;
                        return Ok((
                            st.energy_buy_num,
                            GrantOutcome::default(),
                            Default::default(),
                        ));
                    }
                    let mut st = tx.energy_vitality_for_update(ctx.player).await?;
                    if st.energy_buy_day < today {
                        st.energy_buy_num = 0;
                        st.energy_buy_day = today;
                    }
                    let tiers = ctx
                        .catalog
                        .global_config_str_list("Player_Energy_Buy_Times");
                    let spec = tiers
                        .get(st.energy_buy_num as usize)
                        .ok_or(DomainError::LimitReached)?;
                    let (currency_id, cost, gain) =
                        parse_buy_tier(spec).ok_or(StoreError::MissingConfig)?;
                    debits.spend(&mut tx, ctx.player, currency_id, cost).await?;
                    let grant = grant_items(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &[(ITEM_ENERGY, u32::try_from(gain).unwrap_or(u32::MAX))],
                    )
                    .await?;
                    st.energy_buy_num += 1;
                    tx.save_energy_vitality(ctx.player, &st).await?;
                    let progress = crate::progress_engine::report(
                        &mut tx,
                        ctx,
                        lh_domain::progress_fact::ProgressEvent::EnergyRefilled,
                    )
                    .await?;
                    Ok((st.energy_buy_num, grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((energy_buy_num, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_ENERGY_BUY_RSP,
                            OK,
                            &pb::PlayerEnergyBuyRsp {
                                status: OK,
                                energy_buy_num,
                                items: grant.details.clone(),
                            },
                        ));
                        debits.push_with_grants(&mut out, ctx.catalog, grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = super::item_ops::map_limit_or_status(
                            &e,
                            pb::StatusCode::EnergyBuyTimesLimit,
                        );
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_ENERGY_BUY_RSP,
                            code,
                            &pb::PlayerEnergyBuyRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::PLAYER_VITALITY_REQ => {
                let _: pb::PlayerVitalityReq = decode(frame.payload)?;
                let st = ctx.store.energy_vitality_state(ctx.player).await?;
                let buy_num = if st.vitality_buy_day >= today {
                    st.vitality_buy_num
                } else {
                    0
                };
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::PLAYER_VITALITY_RSP,
                    OK,
                    &pb::PlayerVitalityRsp {
                        status: OK,
                        vitality_buy_num: buy_num,
                        items: vec![stack_detail(ctx.catalog, ITEM_VITALITY, st.vitality)],
                    },
                )))
            }
            cmd::PLAYER_VITALITY_BUY_REQ => {
                let req: pb::PlayerVitalityBuyReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    let effect = tx
                        .claim(ctx.player, ctx.request_key, "player_vitality_buy", &payload)
                        .await?;
                    if effect == MutationEffect::AlreadyApplied {
                        let st = tx.energy_vitality_for_update(ctx.player).await?;
                        return Ok((
                            st.vitality_buy_num,
                            GrantOutcome::default(),
                            Default::default(),
                        ));
                    }
                    let mut st = tx.energy_vitality_for_update(ctx.player).await?;
                    if st.vitality_buy_day < today {
                        st.vitality_buy_num = 0;
                        st.vitality_buy_day = today;
                    }
                    let tiers = ctx
                        .catalog
                        .global_config_str_list("Player_Vitality_Buy_Times");
                    let spec = tiers
                        .get(st.vitality_buy_num as usize)
                        .ok_or(DomainError::LimitReached)?;
                    let (currency_id, cost, gain) =
                        parse_buy_tier(spec).ok_or(StoreError::MissingConfig)?;
                    debits.spend(&mut tx, ctx.player, currency_id, cost).await?;
                    let grant = grant_items(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &[(ITEM_VITALITY, u32::try_from(gain).unwrap_or(u32::MAX))],
                    )
                    .await?;
                    st.vitality_buy_num += 1;
                    tx.save_energy_vitality(ctx.player, &st).await?;
                    let progress = crate::progress_engine::report(
                        &mut tx,
                        ctx,
                        lh_domain::progress_fact::ProgressEvent::VitalityRefilled,
                    )
                    .await?;
                    Ok((st.vitality_buy_num, grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((vitality_buy_num, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_VITALITY_BUY_RSP,
                            OK,
                            &pb::PlayerVitalityBuyRsp {
                                status: OK,
                                vitality_buy_num,
                                items: grant.details.clone(),
                            },
                        ));
                        debits.push_with_grants(&mut out, ctx.catalog, grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = super::item_ops::map_limit_or_status(
                            &e,
                            pb::StatusCode::VitalityBuyNumLimit,
                        );
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::PLAYER_VITALITY_BUY_RSP,
                            code,
                            &pb::PlayerVitalityBuyRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::COLLECT_COIN_REQ => collect_dungeon_coin(ctx, frame.payload).await,
            cmd::ITEM_SWEEP_REQ => {
                let req: pb::ItemSweepReq = decode(frame.payload)?;
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let result = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "item_sweep", frame.payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let reply = replay(&mut tx, ctx.player, ctx.request_key)
                            .await?
                            .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((reply, None, Default::default()));
                    }
                    let (level, _) = tx.player_level_and_exp(ctx.player).await?;
                    let tier = ctx
                        .catalog
                        .quick_obtaining_tier(req.item_id, level)
                        .ok_or(StoreError::MissingConfig)?;
                    let (currency, per) = sweep_cost(req.is_sweep, tier)?;
                    let (count, cost) =
                        item_sweep_quote(req.count, req.is_sweep, tier.item_count, per)?;
                    let plan = SettlementPlan {
                        source: RewardSource::ItemSweep {
                            item_id: req.item_id,
                        },
                        trigger: CostTrigger::Sweep,
                        delivery: Delivery::Inventory,
                        cost: Some((currency, cost)),
                    };
                    let items = [PendingChestItem {
                        item_id: req.item_id,
                        count,
                        gear: None,
                    }];
                    let grant =
                        settle_in_tx(&mut tx, ctx.catalog, ctx.player, plan, &items, &mut debits)
                            .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    let reply = pb::ItemSweepRsp {
                        status: OK,
                        rewards: grant.details.clone(),
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, reply.encode_to_vec())
                        .await?;
                    Ok((reply, Some(grant), progress))
                }
                .await;
                let (reply, grant, progress) = finish(tx, result).await.unwrap_or_else(|err| {
                    (
                        pb::ItemSweepRsp {
                            status: map_status(&err),
                            ..Default::default()
                        },
                        None,
                        Default::default(),
                    )
                });
                let mut out = HandlerOutput::reply(OutboundCommand::message(
                    cmd::ITEM_SWEEP_RSP,
                    reply.status,
                    &reply,
                ));
                if let Some(grant) = grant {
                    debits.push_with_grants(&mut out, ctx.catalog, grant);
                }
                crate::progress_engine::publish(&mut out, progress);
                Ok(out)
            }
            cmd::TEMP_PACK_ITEM_DROP_REQ => {
                let req: pb::TempPackItemDropReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "temp_pack_drop",
                        &payload,
                    )
                    .await?
                    {
                        return Ok(rsp);
                    }
                    if tx
                        .delete_temp_pack_slot(ctx.player, req.index)
                        .await?
                        .is_none()
                    {
                        return Err(DomainError::InvalidInput.into());
                    }
                    let entries = EconomyRepository::list_temp_pack(&mut tx, ctx.player).await?;
                    let (nodes, pages) =
                        EconomyRepository::battle_bag_capacity_inputs(&mut tx, ctx.player).await?;
                    let max_size = ctx.catalog.battle_bag_max_capacity(&nodes, &pages);
                    let rsp = pb::TempPackItemDropRsp {
                        status: OK,
                        temp_pack: Some(temp_pack_wire(ctx.catalog, &entries, max_size)),
                    };
                    record(&mut tx, ctx.player, ctx.request_key, rsp).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::TEMP_PACK_ITEM_DROP_RSP,
                        OK,
                        &rsp,
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_ITEM_DROP_RSP,
                            code,
                            &pb::TempPackItemDropRsp {
                                status: code,
                                temp_pack: None,
                            },
                        )))
                    }
                }
            }
            cmd::TEMP_PACK_ITEM_STORE_REQ => {
                let req: pb::TempPackItemStoreReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "temp_pack_store", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(GrantOutcome::default());
                    }
                    store_temp_pack_in_tx(&mut tx, ctx.catalog, ctx.player).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(grant) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_ITEM_STORE_RSP,
                            OK,
                            &pb::TempPackItemStoreRsp {
                                status: OK,
                                items: grant.details.clone(),
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_ITEM_STORE_RSP,
                            code,
                            &pb::TempPackItemStoreRsp {
                                status: code,
                                items: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::TEMP_PACK_SORT_REQ => {
                let req: pb::TempPackSortReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "temp_pack_sort",
                        &payload,
                    )
                    .await?
                    {
                        return Ok(rsp);
                    }
                    let mut entries =
                        EconomyRepository::list_temp_pack(&mut tx, ctx.player).await?;
                    entries.sort_by_key(|e| (e.item_id, e.slot_index));
                    for (idx, entry) in entries.iter_mut().enumerate() {
                        entry.slot_index = u32::try_from(idx).unwrap_or(u32::MAX);
                    }
                    tx.replace_temp_pack(ctx.player, &entries).await?;
                    let (nodes, pages) =
                        EconomyRepository::battle_bag_capacity_inputs(&mut tx, ctx.player).await?;
                    let max_size = ctx.catalog.battle_bag_max_capacity(&nodes, &pages);
                    let rsp = pb::TempPackSortRsp {
                        status: OK,
                        temp_pack: Some(temp_pack_wire(ctx.catalog, &entries, max_size)),
                    };
                    record(&mut tx, ctx.player, ctx.request_key, rsp).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::TEMP_PACK_SORT_RSP,
                        OK,
                        &rsp,
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_SORT_RSP,
                            code,
                            &pb::TempPackSortRsp {
                                status: code,
                                temp_pack: None,
                            },
                        )))
                    }
                }
            }
            cmd::TEMP_PACK_WEAR_EQUIP_REQ => {
                let req: pb::TempPackWearEquipReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "temp_pack_wear", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let entries =
                            EconomyRepository::list_temp_pack(&mut tx, ctx.player).await?;
                        let (nodes, pages) =
                            EconomyRepository::battle_bag_capacity_inputs(&mut tx, ctx.player)
                                .await?;
                        return Ok((
                            entries,
                            Vec::new(),
                            ctx.catalog.battle_bag_max_capacity(&nodes, &pages),
                            Default::default(),
                        ));
                    }
                    let entry = tx
                        .delete_temp_pack_slot(ctx.player, req.index)
                        .await?
                        .ok_or(DomainError::InvalidInput)?;
                    let cat = entry
                        .gear_category
                        .as_deref()
                        .ok_or(DomainError::InvalidInput)?;
                    let is_weapon = cat.eq_ignore_ascii_case("weapon");
                    let armor_slot = if cat.eq_ignore_ascii_case("armor") {
                        Some(
                            ctx.catalog
                                .armor_slot(entry.item_id)
                                .ok_or(StoreError::MissingConfig)?,
                        )
                    } else if cat.eq_ignore_ascii_case("weapon") {
                        let wep_sys = ctx
                            .catalog
                            .weapon_system_type(entry.item_id)
                            .ok_or(StoreError::MissingConfig)?;
                        let char_sys = ctx
                            .catalog
                            .character_row(req.char_id)
                            .and_then(|r| r.get("new_weapon_system_type").and_then(Value::as_u64))
                            .and_then(|v| u32::try_from(v).ok())
                            .ok_or(StoreError::MissingConfig)?;
                        if wep_sys != char_sys {
                            return Err(DomainError::NotEligible.into());
                        }
                        None
                    } else {
                        return Err(DomainError::InvalidInput.into());
                    };
                    let instance_id = tx
                        .insert_instanced_gear(
                            ctx.player,
                            &NewGear {
                                gear_category: cat.to_owned(),
                                config_id: entry.item_id,
                                level: entry.level,
                                rank: entry.rank,
                                main_stats: entry.main_stats,
                                sub_stats: entry.sub_stats,
                            },
                        )
                        .await?;
                    let changed = tx
                        .equip_temp_gear_on_character(
                            ctx.player,
                            req.char_id,
                            cat,
                            instance_id,
                            armor_slot,
                        )
                        .await?;
                    let entries = EconomyRepository::list_temp_pack(&mut tx, ctx.player).await?;
                    let (nodes, pages) =
                        EconomyRepository::battle_bag_capacity_inputs(&mut tx, ctx.player).await?;
                    let progress = crate::progress_engine::report(
                        &mut tx,
                        ctx,
                        lh_domain::progress_fact::ProgressEvent::GearWorn {
                            weapon: is_weapon,
                            armors: u32::from(!is_weapon),
                            posters: 0,
                        },
                    )
                    .await?;
                    Ok((
                        entries,
                        changed,
                        ctx.catalog.battle_bag_max_capacity(&nodes, &pages),
                        progress,
                    ))
                }
                .await;
                match finish(tx, res).await {
                    Ok((entries, changed, max_size, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_WEAR_EQUIP_RSP,
                            OK,
                            &pb::TempPackWearEquipRsp {
                                status: OK,
                                temp_pack: Some(temp_pack_wire(ctx.catalog, &entries, max_size)),
                            },
                        ));
                        push_pack_notice(
                            &mut out,
                            changed.iter().map(gear_to_item_detail).collect(),
                            false,
                        );
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::TEMP_PACK_WEAR_EQUIP_RSP,
                            code,
                            &pb::TempPackWearEquipRsp {
                                status: code,
                                temp_pack: None,
                            },
                        )))
                    }
                }
            }
            cmd::GAME_PLAY_REWARD_REQ => claim_gameplay_reward(ctx, frame.payload).await,
            cmd::WISH_LIST_OPERATE_REQ => {
                crate::handlers::wish_list::operate(ctx, frame.payload).await
            }
            cmd::WISH_LIST_BY_SHOP_ID_REQ => {
                crate::handlers::wish_list::wanted_by_friends(frame.payload)
            }
            cmd::SHOP_INFO_REQ => {
                let req: pb::ShopInfoReq = decode(frame.payload)?;
                let mut tx = ctx.store.begin().await?;
                let (level, _) = tx.player_level_and_exp(ctx.player).await?;
                tx.rollback().await?;
                let purchases = ctx.store.shop_purchases(ctx.player, req.shop_id).await?;
                let mut grids = shop_grids(ctx.catalog, req.shop_id, level, &purchases, now_secs);
                for grid in grids.iter_mut().flatten() {
                    grid.update_time = ctx.clock.client_deadline_ms(grid.update_time);
                }
                let code = if grids.is_some() {
                    OK
                } else {
                    pb::StatusCode::CfgNotFound as i32
                };
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::SHOP_INFO_RSP,
                    code,
                    &pb::ShopInfoRsp {
                        status: code,
                        shop_id: req.shop_id,
                        grids: grids.unwrap_or_default(),
                    },
                )))
            }
            cmd::SHOP_BUY_REQ => {
                let req: pb::ShopBuyReq = decode(frame.payload)?;
                let max_num = ctx
                    .catalog
                    .global_config_u32("ShopBuy_Item_MaxNum")
                    .unwrap_or(1000);
                if req.buy_times == 0 || req.buy_times > max_num {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::SHOP_BUY_RSP,
                        BAD_REQ,
                        &pb::ShopBuyRsp {
                            status: BAD_REQ,
                            shop_id: req.shop_id,
                            ..Default::default()
                        },
                    )));
                }
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "shop_buy", frame.payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let reply = replay(&mut tx, ctx.player, ctx.request_key)
                            .await?
                            .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((reply, None, Default::default(), None));
                    }
                    let config = ctx
                        .catalog
                        .shop_grid_rows(req.shop_id)
                        .and_then(|rows| {
                            rows.iter()
                                .find(|row| row["grid_i_d"].as_u64() == Some(req.grid_id.into()))
                        })
                        .ok_or(StoreError::MissingConfig)?;
                    let (level, _) = tx.player_level_and_exp(ctx.player).await?;
                    let saved = tx
                        .shop_purchase(ctx.player, req.shop_id, req.grid_id)
                        .await?;
                    let (offer, grid) = shop_slot(
                        ctx.catalog,
                        req.shop_id,
                        config,
                        level,
                        saved.as_ref(),
                        now_secs,
                    )
                    .ok_or(StoreError::MissingConfig)?;
                    let prior = grid.buy_times;
                    if offer.is_real_money {
                        return Err(DomainError::NotEligible.into());
                    }
                    if req.item_id != 0 && req.item_id != offer.item_id {
                        return Err(DomainError::InvalidInput.into());
                    }
                    let new_buy_times = prior
                        .checked_add(req.buy_times)
                        .ok_or(DomainError::InvalidInput)?;
                    if offer.buy_max_count >= 0 && i64::from(new_buy_times) > offer.buy_max_count {
                        return Err(DomainError::LimitReached.into());
                    }
                    let mut total_cost = 0_u64;
                    for step in 0..req.buy_times {
                        let price = if offer.increasing_id != 0 {
                            ctx.catalog
                                .shop_increasing_price(offer.increasing_id, prior + step)
                                .ok_or(StoreError::MissingConfig)?
                        } else {
                            offer.price
                        };
                        total_cost = total_cost
                            .checked_add(price)
                            .ok_or(DomainError::InvalidInput)?;
                    }
                    let total_cost =
                        u32::try_from(total_cost).map_err(|_| DomainError::InvalidInput)?;
                    let mut items = Vec::new();
                    for (item_id, count) in [
                        (offer.item_id, offer.item_num),
                        (offer.add_item_id, offer.add_item_num),
                    ] {
                        if item_id != 0 && count != 0 {
                            let count = count
                                .checked_mul(req.buy_times)
                                .ok_or(DomainError::InvalidInput)?;
                            items.push(PendingChestItem {
                                item_id,
                                count,
                                gear: None,
                            });
                        }
                    }
                    let master = ctx
                        .catalog
                        .shop_info(req.shop_id)
                        .is_some_and(|r| r["new_shop_type"] == 7);
                    let character = if master {
                        let char_id = req
                            .shop_id
                            .checked_sub(1_000_000)
                            .filter(|&id| ctx.catalog.character_row(id).is_some())
                            .ok_or(StoreError::MissingConfig)?;
                        if !items.is_empty()
                            || offer.item_id != 0
                            || offer.buy_max_count != 1
                            || total_cost == 0
                            || req.buy_times != 1
                        {
                            return Err(StoreError::MissingConfig.into());
                        }
                        if !tx.unlock_character_master(ctx.player, char_id).await? {
                            return Err(DomainError::NotEligible.into());
                        }
                        Some(char_id)
                    } else {
                        None
                    };
                    let plan = SettlementPlan {
                        source: RewardSource::ShopPurchase {
                            shop_id: req.shop_id,
                            grid_id: req.grid_id,
                        },
                        trigger: CostTrigger::ShopPurchase,
                        delivery: if master {
                            Delivery::None
                        } else {
                            Delivery::Inventory
                        },
                        cost: (total_cost != 0).then_some((offer.currency_id, total_cost)),
                    };
                    let grant =
                        settle_in_tx(&mut tx, ctx.catalog, ctx.player, plan, &items, &mut debits)
                            .await?;
                    let first_pool = config["first_buy_shop_pool_i_d"].as_u64();
                    let regular_pool = config["shop_pool_i_d"].as_u64();
                    let retain =
                        Some(u64::from(offer.pool_id)) != first_pool || first_pool == regular_pool;
                    let row = ShopPurchaseRow {
                        grid_id: req.grid_id,
                        buy_times: new_buy_times,
                        update_time: now_secs,
                        expires_at: grid.update_time / 1_000,
                        pool_id: if retain { offer.pool_id } else { 0 },
                        pool_index: if retain { offer.pool_index } else { 0 },
                    };
                    tx.record_shop_purchase(ctx.player, req.shop_id, &row)
                        .await?;
                    let (_, mut grid) = shop_slot(
                        ctx.catalog,
                        req.shop_id,
                        config,
                        level,
                        Some(&row),
                        now_secs,
                    )
                    .ok_or(StoreError::MissingConfig)?;
                    grid.update_time = ctx.clock.client_deadline_ms(grid.update_time);
                    let reply = pb::ShopBuyRsp {
                        status: OK,
                        shop_id: req.shop_id,
                        grids: Some(grid),
                        items: grant.details.clone(),
                    };
                    let mut facts = vec![lh_domain::progress_fact::ProgressEvent::ShopPurchased {
                        currency_id: offer.currency_id,
                    }];
                    facts.extend(items.iter().map(|item| {
                        lh_domain::progress_fact::ProgressEvent::ItemReceived {
                            item_id: item.item_id,
                            quantity: item.count,
                        }
                    }));
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, facts)
                            .await?;
                    tx.save_action_receipt(ctx.player, ctx.request_key, reply.encode_to_vec())
                        .await?;
                    Ok((reply, Some(grant), progress, character))
                }
                .await;
                match finish(tx, res).await {
                    Ok((reply, grant, progress, character)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::SHOP_BUY_RSP,
                            OK,
                            &reply,
                        ));
                        if let Some(grant) = grant {
                            debits.push_with_grants(&mut out, ctx.catalog, grant);
                        }
                        if let Some(character_id) = character {
                            out.notices.push(OutboundCommand::message(
                                cmd::CHARACTER_BP_BUY_NOTICE,
                                OK,
                                &pb::CharacterBpBuyNotice {
                                    status: OK,
                                    character_id,
                                },
                            ));
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = super::item_ops::map_limit_or_status(
                            &e,
                            pb::StatusCode::ShopGridBuyNumLimit,
                        );
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::SHOP_BUY_RSP,
                            code,
                            &pb::ShopBuyRsp {
                                status: code,
                                shop_id: req.shop_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::SUPPLY_BOX_REWARD_REQ => {
                let req: pb::SupplyBoxRewardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "supply_box_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let state = tx.supply_box_for_update(ctx.player).await?;
                        return Ok((
                            state.map_or(0, |s| s.next_reward_time),
                            GrantOutcome::default(),
                            Default::default(),
                        ));
                    }
                    let state = tx
                        .supply_box_for_update(ctx.player)
                        .await?
                        .ok_or(DomainError::NotEligible)?;
                    if !state.unlocked
                        || state.box_state != "scheduled"
                        || state.next_reward_time <= 0
                        || now_secs < state.next_reward_time
                    {
                        return Err(DomainError::NotEligible.into());
                    }
                    let range = ctx.catalog.global_config_str_list("SupplyBox_Random_Time");
                    let min_m = range
                        .first()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(10);
                    let max_m = range
                        .get(1)
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(30);
                    let today = cn_day_number(now_secs);
                    let taken = supply_taken_today(&state.claims, today) + 1;
                    let next_time = if taken < SUPPLY_DAILY_LIMIT {
                        next_supply_deadline(ctx.player.0, now_secs, min_m, max_m)?
                    } else {
                        cn_day_start(today + 1)
                    };
                    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                    // The row holds the rare amount; a box normally gives a single one.
                    let mut reward_items =
                        resolve_reward(&mut tx, ctx.catalog, ctx.player, 101, player_lv)
                            .await?
                            .ok_or(StoreError::MissingConfig)?;
                    let roll = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
                    if roll % 100 >= SUPPLY_RARE_PERCENT {
                        for (_, count) in &mut reward_items {
                            *count = 1;
                        }
                    }
                    let grant =
                        grant_items(&mut tx, ctx.catalog, ctx.player, &reward_items).await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    let _ = SUPPLY_TOKEN;
                    tx.save_supply_box(
                        ctx.player,
                        "scheduled",
                        next_time,
                        &format!("{today}:{taken}"),
                    )
                    .await?;
                    Ok((next_time, grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((next_reward_time, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::SUPPLY_BOX_REWARD_RSP,
                            OK,
                            &pb::SupplyBoxRewardRsp {
                                status: OK,
                                next_reward_time: ctx.clock.client_deadline(next_reward_time),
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
                            cmd::SUPPLY_BOX_REWARD_RSP,
                            code,
                            &pb::SupplyBoxRewardRsp {
                                status: code,
                                next_reward_time: 0,
                                items: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::ITEM_USE_REQ => {
                let req: pb::ItemUseReq = decode(frame.payload)?;
                if req.item_id == 0 || req.num == 0 || req.num > 1000 {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::ITEM_USE_RSP,
                        BAD_REQ,
                        &pb::ItemUseRsp {
                            status: BAD_REQ,
                            ..Default::default()
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let mut life = None;
                let mut food_effects = Vec::new();
                let mut potion_effects = Vec::new();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "item_use", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((
                            GrantOutcome::default(),
                            crate::progress_engine::Delta::default(),
                        ));
                    }
                    let tag = ctx
                        .catalog
                        .item_tag(req.item_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                    let mut modules = Vec::new();
                    let rewards = match tag {
                        // GiftBag
                        1 => {
                            let gift_id = ctx
                                .catalog
                                .item_relate_id(req.item_id)
                                .unwrap_or(req.item_id);
                            let world =
                                ExplorationRepository::player_world_level(&mut tx, ctx.player)
                                    .await?;
                            let (min_lv, max_lv) = ctx.catalog.world_level_gear_range(world);
                            let mut total: Vec<(u32, u32)> = Vec::new();
                            for _ in 0..req.num {
                                let seed = getrandom::u64()
                                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                                let bag = ctx
                                    .catalog
                                    .gift_bag_items(gift_id, player_lv, req.choose_item_id, seed)
                                    .ok_or(DomainError::NotEligible)?;
                                for (id, count) in bag {
                                    // Only the supply crate `联合演算补给箱` holds modules, and
                                    // its text ties their level to the current one (game data).
                                    if ctx.catalog.item_tag(id) == Some(3) {
                                        for copy in 0..count {
                                            modules.extend(build_scaled_gear_with_profile(
                                                ctx.catalog,
                                                id,
                                                min_lv,
                                                max_lv,
                                                lh_catalog::reward_entropy(!seed, copy as usize),
                                                lh_catalog::GearRollProfile::StaminaFarm,
                                            )?);
                                        }
                                    } else if let Some(sum) =
                                        total.iter_mut().find(|(other, _)| *other == id)
                                    {
                                        sum.1 = sum.1.saturating_add(count);
                                    } else {
                                        total.push((id, count));
                                    }
                                }
                            }
                            total
                        }
                        // Food, and the potions that change how the player is shown
                        10 | 29 => Vec::new(),
                        // UnlockItem (D7: strictly tag 22; 101000004 is tag 9 and rejected here)
                        22 => {
                            if !ctx.catalog.is_unlock_token(req.item_id) || req.num != 1 {
                                return Err(DomainError::InvalidInput.into());
                            }
                            debits.spend(&mut tx, ctx.player, req.item_id, 1).await?;
                            let inserted =
                                tx.grant_unlock_function(ctx.player, req.item_id).await?;
                            let mut out = GrantOutcome::default();
                            if inserted {
                                out.new_unlock_functions.push(req.item_id);
                            }
                            return Ok((out, crate::progress_engine::Delta::default()));
                        }
                        // PlayerExp
                        27 => {
                            let amt = ctx
                                .catalog
                                .item_relate_id(req.item_id)
                                .unwrap_or(1)
                                .saturating_mul(req.num);
                            vec![(crate::handlers::item_ops::ITEM_PLAYER_EXP, amt)]
                        }
                        // Vitality potion
                        32 => {
                            let amt = ctx
                                .catalog
                                .item_relate_id(req.item_id)
                                .ok_or(StoreError::MissingConfig)?
                                .saturating_mul(req.num);
                            vec![(ITEM_VITALITY, amt)]
                        }
                        // Energy potion
                        35 => {
                            let amt = ctx
                                .catalog
                                .item_relate_id(req.item_id)
                                .ok_or(StoreError::MissingConfig)?
                                .saturating_mul(req.num);
                            vec![(ITEM_ENERGY, amt)]
                        }
                        // Catcher / Interact item
                        55 => Vec::new(),
                        _ => return Err(DomainError::InvalidInput.into()),
                    };
                    debits
                        .spend(&mut tx, ctx.player, req.item_id, i64::from(req.num))
                        .await?;
                    let mut grant = if rewards.is_empty() {
                        GrantOutcome::default()
                    } else {
                        grant_items(&mut tx, ctx.catalog, ctx.player, &rewards).await?
                    };
                    for module in &modules {
                        grant_gear(&mut tx, ctx.player, module, &mut grant).await?;
                    }
                    let mut events = Vec::new();
                    if tag == 10 {
                        food_effects = crate::handlers::life_and_crafting::eat_food_tx(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            req.item_id,
                            now_secs,
                        )
                        .await?;
                        life = crate::handlers::life_and_crafting::credit_life_signal_tx(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            1,
                            crate::handlers::life_and_crafting::FOOD_EATEN,
                            req.num,
                        )
                        .await?;
                        events.push(lh_domain::progress_fact::ProgressEvent::FoodEaten {
                            item_id: req.item_id,
                            quantity: req.num,
                        });
                    } else if tag == 29 {
                        potion_effects = crate::handlers::life_and_crafting::drink_potion_tx(
                            &mut tx,
                            ctx.player,
                            req.item_id,
                            req.num,
                            now_secs,
                        )
                        .await?;
                    } else if tag == 32 {
                        events.push(lh_domain::progress_fact::ProgressEvent::VitalityRefilled);
                    } else if tag == 35 {
                        events.push(lh_domain::progress_fact::ProgressEvent::EnergyRefilled);
                    } else if tag == 55 {
                        events.push(lh_domain::progress_fact::ProgressEvent::InteractItemUsed {
                            item_id: req.item_id,
                            quantity: req.num,
                        });
                    }
                    if let Some((new_lv, _)) = grant.player_level_exp {
                        events.push(
                            lh_domain::progress_fact::ProgressEvent::PlayerLevelReached {
                                level: new_lv,
                            },
                        );
                    }
                    events.extend(crate::handlers::item_ops::item_received_events(&grant));
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::ITEM_USE_RSP,
                            OK,
                            &pb::ItemUseRsp {
                                status: OK,
                                items: grant.details.clone(),
                                dungeon_id: 0,
                            },
                        ));
                        debits.push_with_grants(&mut out, ctx.catalog, grant);
                        let mut player_buffs =
                            crate::handlers::life_and_crafting::food_effects_wire(
                                ctx.clock,
                                &food_effects,
                            );
                        player_buffs.extend(
                            crate::handlers::life_and_crafting::potion_effects_wire(
                                ctx.clock,
                                &potion_effects,
                            ),
                        );
                        if !player_buffs.is_empty() {
                            out.notices.push(OutboundCommand::message(
                                cmd::PLAYER_BUFF_NOTICE,
                                OK,
                                &pb::PlayerBuffNotice {
                                    status: OK,
                                    player_buffs,
                                },
                            ));
                        }
                        if let Some(life) = &life {
                            life.publish(&mut out);
                        }
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::ITEM_USE_RSP,
                            code,
                            &pb::ItemUseRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::MONTH_CARD_REWARD_REQ => {
                let req: pb::MonthCardRewardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "month_card_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let st = tx.energy_vitality_for_update(ctx.player).await?;
                        return Ok((
                            st.month_card_reward_days,
                            GrantOutcome::default(),
                            Default::default(),
                        ));
                    }
                    let mut st = tx.energy_vitality_for_update(ctx.player).await?;
                    if st.month_card_overdue_time <= now_secs {
                        return Err(DomainError::NotEligible.into());
                    }
                    if st.month_card_last_claim_day >= today {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    let spec = ctx
                        .catalog
                        .global_config_str("MoonCard_Rveryday_Currency")
                        .unwrap_or("102:90");
                    let (item_id, amt) =
                        parse_currency_pair(spec).ok_or(StoreError::MissingConfig)?;
                    let grant = grant_items(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &[(item_id, u32::try_from(amt).unwrap_or(90))],
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    st.month_card_reward_days = st.month_card_reward_days.saturating_add(1);
                    st.month_card_last_claim_day = today;
                    tx.save_energy_vitality(ctx.player, &st).await?;
                    Ok((st.month_card_reward_days, grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((days, grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::MONTH_CARD_REWARD_RSP,
                            OK,
                            &pb::MonthCardRewardRsp {
                                status: OK,
                                month_card_reward_days: days,
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::MONTH_CARD_REWARD_RSP,
                            code,
                            &pb::MonthCardRewardRsp {
                                status: code,
                                month_card_reward_days: 0,
                            },
                        )))
                    }
                }
            }
            cmd::BUY_GAME_COIN_REQ => {
                let req: pb::BuyGameCoinReq = decode(frame.payload)?;
                let max_coins =
                    i64::from(ctx.catalog.global_config_u32("GameCoinMax").unwrap_or(6));
                if req.buy_count == 0 || i64::from(req.buy_count) > max_coins {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::BUY_GAME_COIN_RSP,
                        BAD_REQ,
                        &pb::BuyGameCoinRsp {
                            status: BAD_REQ,
                            item_details: Vec::new(),
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "buy_game_coin", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(GrantOutcome::default());
                    }
                    let parts = ctx.catalog.global_config_str_list("GameCoinBuy");
                    let currency_id = parts
                        .first()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(102);
                    let unit_cost = parts
                        .get(1)
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(5);
                    let unit_gain = parts
                        .get(2)
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(1);
                    let cur = tx.stackable_balance(ctx.player, ITEM_GAME_COIN).await?;
                    let gain = unit_gain.saturating_mul(req.buy_count);
                    if cur.saturating_add(i64::from(gain)) > max_coins {
                        return Err(DomainError::LimitReached.into());
                    }
                    let cost = unit_cost.saturating_mul(i64::from(req.buy_count));
                    debits.spend(&mut tx, ctx.player, currency_id, cost).await?;
                    grant_items(&mut tx, ctx.catalog, ctx.player, &[(ITEM_GAME_COIN, gain)]).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(grant) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::BUY_GAME_COIN_RSP,
                            OK,
                            &pb::BuyGameCoinRsp {
                                status: OK,
                                item_details: grant.details.clone(),
                            },
                        ));
                        debits.push_with_grants(&mut out, ctx.catalog, grant);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::BUY_GAME_COIN_RSP,
                            code,
                            &pb::BuyGameCoinRsp {
                                status: code,
                                item_details: Vec::new(),
                            },
                        )))
                    }
                }
            }
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

fn temp_pack_wire(
    catalog: &lh_catalog::Catalog,
    entries: &[TempPackEntry],
    max_size: u32,
) -> pb::TempPack {
    let item_infos = entries
        .iter()
        .filter_map(|entry| {
            if let Some(cat) = &entry.gear_category {
                let g = Gear {
                    instance_id: 0,
                    gear_category: cat.clone(),
                    config_id: entry.item_id,
                    level: entry.level,
                    rank: entry.rank,
                    locked: false,
                    equipped_character_id: None,
                    main_stats: entry.main_stats.clone(),
                    sub_stats: entry.sub_stats.clone(),
                };
                Some(gear_to_item_info(&g, entry.slot_index))
            } else {
                let tag = stack_tag(catalog, entry.item_id);
                if tag == pb::EBagItemTag::Pet {
                    return None;
                }
                let item = if tag == pb::EBagItemTag::TreasureMap {
                    pb::item_info::Item::Treasure(pb::TreasureInstance {
                        item_id: entry.item_id,
                        instance_id: super::item_ops::treasure_map_instance_id(
                            entry.item_id,
                            entry.slot_index.saturating_add(900_000),
                        ),
                        scene_id: 0,
                        gather_point_index: 0,
                        life_gather_point_index: 0,
                    })
                } else {
                    pb::item_info::Item::BaseItem(pb::BaseItem {
                        item_id: entry.item_id,
                        num: entry.count,
                    })
                };
                Some(pb::ItemInfo {
                    item_id: entry.item_id,
                    item_tag: tag as i32,
                    is_new: false,
                    temp_pack_index: entry.slot_index,
                    item: Some(item),
                })
            }
        })
        .collect();
    pb::TempPack {
        max_size,
        item_infos,
    }
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}

// Keep unused imports clean in release builds
#[allow(dead_code)]
fn _unused_helpers_check() -> (i32, BTreeSet<u32>, Value) {
    (FAIL, BTreeSet::new(), json!({}))
}
