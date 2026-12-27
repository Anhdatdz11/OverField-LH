use crate::{
    MutationEffect, ServiceError,
    handlers::{
        economy_and_inventory::TempPackEntry,
        exploration::{
            ExplorationRepository, PendingChestItem, build_pending_chest_items,
            pending_item_to_detail,
        },
        item_ops::{
            GrantOutcome, InventoryDebits, NewGear, gear_to_item_detail, grant_items, stack_tag,
        },
    },
    ports::{Repository, StoreError},
    state::Gear,
};
use lh_catalog::{Catalog, DungeonRule};
use lh_domain::{
    DomainError,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::pb;
use lh_types::PlayerId;
use prost::Message;
use serde_json::json;
use std::{collections::BTreeMap, future::Future};

/// The previous command fingerprint is checked by Repository::claim. Store
/// only the application reply payload, never frame counters or stock notices.
pub trait SettlementReceiptRepository: Repository {
    fn load_scoped_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
        run_id: Option<&str>,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;
    fn save_scoped_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
        run_id: Option<&str>,
        outcome: Vec<u8>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn load_action_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send {
        self.load_scoped_receipt(player, key, None)
    }
    fn save_action_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
        outcome: Vec<u8>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send {
        self.save_scoped_receipt(player, key, None, outcome)
    }
}

pub(crate) async fn replay<R: Message + Default>(
    tx: &mut impl SettlementReceiptRepository,
    player: PlayerId,
    key: &str,
) -> Result<Option<R>, ServiceError> {
    tx.load_action_receipt(player, key)
        .await?
        .map(|bytes| {
            R::decode(bytes.as_slice()).map_err(|err| StoreError::Backend(Box::new(err)).into())
        })
        .transpose()
}

/// Claims a request. `None` means it is new and the caller must run it, then
/// hand its reply to [`record`]. `Some` is the reply of the first delivery:
/// send it as is, with no mutation and no stock notice.
pub(crate) async fn recorded<R: Message + Default>(
    tx: &mut impl SettlementReceiptRepository,
    player: PlayerId,
    key: &str,
    command: &str,
    payload: &[u8],
) -> Result<Option<R>, ServiceError> {
    match tx.claim(player, key, command, payload).await? {
        MutationEffect::Applied => Ok(None),
        MutationEffect::AlreadyApplied => replay(tx, player, key)
            .await?
            .map(Some)
            .ok_or_else(|| DomainError::AlreadyClaimed.into()),
    }
}

/// Stores the reply that [`recorded`] returns if the same request comes back.
/// Must run in the transaction that carries the mutation.
pub(crate) async fn record<R: Message>(
    tx: &mut impl SettlementReceiptRepository,
    player: PlayerId,
    key: &str,
    reply: R,
) -> Result<R, ServiceError> {
    tx.save_action_receipt(player, key, reply.encode_to_vec())
        .await?;
    Ok(reply)
}

pub(crate) async fn replay_run<R: Message + Default>(
    tx: &mut impl SettlementReceiptRepository,
    player: PlayerId,
    key: &str,
    run_id: &str,
) -> Result<R, ServiceError> {
    let bytes = tx
        .load_scoped_receipt(player, key, Some(run_id))
        .await?
        .ok_or(DomainError::AlreadyClaimed)?;
    R::decode(bytes.as_slice()).map_err(|err| StoreError::Backend(Box::new(err)).into())
}

pub(crate) enum LocalRules {
    TrainingRewardV1,
    /// L: selects the eligible same-scene event quest with fewest prior
    /// completions, breaking ties by lowest quest ID, while keeping other
    /// active slots undisturbed.
    #[allow(dead_code)]
    EventRotationV1,
    /// L: uses `successful_probability` plus bounded local campfire / skill bonuses
    /// and deterministic rolls; unverified retail rates/bonuses stay isolated here.
    #[allow(dead_code)]
    LifeCraftOutcomeV1,
    /// L: force-study Starstone acceleration fee (`10` per commenced 30-min block).
    #[allow(dead_code)]
    LifeSkillForceStudyV1,
    /// L: permille `(rate / 1000)` treasure excavation probability rule.
    #[allow(dead_code)]
    TreasureDigV1,
    /// L: restaurant random-pool purchase price (`rate_min` of activity coin).
    #[allow(dead_code)]
    RestaurantBuyCostV1,
    /// L: sandbag box drop generation against `output_ceiling` using catalog `Reward`.
    #[allow(dead_code)]
    SandbagDropV1,
}

impl LocalRules {
    /// One unowned exploration piece (non-set, non-shop, non-Gacha) OR a descending-weight
    /// skill enhancement stone (`1101..1104`, `1201..1204`) at normal frequency (~25%), or
    /// weighted skill stone / gold fallback after the 53-item pool is exhausted.
    pub(crate) async fn hidden_chest_v1(
        tx: &mut impl ExplorationRepository,
        catalog: &Catalog,
        player: PlayerId,
        box_id: u32,
        seed: u64,
    ) -> Result<Vec<(u32, u32)>, ServiceError> {
        let mut candidates = catalog.hidden_chest_pool_v2();
        if !candidates.is_empty() {
            let start = box_id as usize % candidates.len();
            candidates.rotate_left(start);
        }
        let unlocked = tx.load_unlocked_item_ids(player).await?;
        let owned_weapon_fams: std::collections::BTreeSet<(u32, u32)> = unlocked
            .iter()
            .copied()
            .filter(|&id| catalog.weapon_row(id).is_some())
            .map(Catalog::weapon_family_key)
            .collect();
        let mut first_unowned = None;
        for id in candidates {
            let owned = match catalog.item_tag(id) {
                Some(21) => tx.owns_fashion(player, id).await? || unlocked.contains(&id),
                Some(2) => owned_weapon_fams.contains(&Catalog::weapon_family_key(id)),
                _ => unlocked.contains(&id),
            };
            if !owned {
                first_unowned = Some(id);
                break;
            }
        }
        let released_stones: Vec<(u32, u32)> = lh_catalog::HIDDEN_CHEST_SKILL_STONES
            .iter()
            .copied()
            .filter(|&(id, _)| catalog.item_is_released(id))
            .collect();
        if !released_stones.is_empty() {
            // Normal ~25% skill-stone drop rate when unowned exploration pieces remain;
            // always use skill stones once the 53-piece pool is exhausted.
            let roll_stone = first_unowned.is_none() || (seed % 100) < 25;
            if roll_stone {
                let total_w: u64 = released_stones.iter().map(|&(_, w)| u64::from(w)).sum();
                if total_w > 0 {
                    let mut target = (seed >> 8) % total_w;
                    for &(id, w) in &released_stones {
                        let w64 = u64::from(w);
                        if target < w64 {
                            return Ok(vec![(id, 1)]);
                        }
                        target -= w64;
                    }
                }
            }
        }
        if let Some(id) = first_unowned {
            return Ok(vec![(id, 1)]);
        }
        Ok(vec![(101, 1000)])
    }

    /// `[OWNER T112]` Encounter Gift Box (`box_id = 300000` on `is_special` encounters):
    /// 10 Starstone (`102`, `星石`) + 10 Character EXP items (`190` WL1–2 / `191` WL3–4 / `192` WL5).
    /// Policy-isolated from Riddle (W50 catalog `192x10` + fallback RNG) and NormalChest (`L-01`).
    pub(crate) fn encounter_gift_v1(world_level_wire: u32) -> Vec<(u32, u32)> {
        let exp_item = match world_level_wire {
            0..=2 => 190,
            3..=4 => 191,
            _ => 192,
        };
        vec![(102, 10), (exp_item, 10)]
    }

    /// L: preserves the preview-based local policy, without claiming retail odds.
    pub(crate) fn resolve(
        &self,
        catalog: &Catalog,
        rule: &DungeonRule,
        seed: u64,
        owned: &std::collections::BTreeSet<u32>,
    ) -> Result<Vec<PendingChestItem>, ServiceError> {
        let loot = catalog.training_reward_v1(rule, seed, owned)?;
        let mut items = Vec::with_capacity(loot.len());
        for (index, reward) in loot.into_iter().enumerate() {
            // Each piece rolls its own level and stats, even next to a copy of itself. The inverted
            // seed keeps them unrelated to the rolls that picked the piece.
            let seed = lh_catalog::reward_entropy(!seed, index);
            let level = rule.roll_gear_level(seed);
            let (built, _) = build_pending_chest_items(catalog, &[reward], level, level, seed)?;
            if built
                .iter()
                .any(|i| i.gear.as_ref().is_some_and(|g| g.level != level))
            {
                return Err(rule
                    .error(
                        "monster_lv",
                        "gear property range does not cover the reward level",
                    )
                    .into());
            }
            items.extend(built);
        }
        Ok(items)
    }
}

pub(crate) fn scale_cost(cost: Option<(u32, u32)>, rate: u32) -> Option<(u32, u32)> {
    let rate = rate.clamp(1, 3);
    cost.map(|(item_id, num)| (item_id, num.saturating_mul(rate)))
}

/// Entry has no reward delivery but shares the settlement debit and validation.
pub(crate) fn entry_plan(
    rule: lh_catalog::DungeonCostRule,
    dungeon_id: u32,
    rate: u32,
) -> SettlementPlan {
    SettlementPlan {
        source: RewardSource::DungeonEntry { dungeon_id },
        trigger: CostTrigger::Entry,
        delivery: Delivery::None,
        cost: if rule.trigger == lh_catalog::ConsumptionTrigger::Entry {
            scale_cost(rule.cost, rate)
        } else {
            None
        },
    }
}

/// Training rewards go straight to the inventory, so a full adventure bag cannot hold them back.
/// Source: the owner's footage of the original server, where five weapons are received in
/// 高温模拟[VI] and the adventure bag still shows 0%.
pub(crate) fn training_plan(
    rule: &DungeonRule,
    trigger: CostTrigger,
    already_paid: bool,
    rate: u32,
) -> SettlementPlan {
    SettlementPlan {
        source: RewardSource::TrainingRewardV1 {
            dungeon_id: rule.id,
        },
        trigger,
        delivery: Delivery::Inventory,
        cost: if already_paid {
            None
        } else {
            scale_cost(rule.cost, rate)
        },
    }
}

fn temp_detail(catalog: &Catalog, item: &PendingChestItem, slot: u32) -> pb::ItemDetail {
    let mut detail = pending_item_to_detail(catalog, item);
    detail.pack_type = pb::item_detail::PackType::TempPack as i32;
    if let Some(info) = detail.main_item.as_mut() {
        info.temp_pack_index = slot;
    }
    detail
}

#[expect(clippy::type_complexity)]
fn prepare_temp_pack(
    catalog: &Catalog,
    slots: Vec<TempPackEntry>,
    capacity: u32,
    items: &[&PendingChestItem],
) -> Result<
    (
        BTreeMap<u32, TempPackEntry>,
        Vec<pb::ItemDetail>,
        Vec<pb::ItemDetail>,
    ),
    ServiceError,
> {
    let mut slots: BTreeMap<_, _> = slots.into_iter().map(|s| (s.slot_index, s)).collect();
    let mut changed = BTreeMap::new();
    let mut details = Vec::new();
    let mut totals = BTreeMap::new();
    for item in items {
        let gear = item.gear.as_ref();
        let limit = if gear.is_some() {
            1
        } else {
            catalog.item_stack_limit(item.item_id)
        };
        let mut remaining = item.count;
        while remaining > 0 {
            let merge = if gear.is_none() {
                slots
                    .values()
                    .find(|s| {
                        s.slot_index < capacity
                            && s.item_id == item.item_id
                            && s.gear_category.is_none()
                            && s.count < i64::from(limit)
                    })
                    .map(|s| s.slot_index)
            } else {
                None
            };
            let slot = merge
                .or_else(|| (0..capacity).find(|i| !slots.contains_key(i)))
                .ok_or(DomainError::TempPackFull)?;
            let entry = slots.entry(slot).or_insert_with(|| TempPackEntry {
                slot_index: slot,
                item_id: item.item_id,
                item_tag: stack_tag(catalog, item.item_id) as i32,
                count: 0,
                gear_category: gear.map(|g| g.gear_category.clone()),
                level: gear.map_or(1, |g| g.level),
                rank: gear.map_or(0, |g| g.rank),
                main_stats: gear.map_or_else(|| json!({}), |g| g.main_stats.clone()),
                sub_stats: gear.map_or_else(|| json!([]), |g| g.sub_stats.clone()),
            });
            let add = remaining.min(
                u32::try_from(i64::from(limit) - entry.count)
                    .map_err(|_| StoreError::InvalidSceneRequest)?,
            );
            remaining -= add;
            entry.count += i64::from(add);
            let portion = PendingChestItem {
                count: add,
                ..(*item).clone()
            };
            let total = PendingChestItem {
                count: u32::try_from(entry.count).map_err(|_| StoreError::InvalidSceneRequest)?,
                ..portion.clone()
            };
            details.push(temp_detail(catalog, &portion, slot));
            totals.insert(slot, temp_detail(catalog, &total, slot));
            changed.insert(slot, entry.clone());
        }
    }
    Ok((changed, details, totals.into_values().collect()))
}

pub(crate) async fn settle_progress_reward(
    tx: &mut impl ExplorationRepository,
    catalog: &Catalog,
    player: PlayerId,
    claim_id: u32,
    reward_id: u32,
) -> Result<GrantOutcome, ServiceError> {
    let (level, _) = tx.player_level_and_exp(player).await?;
    let items: Vec<_> =
        crate::handlers::item_ops::resolve_reward(tx, catalog, player, reward_id, level)
            .await?
            .ok_or(StoreError::MissingConfig)?
            .into_iter()
            .map(|(item_id, count)| PendingChestItem {
                item_id,
                count,
                gear: None,
            })
            .collect();
    settle_in_tx(
        tx,
        catalog,
        player,
        SettlementPlan {
            source: RewardSource::ProgressClaim { id: claim_id },
            trigger: CostTrigger::ProgressClaim,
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
    .await
}

/// The caller owns BEGIN IMMEDIATE, intent validation and commit. This
/// function validates the entire delivery against that transaction before debit.
pub(crate) async fn settle_in_tx(
    tx: &mut impl ExplorationRepository,
    catalog: &Catalog,
    player: PlayerId,
    plan: SettlementPlan,
    items: &[PendingChestItem],
    debits: &mut InventoryDebits,
) -> Result<GrantOutcome, ServiceError> {
    let invalid = |reason| match plan.source {
        RewardSource::OutfitDye { .. }
        | RewardSource::ProgressClaim { .. }
        | RewardSource::FloorDrop { .. }
        | RewardSource::WorldChest { .. }
        | RewardSource::DungeonCoin { .. }
        | RewardSource::Gameplay { .. }
        | RewardSource::AbilityLevelUp { .. }
        | RewardSource::LifeCraft { .. }
        | RewardSource::LifeSkillStudy { .. }
        | RewardSource::Fishing { .. }
        | RewardSource::TreasureDig { .. }
        | RewardSource::RestaurantOperate { .. }
        | RewardSource::RestaurantQuest { .. }
        | RewardSource::SandbagReward { .. }
        | RewardSource::BattlePassBuyExp { .. }
        | RewardSource::BattlePassLevelReward { .. }
        | RewardSource::BlessTreeUnlock { .. }
        | RewardSource::ExploreQuickFinish { .. }
        | RewardSource::ExploreCollectReward { .. }
        | RewardSource::IntervalClaim { .. }
        | RewardSource::PetRelease { .. } => {
            tracing::warn!(source = ?plan.source, reason, "invalid world payout");
            StoreError::MissingConfig.into()
        }

        RewardSource::TrainingRewardV1 { dungeon_id }
        | RewardSource::CatalogPool { dungeon_id, .. }
        | RewardSource::DungeonEntry { dungeon_id }
        | RewardSource::DungeonChest { dungeon_id } => lh_catalog::DungeonRewardError {
            dungeon_id,
            field: "settlement rewards",
            reason,
        }
        .into(),
        RewardSource::ItemSweep { item_id } => {
            tracing::warn!(item_id, reason, "invalid item sweep settlement");
            StoreError::MissingConfig.into()
        }
        RewardSource::ShopPurchase { shop_id, grid_id } => {
            tracing::warn!(shop_id, grid_id, reason, "invalid shop settlement");
            StoreError::MissingConfig.into()
        }
        RewardSource::ActivityTurntable { activity_id } => {
            tracing::warn!(activity_id, reason, "invalid turntable settlement");
            StoreError::MissingConfig.into()
        }
    };
    if plan.delivery == Delivery::None {
        if !matches!(
            plan.trigger,
            CostTrigger::Entry
                | CostTrigger::OutfitDye
                | CostTrigger::ProgressClaim
                | CostTrigger::AbilityLevelUp
                | CostTrigger::LifeCraft
                | CostTrigger::LifeSkillStudy
                | CostTrigger::TreasureDig
                | CostTrigger::RestaurantOperate
                | CostTrigger::BattlePassBuyExp
                | CostTrigger::BlessTreeUnlock
                | CostTrigger::ExploreQuickFinish
                | CostTrigger::IntervalClaim
                | CostTrigger::ShopPurchase
        ) || !items.is_empty()
        {
            return Err(DomainError::InvalidInput.into());
        }
    } else if items.is_empty()
        || items.iter().any(|i| {
            i.count == 0
                || catalog.item_tag(i.item_id).is_none()
                || !catalog.item_is_released(i.item_id)
        })
    {
        return Err(invalid("empty payout or invalid item"));
    }
    for item in items {
        match (catalog.item_tag(item.item_id), &item.gear) {
            (Some(2), None) => {
                NewGear::level_one_weapon(catalog, item.item_id)?;
            }
            (Some(3), None) => {
                NewGear::level_one_armor(catalog, item.item_id)?;
            }
            (Some(2), Some(gear)) if gear.gear_category == "weapon" && item.count == 1 => (),
            (Some(3), Some(gear)) if gear.gear_category == "armor" && item.count == 1 => (),
            (_, Some(_)) => return Err(invalid("invalid prepared equipment")),
            _ => (),
        }
    }
    if plan.trigger == CostTrigger::ChestPickup
        && plan.delivery != Delivery::BattleBag
        && !matches!(plan.source, RewardSource::TrainingRewardV1 { .. })
    {
        return Err(DomainError::InvalidInput.into());
    }
    let (bag, inventory): (Vec<_>, Vec<_>) = items.iter().partition(|i| {
        plan.delivery == Delivery::BattleBag && catalog.item_in_battle_bag(i.item_id)
    });
    let (changes, details, pack_items) = if bag.is_empty() {
        (BTreeMap::new(), Vec::new(), Vec::new())
    } else {
        let (nodes, pages) = tx.battle_bag_capacity_inputs(player).await?;
        prepare_temp_pack(
            catalog,
            tx.list_temp_pack(player).await?,
            catalog.battle_bag_max_capacity(&nodes, &pages),
            &bag,
        )?
    };
    let mut stack_counts = BTreeMap::<u32, i64>::new();
    for item in &inventory {
        if item.gear.is_none()
            && item.item_id != 1
            && !matches!(catalog.item_tag(item.item_id), Some(2 | 3 | 5 | 21))
        {
            let count = stack_counts.entry(item.item_id).or_default();
            *count = count
                .checked_add(i64::from(item.count))
                .ok_or(DomainError::LimitReached)?;
        }
    }
    for (item, count) in stack_counts {
        let balance = tx.stackable_balance(player, item).await?;
        balance
            .checked_add(count)
            .ok_or(DomainError::LimitReached)?;
    }
    if let Some((id, num)) = plan.cost {
        if num == 0 || catalog.item_tag(id).is_none() {
            return Err(invalid("invalid settlement cost"));
        }
        if tx.stackable_balance(player, id).await? < i64::from(num) {
            return Err(DomainError::InsufficientItems.into());
        }
        debits.spend(tx, player, id, i64::from(num)).await?;
    }
    for entry in changes.values() {
        tx.upsert_temp_pack_slot(player, entry).await?;
    }
    let mut result = GrantOutcome {
        details,
        pack_items,
        ..Default::default()
    };
    for item in inventory {
        if let Some(gear) = &item.gear {
            let new = NewGear {
                gear_category: gear.gear_category.clone(),
                config_id: item.item_id,
                level: gear.level,
                rank: gear.rank,
                main_stats: gear.main_stats.clone(),
                sub_stats: gear.sub_stats.clone(),
            };
            let id = tx.insert_instanced_gear(player, &new).await?;
            let detail = gear_to_item_detail(&Gear {
                instance_id: id,
                gear_category: new.gear_category,
                config_id: new.config_id,
                level: new.level,
                rank: new.rank,
                locked: false,
                equipped_character_id: None,
                main_stats: new.main_stats,
                sub_stats: new.sub_stats,
            });
            result.details.push(detail.clone());
            result.pack_items.push(detail);
        } else {
            let mut grant = grant_items(tx, catalog, player, &[(item.item_id, item.count)]).await?;
            result.details.append(&mut grant.details);
            result.pack_items.append(&mut grant.pack_items);
            result
                .new_unlock_functions
                .append(&mut grant.new_unlock_functions);
            if grant.player_level_exp.is_some() {
                result.player_level_exp = grant.player_level_exp;
            }
        }
    }
    for item in items {
        if item.item_id != 0 {
            tx.record_collected_item(player, item.item_id).await?;
        }
    }
    Ok(result)
}

/// Local play policy L. TeamGameplay supplies the room cost. Completion
/// awards a single stack of 100 gold to each member, atomically.
pub async fn finish_party<S: crate::ports::UnitOfWork>(
    store: &S,
    catalog: &Catalog,
    players: &[u32],
    cost: (u32, u32),
    run_key: &str,
) -> Result<Vec<(u32, Vec<pb::ItemDetail>, Vec<pb::ItemDetail>)>, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = store.begin().await?;
    let mut payouts = Vec::new();
    for &id in players {
        if tx
            .claim(PlayerId(id), run_key, "party_finish", &cost.0.to_le_bytes())
            .await?
            == crate::MutationEffect::AlreadyApplied
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let mut debits = InventoryDebits::default();
        let grant = settle_in_tx(
            &mut tx,
            catalog,
            PlayerId(id),
            SettlementPlan {
                source: RewardSource::Gameplay { reward_id: 101 },
                trigger: CostTrigger::GameplayClaim,
                delivery: Delivery::Inventory,
                cost: Some(cost),
            },
            &[PendingChestItem {
                item_id: 101,
                count: 100,
                gear: None,
            }],
            &mut debits,
        )
        .await?;
        let mut items = debits.details(catalog);
        items.extend(grant.pack_items);
        let receipt = pb::PackNotice {
            status: 1,
            items: items.clone(),
            ..Default::default()
        };
        tx.save_action_receipt(PlayerId(id), run_key, receipt.encode_to_vec())
            .await?;
        payouts.push((id, grant.details, items));
    }
    tx.commit().await?;
    Ok(payouts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, path::PathBuf};
    #[test]
    fn encounter_gift_v1_tiers() {
        assert_eq!(LocalRules::encounter_gift_v1(1), [(102, 10), (190, 10)]);
        assert_eq!(LocalRules::encounter_gift_v1(2), [(102, 10), (190, 10)]);
        assert_eq!(LocalRules::encounter_gift_v1(3), [(102, 10), (191, 10)]);
        assert_eq!(LocalRules::encounter_gift_v1(4), [(102, 10), (191, 10)]);
        assert_eq!(LocalRules::encounter_gift_v1(5), [(102, 10), (192, 10)]);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_training_all_152_resolve() {
        let catalog = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        let nothing = std::collections::BTreeSet::new();
        let everything = catalog
            .rows("Weapon", "weapon")
            .iter()
            .map(|r| r["i_d"].as_u64().unwrap() as u32)
            .collect();
        let mut counts = BTreeMap::new();
        for row in catalog
            .rows("Dungeon", "dungeon")
            .iter()
            .filter(|r| r["is_can_sweep"] == true)
        {
            let id = row["i_d"].as_u64().unwrap() as u32;
            let rule = catalog.dungeon_reward_rule(id).unwrap();
            let (currency, price) = rule.cost.unwrap();
            assert_eq!(currency, 10);
            *counts.entry(price).or_insert(0) += 1;
            let lh_catalog::RewardSpec::TrainingPreview(preview) = rule.reward else {
                panic!("wrong reward source {id}")
            };
            let entries = catalog
                .row("Manual", "manual_show_reward", preview)
                .unwrap()["manual_reward_items"]
                .as_array()
                .unwrap()
                .len();
            // Every other seed owns all weapons, so the ones with a condition are rolled too.
            for seed in 0..entries as u64 {
                let owned = if seed % 2 == 0 { &everything } else { &nothing };
                let items = LocalRules::TrainingRewardV1
                    .resolve(&catalog, &rule, seed, owned)
                    .unwrap_or_else(|e| panic!("{id}: {e}"));
                assert!(!items.is_empty());
                for item in &items {
                    // Whatever can drop also has stats at the rarest level.
                    let (top, _) =
                        build_pending_chest_items(&catalog, &[(item.item_id, 1)], 101, 101, seed)
                            .unwrap();
                    assert_eq!(item.gear.is_some(), top[0].gear.is_some());
                    assert!(top[0].gear.as_ref().is_none_or(|gear| gear.level == 101));
                }
            }
        }
        assert_eq!(counts, BTreeMap::from([(20, 35), (30, 117)]));
    }
}
