use crate::{
    ServiceError,
    ports::{HandlerOutput, OutboundCommand, Repository, StoreError},
    state::Gear,
    treasure_maps::{TreasureMap, place_maps},
};
use lh_catalog::Catalog;
use lh_domain::{DomainError, progress_fact::spending_condition, progression::apply_player_exp};
use lh_proto::pb::{self, EBagItemTag as Tag, item_info::Item};
use lh_types::{MsgId, PlayerId};
use serde_json::{Value, json};
use std::future::Future;

pub const OK: i32 = pb::StatusCode::Ok as i32;
pub const FAIL: i32 = pb::StatusCode::Fail as i32;
pub const BAD_REQ: i32 = pb::StatusCode::BadReq as i32;

pub const ITEM_PLAYER_EXP: u32 = 1;
pub const ITEM_VITALITY: u32 = 10;
pub const ITEM_ENERGY: u32 = 11;
pub const ITEM_GOLD: u32 = 101;
pub const ITEM_STARSTONE: u32 = 102;
pub const ITEM_GAME_COIN: u32 = 117;
pub const ITEM_DAILY_POINT: u32 = 124;
pub const ITEM_DYE_STUFF: u32 = 401;

#[derive(Clone, Debug)]
pub struct NewGear {
    pub gear_category: String,
    pub config_id: u32,
    pub level: u32,
    pub rank: u32,
    pub main_stats: Value,
    pub sub_stats: Value,
}

impl NewGear {
    pub(crate) fn level_one_weapon(catalog: &Catalog, weapon_id: u32) -> Result<Self, StoreError> {
        Self::from_catalog_with_profile(
            catalog,
            weapon_id,
            2,
            1,
            u64::from(weapon_id),
            lh_catalog::GearRollProfile::StaminaFarm,
        )
    }

    pub(crate) fn level_one_armor(catalog: &Catalog, armor_id: u32) -> Result<Self, StoreError> {
        Self::from_catalog_with_profile(
            catalog,
            armor_id,
            3,
            1,
            u64::from(armor_id),
            lh_catalog::GearRollProfile::StaminaFarm,
        )
    }

    fn from_catalog_with_profile(
        catalog: &Catalog,
        item_id: u32,
        tag: i32,
        level: u32,
        seed: u64,
        profile: lh_catalog::GearRollProfile,
    ) -> Result<Self, StoreError> {
        if !catalog.item_is_released(item_id) {
            return Err(StoreError::MissingConfig);
        }
        let (category, rank, template) = match tag {
            2 => (
                "weapon",
                1,
                catalog.scaled_weapon_template_with_profile(item_id, level, seed, profile),
            ),
            3 => (
                "armor",
                0,
                catalog.scaled_armor_template_with_profile(item_id, level, seed, profile),
            ),
            _ => return Err(StoreError::MissingConfig),
        };
        let template = template.ok_or(StoreError::MissingConfig)?;
        Ok(Self {
            gear_category: category.into(),
            config_id: item_id,
            level: template.level,
            rank,
            main_stats: template.main_stats,
            sub_stats: template.sub_stats,
        })
    }
}

#[allow(dead_code)]
pub(crate) fn build_scaled_gear(
    catalog: &Catalog,
    item_id: u32,
    min_level: u32,
    max_level: u32,
    seed: u64,
) -> Result<Option<NewGear>, StoreError> {
    build_scaled_gear_with_profile(
        catalog,
        item_id,
        min_level,
        max_level,
        seed,
        lh_catalog::GearRollProfile::StaminaFarm,
    )
}

pub(crate) fn build_scaled_gear_with_profile(
    catalog: &Catalog,
    item_id: u32,
    min_level: u32,
    max_level: u32,
    seed: u64,
    profile: lh_catalog::GearRollProfile,
) -> Result<Option<NewGear>, StoreError> {
    let span = max_level.saturating_sub(min_level).saturating_add(1).max(1);
    let target_lv =
        min_level.saturating_add(u32::try_from((seed >> 3) % u64::from(span)).unwrap_or(0));
    match catalog.item_tag(item_id) {
        Some(2) if catalog.is_valid_drop_weapon(item_id) => {
            NewGear::from_catalog_with_profile(catalog, item_id, 2, target_lv, seed, profile)
                .map(Some)
        }
        Some(3) if catalog.is_valid_drop_armor(item_id) => {
            NewGear::from_catalog_with_profile(catalog, item_id, 3, target_lv, seed, profile)
                .map(Some)
        }
        Some(2 | 3) => Err(StoreError::MissingConfig),
        _ => Ok(None),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NewCharacter<'a> {
    pub character_id: u32,
    pub max_level: u32,
    pub hair: u32,
    pub clothes: u32,
    pub hat: u32,
    pub orn: u32,
    pub skills: &'a [u32],
}

pub trait BatchInventoryRepository: Repository {
    fn owns_reward_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn stackable_balance(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;

    /// Pieces of this furniture that are placed in the garden or in hand.
    fn furniture_in_use(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;

    /// Adjusts stackable balance by `delta`. Returns `Ok(None)` if a deduction would go below zero.
    fn adjust_stackable(
        &mut self,
        player: PlayerId,
        item_id: u32,
        bag_tab: u32,
        delta: i64,
    ) -> impl Future<Output = Result<Option<i64>, StoreError>> + Send;

    /// Placed treasure maps, oldest first.
    fn treasure_maps(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<TreasureMap>, StoreError>> + Send;

    fn add_treasure_map(
        &mut self,
        player: PlayerId,
        item_id: u32,
        scene_id: u32,
        point_index: u32,
    ) -> impl Future<Output = Result<TreasureMap, StoreError>> + Send;

    fn remove_treasure_map(
        &mut self,
        player: PlayerId,
        instance_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The status of every quest the player has met.
    fn quest_statuses(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<std::collections::BTreeMap<u32, i32>, StoreError>> + Send;

    /// Remembers that this transaction spent an item that quests count.
    fn note_spent(&mut self, player: PlayerId, item_id: u32, amount: i64);

    /// Hands over what `note_spent` collected for this player, once.
    fn take_spent(&mut self, player: PlayerId) -> Vec<(u32, i64)>;

    fn player_level_and_exp(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(u32, u32), StoreError>> + Send;

    fn set_player_level_and_exp(
        &mut self,
        player: PlayerId,
        level: u32,
        exp: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn insert_instanced_gear(
        &mut self,
        player: PlayerId,
        gear: &NewGear,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn owns_fashion(
        &mut self,
        player: PlayerId,
        fashion_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn outfit_dye_plans(
        &mut self,
        player: PlayerId,
        outfit: u32,
    ) -> impl Future<
        Output = Result<
            Vec<crate::handlers::fashion_and_appearance::FashionDyeSchemeRow>,
            StoreError,
        >,
    > + Send;

    fn grant_fashion(
        &mut self,
        player: PlayerId,
        fashion_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn grant_head(
        &mut self,
        player: PlayerId,
        head_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn grant_unlock_function(
        &mut self,
        player: PlayerId,
        function_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn grant_character(
        &mut self,
        player: PlayerId,
        character: &NewCharacter<'_>,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn grant_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
    ) -> impl Future<Output = Result<(u32, u32), StoreError>> + Send;
}

#[derive(Default)]
pub struct GrantOutcome {
    pub details: Vec<pb::ItemDetail>,
    pub pack_items: Vec<pb::ItemDetail>,
    pub clear_temp_pack: bool,
    pub new_unlock_functions: Vec<u32>,
    pub player_level_exp: Option<(u32, u32)>,
    pub unlocked_actions: Vec<u32>,
    pub unlocked_chat_emotions: Vec<u32>,
}

impl GrantOutcome {
    pub fn merge(&mut self, other: GrantOutcome) {
        self.details.extend(other.details);
        self.pack_items.extend(other.pack_items);
        self.clear_temp_pack |= other.clear_temp_pack;
        for id in other.new_unlock_functions {
            if !self.new_unlock_functions.contains(&id) {
                self.new_unlock_functions.push(id);
            }
        }
        if other.player_level_exp.is_some() {
            self.player_level_exp = other.player_level_exp;
        }
        for id in other.unlocked_actions {
            if !self.unlocked_actions.contains(&id) {
                self.unlocked_actions.push(id);
            }
        }
        for id in other.unlocked_chat_emotions {
            if !self.unlocked_chat_emotions.contains(&id) {
                self.unlocked_chat_emotions.push(id);
            }
        }
    }
}

pub fn stack_tag(catalog: &Catalog, item_id: u32) -> Tag {
    catalog
        .item_tag(item_id)
        .and_then(|tag| Tag::try_from(tag).ok())
        .unwrap_or_default()
}

pub fn stack_detail(catalog: &Catalog, item_id: u32, num: i64) -> pb::ItemDetail {
    let tag = stack_tag(catalog, item_id);
    // Only for display: a map of the bag has a number and a place of its own.
    if tag == Tag::TreasureMap {
        return treasure_map_detail(TreasureMap {
            instance_id: 0,
            item_id,
            scene_id: 0,
            point_index: 0,
        });
    }
    pb::ItemDetail {
        main_item: Some(pb::ItemInfo {
            item_id,
            item_tag: tag as i32,
            is_new: false,
            temp_pack_index: 0,
            item: Some(Item::BaseItem(pb::BaseItem { item_id, num })),
        }),
        ..Default::default()
    }
}

/// A map in the adventure bag. It gets its number and its place once it reaches the real bag.
pub fn unplaced_treasure_map(item_id: u32, slot_index: u32) -> Item {
    /// Far above the numbers that the store gives to placed maps.
    const FIRST: u32 = 1_000_000_000;
    Item::Treasure(pb::TreasureInstance {
        item_id,
        instance_id: FIRST.saturating_add(slot_index),
        ..Default::default()
    })
}

pub fn treasure_map_detail(map: TreasureMap) -> pb::ItemDetail {
    pb::ItemDetail {
        main_item: Some(pb::ItemInfo {
            item_id: map.item_id,
            item_tag: Tag::TreasureMap as i32,
            is_new: false,
            temp_pack_index: 0,
            item: Some(Item::Treasure(pb::TreasureInstance {
                item_id: map.item_id,
                instance_id: map.instance_id,
                scene_id: map.scene_id,
                // Every scene has a single grid of points, and the client does not read this.
                gather_point_index: 0,
                life_gather_point_index: map.point_index,
            })),
        }),
        ..Default::default()
    }
}

pub fn gear_to_item_detail(gear: &Gear) -> pb::ItemDetail {
    let info = gear_to_item_info(gear, 0);
    pb::ItemDetail {
        main_item: Some(info),
        ..Default::default()
    }
}

pub fn gear_to_item_info(gear: &Gear, temp_pack_index: u32) -> pb::ItemInfo {
    let cfg = gear.config_id;
    let inst = gear.instance_id;
    let wearer_id = gear.equipped_character_id.unwrap_or_default();
    let (tag, item) = match gear.gear_category.to_ascii_lowercase().as_str() {
        "poster" => (
            Tag::Poster,
            Item::Poster(pb::PosterInstance {
                poster_id: cfg,
                instance_id: inst,
                wearer_id,
                star: gear.rank,
            }),
        ),
        "weapon" => (Tag::Weapon, Item::Weapon(gear_to_weapon(gear))),
        "armor" => (Tag::Armor, Item::Armor(gear_to_armor(gear))),
        _ => (
            Tag::None,
            Item::BaseItem(pb::BaseItem {
                item_id: cfg,
                num: 1,
            }),
        ),
    };
    pb::ItemInfo {
        item_id: cfg,
        item_tag: tag as i32,
        is_new: false,
        temp_pack_index,
        item: Some(item),
    }
}

pub fn gear_to_weapon(gear: &Gear) -> pb::WeaponInstance {
    let stat = |name: &str| {
        gear.main_stats
            .get(name)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or_default()
    };
    pb::WeaponInstance {
        weapon_id: gear.config_id,
        instance_id: gear.instance_id,
        attack: stat("attack"),
        damage_balance: stat("damage_balance"),
        critical_ratio: stat("critical_ratio"),
        random_property: random_properties(&gear.sub_stats),
        wearer_id: gear.equipped_character_id.unwrap_or_default(),
        level: gear.level.max(1),
        strength_level: stat("strength_level"),
        strength_exp: stat("strength_exp"),
        star: gear.rank,
        inscription1: stat("inscription1"),
        durability: stat("durability"),
        property_index: stat("property_index"),
        is_lock: gear.locked,
    }
}

pub fn gear_to_armor(gear: &Gear) -> pb::ArmorInstance {
    let stat = |name: &str| {
        gear.main_stats
            .get(name)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or_default()
    };
    pb::ArmorInstance {
        armor_id: gear.config_id,
        instance_id: gear.instance_id,
        main_property_type: gear
            .main_stats
            .get("main_property_type")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or_default(),
        main_property_val: stat("main_property_val"),
        random_property: random_properties(&gear.sub_stats),
        wearer_id: gear.equipped_character_id.unwrap_or_default(),
        level: gear.level.max(1),
        strength_level: stat("strength_level"),
        strength_exp: stat("strength_exp"),
        property_index: stat("property_index"),
        is_lock: gear.locked,
    }
}

pub fn gear_to_poster(gear: &Gear) -> pb::PosterInstance {
    pb::PosterInstance {
        poster_id: gear.config_id,
        instance_id: gear.instance_id,
        wearer_id: gear.equipped_character_id.unwrap_or_default(),
        star: gear.rank,
    }
}

fn random_properties(stats: &Value) -> Vec<pb::RandomProperty> {
    stats
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some(pb::RandomProperty {
                property_type: i32::try_from(row.get("property_type")?.as_i64()?).ok()?,
                value: u32::try_from(row.get("value")?.as_u64()?).ok()?,
            })
        })
        .collect()
}

pub async fn spend_stackable(
    tx: &mut impl BatchInventoryRepository,
    player: PlayerId,
    item_id: u32,
    amount: i64,
) -> Result<i64, ServiceError> {
    if amount < 0 {
        return Err(DomainError::InvalidInput.into());
    }
    if amount == 0 {
        return Ok(tx.stackable_balance(player, item_id).await?);
    }
    let balance = tx
        .adjust_stackable(player, item_id, 1, -amount)
        .await?
        .ok_or(DomainError::InsufficientItems)?;
    // Every price in the game is paid here, so no handler has to report what it spent.
    if spending_condition(item_id).is_some() {
        tx.note_spent(player, item_id, amount);
    }
    Ok(balance)
}

#[derive(Default)]
pub(crate) struct InventoryDebits(std::collections::BTreeMap<u32, i64>);

impl InventoryDebits {
    pub(crate) async fn spend(
        &mut self,
        tx: &mut impl BatchInventoryRepository,
        player: PlayerId,
        item_id: u32,
        amount: i64,
    ) -> Result<(), ServiceError> {
        let balance = spend_stackable(tx, player, item_id, amount).await?;
        if amount > 0 {
            self.0.insert(item_id, balance);
        }
        Ok(())
    }

    pub(crate) fn details(&self, catalog: &Catalog) -> Vec<pb::ItemDetail> {
        self.0
            .iter()
            // A map has no total: the client would add this one to the bag.
            .filter(|&(&id, _)| stack_tag(catalog, id) != Tag::TreasureMap)
            .map(|(&id, &balance)| stack_detail(catalog, id, balance))
            .collect()
    }

    pub(crate) fn omit(&mut self, item_id: u32) {
        self.0.remove(&item_id);
    }

    pub(crate) fn push_notice(&self, output: &mut HandlerOutput, catalog: &Catalog) {
        push_pack_notice(output, self.details(catalog), false);
    }

    pub(crate) fn push_with_grants(
        &self,
        output: &mut HandlerOutput,
        catalog: &Catalog,
        mut grant: GrantOutcome,
    ) {
        // The grant writes follow the debits in the same transaction.
        grant.pack_items.splice(..0, self.details(catalog));
        push_grant_notices(output, &grant);
    }
}

/// The items of a reward id, or `None` when it has nothing for this player: its pool is missing, or
/// no entry fits their level and what they own.
///
/// A claim marks the player as paid in the same transaction and must answer `None` with
/// `MissingConfig`, which takes the mark back. This is a safeguard, not a case players meet: in the
/// pinned game data every reward of a claim has something to give at every level, except one badge
/// its makers left as a test. The test `every_reward_named_by_the_data_can_be_paid` checks that.
pub(crate) async fn resolve_reward(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    reward_id: u32,
    level: u32,
) -> Result<Option<Vec<(u32, u32)>>, ServiceError> {
    let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
    resolve_reward_seeded(tx, catalog, player, reward_id, level, seed).await
}

pub(crate) async fn resolve_reward_seeded(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    reward_id: u32,
    level: u32,
    seed: u64,
) -> Result<Option<Vec<(u32, u32)>>, ServiceError> {
    if matches!(reward_id, 0 | 999_999_999) {
        return Ok(Some(Vec::new()));
    }
    let Some(specs) = catalog.reward_specs(catalog.reward_reference(reward_id), level) else {
        return Ok(None);
    };
    let mut ownership = std::collections::BTreeMap::new();
    let mut items = Vec::new();
    for (index, spec) in specs.into_iter().enumerate() {
        // LocalRules::RewardOwnershipV1 (L). The five-item lists contain
        // alternative variants of one weapon, not five independent costs.
        let mut eligible = spec.need_items.is_empty();
        for id in &spec.need_items {
            let owned = match ownership.entry(*id) {
                std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    *entry.insert(tx.owns_reward_item(player, *id).await?)
                }
            };
            if owned {
                eligible = true;
                break;
            }
        }
        if eligible {
            let count = spec.amount(lh_catalog::reward_entropy(seed, index));
            if count > 0 {
                items.push((spec.item_id, count));
            }
        }
    }
    Ok((!items.is_empty()).then_some(items))
}

pub(crate) async fn grant_gear(
    tx: &mut impl BatchInventoryRepository,
    player: PlayerId,
    gear: &NewGear,
    out: &mut GrantOutcome,
) -> Result<(), StoreError> {
    let instance_id = tx.insert_instanced_gear(player, gear).await?;
    let detail = gear_to_item_detail(&Gear {
        instance_id,
        gear_category: gear.gear_category.clone(),
        config_id: gear.config_id,
        level: gear.level.max(1),
        rank: gear.rank,
        locked: false,
        equipped_character_id: None,
        main_stats: gear.main_stats.clone(),
        sub_stats: gear.sub_stats.clone(),
    });
    out.details.push(detail.clone());
    out.pack_items.push(detail);
    Ok(())
}

pub async fn grant_items(
    tx: &mut impl BatchInventoryRepository,
    catalog: &Catalog,
    player: PlayerId,
    items: &[(u32, u32)],
) -> Result<GrantOutcome, ServiceError> {
    if items.iter().any(|&(id, _)| !catalog.item_is_released(id)) {
        return Err(StoreError::MissingConfig.into());
    }
    let mut out = GrantOutcome::default();
    for &(item_id, count) in items {
        if item_id == 0 || count == 0 {
            continue;
        }
        if item_id == ITEM_PLAYER_EXP {
            let (cur_lv, cur_exp) = tx.player_level_and_exp(player).await?;
            let max_lv = catalog.global_config_u32("Player_Level_Max").unwrap_or(50);
            let (new_lv, new_exp) =
                apply_player_exp(cur_lv, cur_exp, u64::from(count), max_lv, |lv| {
                    catalog
                        .player_level_row(lv)
                        .and_then(|r| r.get("need_exp"))
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                });
            tx.set_player_level_and_exp(player, new_lv, new_exp).await?;
            out.player_level_exp = Some((new_lv, new_exp));
            let detail = stack_detail(catalog, item_id, i64::from(count));
            out.details.push(detail);
            continue;
        }
        let tag = catalog.item_tag(item_id).unwrap_or(0);
        if tag != 56 {
            for action_id in catalog.action_ids_for_item(item_id) {
                if !out.unlocked_actions.contains(&action_id) {
                    out.unlocked_actions.push(action_id);
                }
            }
            if catalog.is_chat_emotion_item(item_id)
                && !out.unlocked_chat_emotions.contains(&item_id)
            {
                out.unlocked_chat_emotions.push(item_id);
            }
        }
        match tag {
            // Weapon
            2 => {
                let gear = NewGear::level_one_weapon(catalog, item_id)?;
                for _ in 0..count {
                    grant_gear(tx, player, &gear, &mut out).await?;
                }
            }
            // Armor
            3 => {
                let gear = NewGear::level_one_armor(catalog, item_id)?;
                for _ in 0..count {
                    grant_gear(tx, player, &gear, &mut out).await?;
                }
            }
            // Poster
            5 => {
                for _ in 0..count {
                    let gear = NewGear {
                        gear_category: "poster".into(),
                        config_id: item_id,
                        level: 1,
                        rank: 1,
                        main_stats: json!({}),
                        sub_stats: json!([]),
                    };
                    let instance_id = tx.insert_instanced_gear(player, &gear).await?;
                    let g = Gear {
                        instance_id,
                        gear_category: gear.gear_category,
                        config_id: gear.config_id,
                        level: gear.level.max(1),
                        rank: gear.rank,
                        locked: false,
                        equipped_character_id: None,
                        main_stats: gear.main_stats,
                        sub_stats: gear.sub_stats,
                    };
                    let detail = gear_to_item_detail(&g);
                    out.details.push(detail.clone());
                    out.pack_items.push(detail);
                }
            }
            // Character Card
            7 => {
                let (max_level, hair, clothes, hat, orn, skills) =
                    crate::character_projection::default_character_setup(catalog, item_id);
                let nc = NewCharacter {
                    character_id: item_id,
                    max_level,
                    hair,
                    clothes,
                    hat,
                    orn,
                    skills: &skills,
                };
                if tx.grant_character(player, &nc).await? {
                    let mut seen_fashions = std::collections::BTreeSet::new();
                    for fid in [nc.hat, nc.hair, nc.clothes, nc.orn] {
                        if fid != 0 && seen_fashions.insert(fid) {
                            let _ = tx.grant_fashion(player, fid).await?;
                            out.pack_items.push(pb::ItemDetail {
                                main_item: Some(pb::ItemInfo {
                                    item_id: fid,
                                    item_tag: Tag::Fashion as i32,
                                    is_new: false,
                                    temp_pack_index: 0,
                                    item: Some(Item::Outfit(pb::Outfit {
                                        outfit_id: fid,
                                        dye_schemes: tx
                                            .outfit_dye_plans(player, fid)
                                            .await?
                                            .iter()
                                            .map(crate::character_projection::dye_scheme_to_wire)
                                            .collect(),
                                    })),
                                }),
                                ..Default::default()
                            });
                        }
                    }
                    let char_info = pb::ItemInfo {
                        item_id,
                        item_tag: Tag::Card as i32,
                        is_new: true,
                        temp_pack_index: 0,
                        item: Some(Item::Character(
                            crate::character_projection::new_character_wire(
                                item_id, max_level, hat, hair, clothes, orn, &skills,
                            ),
                        )),
                    };
                    let detail = pb::ItemDetail {
                        main_item: Some(char_info),
                        extra_quality: catalog.item_quality(item_id).unwrap_or(3),
                        ..Default::default()
                    };
                    out.details.push(detail.clone());
                    out.pack_items.push(detail);
                }
            }
            // Head
            20 => {
                let head_id = catalog.item_relate_id(item_id).unwrap_or(item_id);
                let _ = tx.grant_head(player, head_id).await?;
                let new_total = tx
                    .adjust_stackable(player, item_id, 1, i64::from(count))
                    .await?
                    .unwrap_or(i64::from(count));
                out.details
                    .push(stack_detail(catalog, item_id, i64::from(count)));
                out.pack_items
                    .push(stack_detail(catalog, item_id, new_total));
            }
            // Fashion
            21 => {
                let fashion_id = catalog.item_relate_id(item_id).unwrap_or(item_id);
                let _ = tx.grant_fashion(player, fashion_id).await?;
                let detail = pb::ItemDetail {
                    main_item: Some(pb::ItemInfo {
                        item_id,
                        item_tag: Tag::Fashion as i32,
                        is_new: false,
                        temp_pack_index: 0,
                        item: Some(Item::Outfit(pb::Outfit {
                            outfit_id: fashion_id,
                            dye_schemes: tx
                                .outfit_dye_plans(player, fashion_id)
                                .await?
                                .iter()
                                .map(crate::character_projection::dye_scheme_to_wire)
                                .collect(),
                        })),
                    }),
                    ..Default::default()
                };
                out.details.push(detail.clone());
                out.pack_items.push(detail);
            }
            // Inscription (tag 17): belongs to Weapon UI tab (new_u_i_tag == 2).
            // Never insert into player_items_stackable or emit Item::BaseItem.
            17 => {
                let inscription_id = catalog.item_relate_id(item_id).unwrap_or(item_id);
                if !catalog.rows("Inscription", "inscription").is_empty()
                    && catalog.inscription_row(inscription_id).is_none()
                {
                    continue;
                }
                let (level, weapon_instance_id) =
                    tx.grant_inscription(player, inscription_id).await?;
                let detail = pb::ItemDetail {
                    main_item: Some(pb::ItemInfo {
                        item_id,
                        item_tag: Tag::Inscription as i32,
                        is_new: false,
                        temp_pack_index: 0,
                        item: Some(Item::Inscription(pb::Inscription {
                            inscription_id,
                            level: level.max(1),
                            weapon_instance_id,
                        })),
                    }),
                    ..Default::default()
                };
                out.details.push(detail.clone());
                out.pack_items.push(detail);
            }
            // UnlockItem (D7: strictly tag 22)
            22 => {
                if catalog.is_unlock_token(item_id)
                    && tx.grant_unlock_function(player, item_id).await?
                {
                    out.new_unlock_functions.push(item_id);
                }
                let new_total = tx
                    .adjust_stackable(player, item_id, 1, i64::from(count))
                    .await?
                    .unwrap_or(i64::from(count));
                out.details
                    .push(stack_detail(catalog, item_id, i64::from(count)));
                out.pack_items
                    .push(stack_detail(catalog, item_id, new_total));
            }
            // TreasureMap: E1 BagModel stores Item::BaseItem into TreasureMapMap[0] = null -> NRE.
            // Persist count in stackables, and project each map copy as a distinct TreasureInstance.
            53 => {
                tx.adjust_stackable(player, item_id, 1, i64::from(count))
                    .await?;
                for map in place_maps(tx, catalog, player, item_id).await? {
                    let detail = treasure_map_detail(map);
                    out.details.push(detail.clone());
                    out.pack_items.push(detail);
                }
            }
            // Pet: instanced via companions::insert_pet_tx; never emit BaseItem into PetMap[0] = null.
            56 => {}
            // Stackables (currency, materials, fragments, etc.)
            _ => {
                let mut new_total = tx
                    .adjust_stackable(player, item_id, 1, i64::from(count))
                    .await?
                    .unwrap_or(i64::from(count));
                if catalog.home_item_row(item_id).is_some() {
                    // The client expects the total owned, including furniture in use.
                    new_total += tx.furniture_in_use(player, item_id).await?;
                }
                out.details
                    .push(stack_detail(catalog, item_id, i64::from(count)));
                out.pack_items
                    .push(stack_detail(catalog, item_id, new_total));
            }
        }
    }
    Ok(out)
}

pub fn item_received_events(grant: &GrantOutcome) -> Vec<lh_domain::progress_fact::ProgressEvent> {
    let mut counts = std::collections::BTreeMap::<u32, u32>::new();
    for detail in &grant.details {
        let Some(main) = detail.main_item.as_ref() else {
            continue;
        };
        if main.item_id == 0 {
            continue;
        }
        let qty = match &main.item {
            Some(Item::BaseItem(base)) => {
                if base.num <= 0 {
                    continue;
                }
                u32::try_from(base.num).unwrap_or(u32::MAX)
            }
            _ => 1,
        };
        if qty > 0 {
            counts
                .entry(main.item_id)
                .and_modify(|v| *v = v.saturating_add(qty))
                .or_insert(qty);
        }
    }
    counts
        .into_iter()
        .map(
            |(item_id, quantity)| lh_domain::progress_fact::ProgressEvent::ItemReceived {
                item_id,
                quantity,
            },
        )
        .collect()
}

pub fn push_grant_notices(output: &mut crate::ports::HandlerOutput, grant: &GrantOutcome) {
    use crate::ports::NoticeSink;
    use lh_proto::commands as cmd;
    use prost::Message;

    push_pack_notice(output, grant.pack_items.clone(), grant.clear_temp_pack);
    if !grant.new_unlock_functions.is_empty() {
        output.push_notice(
            cmd::PLAYER_UNLOCK_FUNCTION_NOTICE,
            pb::PlayerUnlockFunctionNotice {
                status: OK,
                unlock_functions: grant.new_unlock_functions.clone(),
            }
            .encode_to_vec(),
        );
    }
    if let Some((level, exp)) = grant.player_level_exp {
        output.push_notice(
            cmd::PLAYER_LEVEL_EXP_NOTICE,
            pb::PlayerLevelExpNotice {
                status: OK,
                level,
                exp,
            }
            .encode_to_vec(),
        );
    }
    if !grant.unlocked_actions.is_empty() {
        output.push_notice(
            cmd::ACHIEVE_ACTION_UN_LOCK_NOTICE,
            pb::AchieveActionUnLockNotice {
                status: OK,
                action_id_lst: grant.unlocked_actions.clone(),
                ..Default::default()
            }
            .encode_to_vec(),
        );
    }
    if !grant.unlocked_chat_emotions.is_empty() {
        output.push_notice(
            cmd::CHAT_UN_LOCK_EXPRESSION_NOTICE,
            pb::ChatUnLockExpressionNotice {
                status: OK,
                expression_id: grant.unlocked_chat_emotions.clone(),
            }
            .encode_to_vec(),
        );
    }
}

pub(crate) fn push_pack_notice(
    output: &mut HandlerOutput,
    mut items: Vec<pb::ItemDetail>,
    clear_temp_pack: bool,
) {
    use crate::ports::NoticeSink;
    use prost::Message;

    if items.is_empty() && !clear_temp_pack {
        return;
    }
    // Keep the last absolute count for each stack. Instances retain their identities.
    let mut stacks = std::collections::BTreeSet::new();
    items.reverse();
    items.retain(|detail| {
        let pack_type = detail.pack_type;
        match detail
            .main_item
            .as_ref()
            .and_then(|info| info.item.as_ref().map(|item| (info.temp_pack_index, item)))
        {
            Some((slot_idx, Item::BaseItem(stack))) => {
                stacks.insert((pack_type, slot_idx, stack.item_id))
            }
            _ => true,
        }
    });
    items.reverse();
    if !items.is_empty() {
        output.push_notice(
            lh_proto::commands::PACK_NOTICE,
            pb::PackNotice {
                status: OK,
                items,
                temp_pack_max_size: 0,
                is_clear_temp_pack: false,
            }
            .encode_to_vec(),
        );
    }
    if clear_temp_pack {
        output.push_notice(
            lh_proto::commands::PACK_NOTICE,
            pb::PackNotice {
                status: OK,
                items: Vec::new(),
                temp_pack_max_size: 0,
                is_clear_temp_pack: true,
            }
            .encode_to_vec(),
        );
    }
}

pub fn map_status(err: &ServiceError) -> i32 {
    use pb::StatusCode::*;
    match err {
        ServiceError::DungeonReward(_) => CfgNotFound as i32,
        ServiceError::Domain(DomainError::InsufficientItems)
        | ServiceError::Store(StoreError::InsufficientFurniture) => ItemNotEnough as i32,
        ServiceError::Domain(DomainError::LimitReached) => Fail as i32,
        ServiceError::Store(StoreError::FurnitureLimit) => FurnitureNumLimit as i32,
        ServiceError::Domain(DomainError::TempPackFull) => TempPackIsFull as i32,
        ServiceError::Domain(DomainError::AlreadyClaimed) => AlreadyGotReward as i32,
        ServiceError::Domain(
            DomainError::NotEligible
            | DomainError::EquipLocked
            | DomainError::EquipInUse
            | DomainError::MaxLevelReached,
        ) => Fail as i32,
        ServiceError::Domain(
            DomainError::InvalidInput
            | DomainError::DuplicateItem
            | DomainError::Placement
            | DomainError::WorldLevelLocked
            | DomainError::InvalidHideFlag
            | DomainError::AppearanceIneligible,
        )
        | ServiceError::Store(
            StoreError::IdempotencyConflict
            | StoreError::PlacementConflict
            | StoreError::InvalidSceneRequest,
        ) => BadReq as i32,
        ServiceError::Domain(DomainError::MissingConfig)
        | ServiceError::Store(StoreError::MissingConfig) => CfgNotFound as i32,
        ServiceError::Domain(DomainError::CharacterNotFound) => CharNotExist as i32,
        ServiceError::Store(StoreError::MissingPlayer) => PlayerNotFound as i32,
        _ => SysErr as i32,
    }
}

pub fn map_limit_or_status(err: &ServiceError, limit_code: pb::StatusCode) -> i32 {
    if matches!(err, ServiceError::Domain(DomainError::LimitReached)) {
        limit_code as i32
    } else {
        map_status(err)
    }
}

pub(crate) fn reply_bytes(msg_id: MsgId, status: i32, payload: Vec<u8>) -> HandlerOutput {
    HandlerOutput::reply(OutboundCommand {
        msg_id,
        status,
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    #[test]
    fn pack_notice_keeps_final_stack_counts_and_zero_balances() {
        let stack = |item_id, num| pb::ItemDetail {
            main_item: Some(pb::ItemInfo {
                item_id,
                item: Some(Item::BaseItem(pb::BaseItem { item_id, num })),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut output = reply_bytes(lh_proto::commands::GACHA_RSP, OK, Vec::new());
        push_pack_notice(
            &mut output,
            vec![stack(101, 0), stack(110, 0), stack(101, 2)],
            false,
        );
        let [notice] = output.notices.as_slice() else {
            panic!("expected one pack notice");
        };
        let pack = pb::PackNotice::decode(notice.payload.as_slice()).unwrap();
        assert_eq!(pack.items, [stack(110, 0), stack(101, 2)]);
    }
}
