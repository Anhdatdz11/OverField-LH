//! Schema v3 state and wire-independent use cases.
use crate::{
    ServiceError, finish,
    handlers::item_ops::{BatchInventoryRepository, spend_stackable},
    ports::{Repository, StoreError, UnitOfWork},
};
use lh_domain::{
    Appearance, Birthday, DomainError, HideFlags, Outfit, Placement, PlayerTags, WorldProgress,
    economy::parse_currency_pair,
};
use lh_types::{PlayerId, PlayerLabel, WorldLevelDb};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, future::Future};

pub struct Account {
    pub player: PlayerId,
    pub banned: bool,
    pub ban_end_time: i64,
}

pub struct GardenAccess {
    pub owner: PlayerId,
    pub is_open: bool,
    pub password_hash: String,
    pub password_expire_time: i64,
}

pub struct Player {
    pub id: PlayerId,
    pub label: PlayerLabel,
    pub name: String,
    pub account_type: u32,
    pub world: WorldProgress,
    pub scene: u32,
    pub channel_id: u32,
    pub channel_label: u32,
    pub level: u32,
    pub exp: u32,
    pub sex: u8,
    pub sign: String,
    pub head_id: u32,
    pub phone_background_id: u32,
    pub phone_case_id: u32,
    pub birthday: String,
    pub is_hide_birthday: bool,
    pub hide_value: HideFlags,
    pub tags: PlayerTags,
    pub create_time_epoch: u32,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Character {
    pub character_id: u32,
    #[serde(default = "one")]
    pub level: u32,
    #[serde(default = "one")]
    pub max_level: u32,
    #[serde(default)]
    pub exp: u32,
    #[serde(default, alias = "star_rank")]
    pub star: u32,
    #[serde(default)]
    pub in_use_equipment_preset_idx: u32,
    #[serde(default)]
    pub in_use_outfit_preset_idx: u32,
    #[serde(default)]
    pub gather_weapon: u32,
    #[serde(default)]
    pub mp_game_weapon: u32,
    #[serde(default)]
    pub is_unlock_payment: bool,
    #[serde(default)]
    pub skills: Vec<Skill>,
    #[serde(default, skip_deserializing)]
    pub outfits: Vec<Outfit>,
    #[serde(default, skip_deserializing)]
    pub equipment: Vec<Equipment>,
    #[serde(default)]
    pub appearance: Option<Appearance>,
}

pub(crate) const fn one() -> u32 {
    1
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Skill {
    pub skill_id: u32,
    pub level: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum EquipmentItem {
    Slotted { slot: i32, instance_id: u32 },
    Id(u32),
}

impl EquipmentItem {
    pub fn instance_id(&self) -> u32 {
        match self {
            Self::Slotted { instance_id, .. } | Self::Id(instance_id) => *instance_id,
        }
    }
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Equipment {
    pub preset_index: u32,
    pub weapon_instance_id: Option<u32>,
    #[serde(default)]
    pub armor_instance_ids: Vec<EquipmentItem>,
    #[serde(default)]
    pub poster_instance_ids: Vec<EquipmentItem>,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Stackable {
    pub item_id: u32,
    pub bag_tab: u32,
    pub count: i64,
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Gear {
    pub instance_id: u32,
    pub gear_category: String,
    pub config_id: u32,
    #[serde(default = "one")]
    pub level: u32,
    #[serde(default)]
    pub rank: u32,
    #[serde(default)]
    pub locked: bool,
    pub equipped_character_id: Option<u32>,
    #[serde(default = "empty_object")]
    pub main_stats: serde_json::Value,
    #[serde(default = "empty_array")]
    pub sub_stats: serde_json::Value,
}

fn empty_object() -> serde_json::Value {
    serde_json::json!({})
}
fn empty_array() -> serde_json::Value {
    serde_json::json!([])
}

#[derive(Debug, Deserialize, PartialEq)]
pub struct Team {
    pub team_index: u32,
    pub is_active: bool,
    pub character_ids: Vec<u32>,
}

#[derive(Debug, PartialEq)]
pub struct Garden {
    pub name: String,
    pub is_open: bool,
    pub like_num: i64,
    pub access_num: i64,
    pub furniture_num: u32,
    pub furniture_limit_num: u32,
    pub password_expire_time: i64,
    pub furniture: Vec<Placement>,
}

pub struct Snapshot {
    pub player: Player,
    pub characters: Vec<Character>,
    pub active_team: Option<Team>,
    pub unlock_function_ids: Vec<u32>,
    pub garden: Option<Garden>,
}

#[derive(Clone, Copy)]
pub enum Cosmetic {
    Head,
    PhoneBackground,
    PhoneCase,
}

pub enum StateChange {
    Cosmetic(Cosmetic, u32),
    World {
        requested: WorldLevelDb,
        unlock: bool,
        required_achieves: Vec<u32>,
        required_flags: Vec<u32>,
    },
    Rename {
        nickname: String,
        birthday: Option<Birthday>,
    },
    ToggleHide(u32),
    ToggleBirthdayVisibility,
    Outfit {
        character_id: u32,
        outfit: Outfit,
    },
    SwitchOutfit {
        character_id: u32,
        preset_index: u32,
    },
    HideOutfit {
        character_id: u32,
        visibility: lh_domain::OutfitVisibility,
    },
    Appearance {
        character_id: u32,
        appearance: Appearance,
        ownership: Vec<AppearanceOwnership>,
    },
}

pub enum AppearanceOwnership {
    Stackable(u32),
    Instanced {
        instance_id: u32,
        templates: std::collections::BTreeSet<u32>,
    },
}

pub async fn change_appearance<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    character_id: u32,
    appearance: Appearance,
) -> Result<StateEffect, ServiceError>
where
    for<'a> S::Transaction<'a>: StateRepository,
{
    use lh_domain::AppearanceKind::*;
    let mut ownership = Vec::new();
    for (kind, id) in appearance.changes() {
        ownership.push(match kind {
            Badge => match catalog
                .item_tag(id)
                .and_then(|tag| lh_proto::pb::EBagItemTag::try_from(tag).ok())
            {
                Some(
                    lh_proto::pb::EBagItemTag::CharacterBadge | lh_proto::pb::EBagItemTag::Badge,
                ) => AppearanceOwnership::Stackable(id),
                _ => return Err(DomainError::AppearanceIneligible.into()),
            },
            StackTag(tag) if catalog.item_tag(id) == Some(tag) => {
                AppearanceOwnership::Stackable(id)
            }
            StackTag(_) => return Err(DomainError::AppearanceIneligible.into()),
            WeaponType(kind) => {
                let templates = catalog
                    .rows("Weapon", "weapon")
                    .iter()
                    .filter_map(|row| {
                        let kind_matches = row["new_weapon_type"].as_u64() == Some(u64::from(kind));
                        if kind_matches {
                            u32::try_from(row["i_d"].as_u64()?).ok()
                        } else {
                            None
                        }
                    })
                    .collect::<std::collections::BTreeSet<_>>();
                if templates.is_empty() {
                    return Err(DomainError::AppearanceIneligible.into());
                }
                AppearanceOwnership::Instanced {
                    instance_id: id,
                    templates,
                }
            }
        });
    }
    mutate_state(
        store,
        player,
        StateChange::Appearance {
            character_id,
            appearance,
            ownership,
        },
    )
    .await
}

pub enum StateEffect {
    Updated,
    World(WorldLevelDb),
    Appearance {
        saved: Appearance,
        badge_changed: bool,
        umbrella_changed: bool,
    },
    Hide(HideFlags),
}

pub trait StateRepository: Repository {
    /// The name the player chose, here or on the original server, if there is one yet.
    fn nickname(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    fn mutate_state(
        &mut self,
        player: PlayerId,
        change: StateChange,
    ) -> impl Future<Output = Result<StateEffect, ServiceError>> + Send;
}

pub async fn mutate_state<S: UnitOfWork>(
    store: &S,
    player: PlayerId,
    change: StateChange,
) -> Result<StateEffect, ServiceError>
where
    for<'a> S::Transaction<'a>: StateRepository,
{
    let mut tx = store.begin().await?;
    let result = tx.mutate_state(player, change).await;
    finish(tx, result).await
}

/// Renames the player, or sets the birthday, which the client sends with the same name again.
/// Returns the paid item with its new balance.
///
/// Sources, client 1.1.12: the rename page shows and checks `Player_NameChange_CostCurrency`
/// ("102:10") and leaves the payment to the server. The page of a new account that has no name yet
/// (`UICreateNickNameSystem`) sends the same message and shows no price.
pub async fn rename<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    nickname: String,
    birthday: Option<Birthday>,
) -> Result<Option<(u32, i64)>, ServiceError>
where
    for<'a> S::Transaction<'a>: StateRepository + BatchInventoryRepository,
{
    if nickname.trim().is_empty() {
        return Err(DomainError::EmptyNickname.into());
    }
    let mut tx = store.begin().await?;
    let result = async {
        let current = tx.nickname(player).await?;
        let paid = match catalog
            .global_config_str("Player_NameChange_CostCurrency")
            .and_then(parse_currency_pair)
        {
            Some((item, price)) if current.is_some_and(|name| name != nickname) => {
                Some((item, spend_stackable(&mut tx, player, item, price).await?))
            }
            _ => None,
        };
        tx.mutate_state(player, StateChange::Rename { nickname, birthday })
            .await?;
        Ok(paid)
    }
    .await;
    finish(tx, result).await
}

pub struct Inventory {
    pub stackables: Vec<Stackable>,
    pub gear: Vec<Gear>,
}

#[derive(Clone, Debug, Default)]
pub struct MainDataExtras {
    pub quests: Vec<crate::handlers::progression::QuestRow>,
    pub rewarded_stories: Vec<u32>,
    pub unlocked_actions: Vec<u32>,
    pub chat_emotions: Vec<u32>,
    pub reward_levels: Vec<u32>,
    pub unsaved_dye: Option<crate::handlers::fashion_and_appearance::UnsavedDyeState>,
    pub total_guarantee_dye_num: u32,
    pub month_card_overdue_time: i64,
    pub month_card_reward_days: u32,
    pub daily_task: Option<crate::handlers::progression::DailyTaskState>,
    pub avatar_frame: u32,
    pub pendant: u32,
    pub character_achieve_claims: BTreeMap<u32, (Vec<u32>, Vec<u32>)>,
    pub fashion_dye_schemes: FashionDyeSchemes,
    pub inscriptions: Vec<WeaponInscription>,
    pub temp_pack: Vec<crate::handlers::economy_and_inventory::TempPackEntry>,
    pub active_pet_instance_id: u32,
    pub active_pet: Option<(u32, String)>,
    pub pets: Vec<crate::handlers::companions_and_dispatch::PetRow>,
    pub placed_characters: Vec<u32>,
    /// Furniture placed in the garden or in hand, by item. The bag rows do not include it.
    pub furniture_in_use: BTreeMap<u32, i64>,
    pub onboarding_origin: Option<String>,
    pub treasure_maps: Vec<crate::treasure_maps::TreasureMap>,
}

#[derive(Clone, Debug)]
pub struct WeaponInscription {
    pub inscription_id: u32,
    pub level: u32,
    pub weapon_instance_id: Option<u32>,
}

pub type FashionDyeSchemes =
    BTreeMap<u32, Vec<crate::handlers::fashion_and_appearance::FashionDyeSchemeRow>>;

pub type RetainedSections = BTreeMap<&'static str, serde_json::Value>;
