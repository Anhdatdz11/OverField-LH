use crate::Catalog;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const ABYSS_REGULAR_SEASON_ID: u32 = 9_000_001;

#[derive(Clone, Debug, PartialEq)]
pub struct ShopOffer {
    pub shop_id: u32,
    pub grid_id: u32,
    pub pool_id: u32,
    pub pool_index: u32,
    pub item_id: u32,
    pub item_num: u32,
    pub add_item_id: u32,
    pub add_item_num: u32,
    pub buy_max_count: i64,
    pub currency_id: u32,
    pub price: u64,
    pub increasing_id: u32,
    pub discount: f64,
    pub show_discount: f64,
    pub is_real_money: bool,
    pub refresh_type: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum RewardPoolRef {
    Group(u32),
    Items(u32),
}

#[derive(Clone, Debug)]
pub struct RewardItemSpec {
    pub item_id: u32,
    pub min: u32,
    pub max: u32,
    pub need_items: Vec<u32>,
}

impl RewardItemSpec {
    /// LocalRules::RewardAmountV1 (L), a bounded roll over both endpoints.
    pub fn amount(&self, entropy: u64) -> u32 {
        let span = u64::from(self.max) - u64::from(self.min) + 1;
        self.min + (entropy % span) as u32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QuickObtainingTier {
    pub item_count: u32,
    pub vitality: u32,
    pub special_currency: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponStatTemplate {
    pub min_attack: u32,
    pub max_attack: u32,
    pub min_damage_balance: u32,
    pub min_critical_ratio: u32,
    pub strengthen_id: u32,
    pub disassemble_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmorStatTemplate {
    pub equip_type: i32,
    pub main_property_type: i32,
    pub main_property_val: u32,
    pub strengthen_id: u32,
    pub disassemble_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterAchieveEntry {
    pub achieve_id: u32,
    pub item_id: u32,
    pub item_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterAchieveRewardEntry {
    pub num: u32,
    pub unlock_item_id: u32,
    pub unlock_item_count: u32,
    pub reward_item_id: u32,
    pub reward_item_count: u32,
    pub is_payment: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScaledGearTemplate {
    pub level: u32,
    pub main_stats: Value,
    pub sub_stats: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BossRushStageTemplate {
    pub stage_index: i32,
    pub dungeon_id: u32,
    pub max_hp: u64,
    pub begin_day: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BossRushWindow {
    pub start: i64,
    pub end: i64,
    pub show_rank: i64,
}

/// What has to be done before a story chapter opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryChapterRules {
    /// Every story of the chapter before.
    pub earlier: Vec<u32>,
    /// A world and the percentage of it to explore.
    pub explored: Option<(u32, u32)>,
}

/// What a challenge costs, how many of that ticket a day brings, and how long the challenge runs:
/// `battle_cost_item`, `cost_item_recover` and `battle_time` of the season.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BossRushChallengeRules {
    pub ticket: Option<u32>,
    pub tickets_per_day: u32,
    pub seconds: i64,
}

impl BossRushWindow {
    pub fn stage_opens(self, begin_day: u32) -> i64 {
        self.start
            .saturating_add(i64::from(begin_day.saturating_sub(1)) * 86_400)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityLevelTemplate {
    pub level: u32,
    pub cost_item_id: u32,
    pub cost_count: u32,
    pub reward_item_id: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManualFlagEntry {
    pub flag_id: u32,
    pub is_dungeon: bool,
    pub unlock_reward_id: u32,
    pub display_reward_id: u32,
    pub dungeon_id: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoonStoneBoxTemplate {
    pub box_id: u32,
    pub icon_id: u32,
    pub cost_item_id: u32,
    pub cost_count: u32,
    pub relate_box_ids: Vec<u32>,
    pub unlock_achieves: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlessingTreeNodeTemplate {
    pub box_id: u32,
    pub relate_box_id: Option<u32>,
    pub cost_item_id: u32,
    pub cost_count: u32,
    pub reward_item_id: u32,
    pub reward_item_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GachaBannerTemplate {
    pub gacha_id: u32,
    pub ui_gacha_type: u32,
    pub show_type: u32,
    pub pool_id: u32,
    pub cost1_id: u32,
    pub cost1_num: u32,
    pub method1_count: u32,
    pub cost2_id: u32,
    pub cost2_num: u32,
    pub method2_count: u32,
    pub max_times: u32,
    pub optional_num: u32,
    pub optional_pool_id: u32,
    pub big_guarantee_pool_id: u32,
    pub card_pool_range: Vec<u32>,
    pub featured_item_id: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifeRecipeKind {
    Standard,
    FormulaStaminaOnly,
    Malformed,
}

/// Repeatable quest of one life-skill level that pays proficiency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeLevelQuest {
    pub condition_id: u32,
    /// `EAchieveCondition` of the quest.
    pub kind: u32,
    pub param: Option<u32>,
    pub proficiency: u32,
    /// How many times the quest pays out.
    pub limit: u32,
}

/// One possible material of a dismantled weapon or module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisassembleDrop {
    pub item_id: u32,
    pub min: u32,
    pub max: u32,
    pub rate_bps: u32,
}

impl DisassembleDrop {
    /// Number of items this entry yields for one piece of gear, or `None` when the roll misses.
    /// Every entry rolls on its own.
    ///
    /// Source: `weapon_disassemble` in `Weapon.json` and `armor_disassemble` in `Armor.json` of
    /// client 1.1.12. Each entry has its own `item_rate`. The rates of one group add up to more
    /// than 100% (1.0, 0.75, 0.25 and 0.05 for gold modules), so they are not shares of one draw.
    /// The top chips of gold gear (260 `模块驱动IV`, 280 `武装驱动IV`) have 0.05, and the public
    /// wiki also lists 5% for both.
    ///
    /// The project's first reading of these tables was wrong: it ignored `item_rate`, so every
    /// entry always dropped. W5.2.0 corrected that but kept the two gold chips at 100%, because
    /// the wiki says they were guaranteed before the update of 28 October. The data of this client
    /// comes from after that update, so W6.0.1 follows its 5%.
    pub fn roll(self, entropy: u64) -> Option<u32> {
        if entropy % 10_000 >= u64::from(self.rate_bps) {
            return None;
        }
        let span = u64::from(self.max.saturating_sub(self.min)) + 1;
        Some(self.min + u32::try_from((entropy >> 32) % span).unwrap_or(0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifeRecipeTemplate {
    pub recipe_id: u32,
    pub need_level: u32,
    pub formula_item_id: Option<u32>,
    pub stamina_id: u32,
    pub stamina_count: u32,
    pub ingredients: Vec<(u32, u32)>,
    pub output_item_id: u32,
    pub success_prob_bps: u32,
    /// Makes a material (`加工`) instead of a finished item; some skills tell the two apart.
    pub is_processing: bool,
    pub kind: LifeRecipeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SceneExplorationSchema {
    pub scene_id: u32,
    pub areas: Vec<u32>,
    pub scenics: Vec<u32>,
    pub challenges: Vec<u32>,
    pub riddles: Vec<u32>,
    pub collections: std::collections::BTreeMap<u32, u32>,
    pub catalog_total: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifeSkillStepTemplate {
    pub level: u32,
    pub need_life_level: u32,
    pub need_time: i64,
    pub costs: Vec<(u32, u32)>,
}

/// Total effect of the learned skills of one profession, by `ELifeSpellEffectType`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LifeSkillEffects(std::collections::BTreeMap<u32, (f32, u32)>);

impl LifeSkillEffects {
    pub const COOKING_SUCCESS: u32 = 0;
    pub const FOOD_PROCESSING_SUCCESS: u32 = 1;
    pub const FOOD_TIME: u32 = 2;
    pub const EXTRA_DISH: u32 = 3;
    pub const COOK_MATERIAL_CUT: u32 = 4;
    pub const BONFIRE_SUCCESS: u32 = 5;
    pub const SPIN_PROCESSING_SUCCESS: u32 = 6;
    pub const SPIN_SUCCESS: u32 = 7;
    pub const SPIN_MATERIAL_CUT: u32 = 8;
    pub const SPIN_MATERIAL_RETURN: u32 = 9;
    pub const SPIN_ENERGY_RESTORE: u32 = 10;
    pub const FISHING_SUCCESS: u32 = 11;
    pub const EXTRA_CATCH: u32 = 12;
    pub const FISHING_TIME_CUT: u32 = 13;
    /// Small fish; medium and large follow as 15 and 16.
    pub const SMALL_FISH: u32 = 14;
    pub const HANDICRAFT_SUCCESS: u32 = 17;
    pub const MAKE_SUCCESS: u32 = 18;
    pub const GARDEN_LIKES: u32 = 20;
    pub const HANDICRAFT_PROCESSING_SUCCESS: u32 = 21;
    pub const HANDICRAFT_MATERIAL_CUT: u32 = 22;
    pub const HANDICRAFT_ENERGY_RESTORE: u32 = 23;
    pub const HANDICRAFT_MATERIAL_RETURN: u32 = 24;
    pub const MAKE_MATERIAL_CUT: u32 = 25;
    pub const MAKE_ENERGY_RESTORE: u32 = 26;

    /// The first parameter: a share of 1 for rates, a plain number for amounts.
    pub fn value(&self, effect: u32) -> f32 {
        self.0.get(&effect).map_or(0.0, |v| v.0)
    }

    pub fn bps(&self, effect: u32) -> u32 {
        (self.value(effect) * 10_000.0).round() as u32
    }

    pub fn amount(&self, effect: u32) -> u32 {
        self.value(effect).round() as u32
    }

    /// The second parameter, only used by the skills that return materials.
    pub fn return_count(&self, effect: u32) -> u32 {
        self.0.get(&effect).map_or(0, |v| v.1)
    }
}

/// One line of `Fishing.fishing_event`, shown while a cast is running.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FishingEvent {
    pub id: u32,
    pub index: u32,
    /// `0` casting, `1` waiting, `2` reeling in.
    pub stage: u32,
    pub kind: u32,
    pub param: f64,
}

impl FishingEvent {
    /// Reports that a second fish was caught.
    pub const KIND_EXTRA_CATCH: u32 = 3;
    /// Reports that the skill in `param` had an effect.
    pub const KIND_SKILL: u32 = 4;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShovelTemplate {
    pub id: u32,
    pub item_id: u32,
    pub excavate_time: u32,
    pub success_rate: u32,
    pub collection_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestaurantPoolTemplate {
    pub pool_id: u32,
    pub food_ids: Vec<u32>,
    pub rate_min: u32,
    pub rate_max: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestaurantFoodTemplate {
    pub food_id: u32,
    pub food_level: u32,
    pub food_type: u32,
    pub synthetic_target: u32,
    pub recycling_price_min: u32,
    pub recycling_price_max: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestaurantDungeonTemplate {
    pub id: u32,
    pub unlock_dungeon_id: u32,
    pub is_refresh: bool,
    pub orders: Vec<(u32, u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestaurantQuestTemplate {
    pub quest_id: u32,
    pub coin_item_id: u32,
    pub coin_num: u32,
    pub integral_item_id: u32,
    pub integral_num: u32,
    pub param_dungeon_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandbagPoolTemplate {
    pub index: u32,
    pub reward_pool_group_id: u32,
    pub output_ceiling: u32,
    pub reset_type: u32,
    pub special_type: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExploreAreaTemplate {
    pub explore_id: u32,
    pub need_time_ms: i64,
    pub quick_need_item: u32,
    pub quick_need_item_count: u32,
    pub need_scene_id: u32,
    pub need_player_level: u32,
    pub need_item: u32,
    pub need_item_count: u32,
    pub special_reward_item_id: Option<u32>,
    /// 0 low, 1 middle, 2 high; the data leaves 0 out.
    pub difficulty: u32,
    pub item_ids: Vec<u32>,
}

/// The effect of eating a food, from `Cooking.cook_affect`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoodEffectTemplate {
    pub buff_id: u32,
    pub group: u32,
    pub seconds: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExploreActivityTemplate {
    pub explore_id: u32,
    pub need_time_ms: i64,
    pub max_times: u32,
    pub quick_need_item: u32,
    pub quick_need_item_count: u32,
    pub special_reward_item_id: Option<u32>,
    pub item_ids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExploreIntervalTemplate {
    pub interval_id: u32,
    pub retention_time_ms: i64,
    pub time_ms: i64,
    pub need_item_id: u32,
    pub captain_count: u32,
    pub member_count: u32,
    pub quick_need_item: u32,
    pub quick_need_item_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PetTemplate {
    pub item_id: u32,
    pub monster_id: u32,
    pub hp: u32,
    pub pow: u32,
    pub str_val: u32,
    pub int_val: u32,
    pub dex: u32,
    pub luc: u32,
    pub rarity: u32,
    pub release_reward_ids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandbagServerMilestone {
    pub index: u32,
    pub completion_count: i64,
    pub rewards: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandbagActivityTemplate {
    pub interaction_id: u32,
    pub object_id: u32,
    pub pools: Vec<SandbagPoolTemplate>,
    pub server_milestones: Vec<SandbagServerMilestone>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GearRollProfile {
    StaminaFarm,
    NormalChest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverworldBeamDrop {
    pub item_id: u32,
    pub quality: u32,
    pub quantity: u32,
}

/// `[SUY ĐOÁN — trải nghiệm dev về game gốc]` NormalChest modifiers relative to current WL:
/// - `account_first_open`: `+30%` weight multiplier on higher tiers within WL bounds
/// - `daily_first_open`: `+15%` weight multiplier on higher tiers within WL bounds
/// - `daily_opens_so_far`: chest fatigue, see [`Catalog::chest_yield`]; it never changes rarity
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChestLootModifiers {
    pub account_first_open: bool,
    pub daily_first_open: bool,
    pub daily_opens_so_far: u32,
}

/// `EMissionType` values of the client that name a place.
const MISSION_SCENIC_SPOT: u32 = 1;
const MISSION_DUNGEON: u32 = 5;
const MISSION_RESOURCE_DUNGEON: u32 = 7;

/// Skill enhancement stones (`装备强化石`, `tag = 18`) eligible for HiddenChest bonus drops,
/// weighted descending by tier (`[1]` 50%, `[2]` 30%, `[3]` 15%, Gold 5%; sum = 10,000 bps).
pub const HIDDEN_CHEST_SKILL_STONES: &[(u32, u32)] = &[
    (1101, 2_500), // 新月石[1]
    (1201, 2_500), // 暗月石[1]
    (1102, 1_500), // 新月石[2]
    (1202, 1_500), // 暗月石[2]
    (1103, 750),   // 新月石[3]
    (1203, 750),   // 暗月石[3]
    (1104, 250),   // 环形半月石
    (1204, 250),   // 环形满月石
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurntableSlotTemplate {
    pub index: u32,
    pub item_id: u32,
    pub item_num: u32,
    pub weight: u32,
    pub limit_num: u32,
    pub is_special: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurntableRule {
    pub activity_id: u32,
    pub config_id: u32,
    pub cost_item_id: u32,
    pub first_cost: u32,
    pub next_cost: u32,
    pub new_turntable_type: u32,
    pub slots: Vec<TurntableSlotTemplate>,
}

#[derive(Clone, Debug)]
pub struct MailTemplate {
    pub title: String,
    pub sender: String,
    pub content: String,
    /// Days until the mail expires, 0 for never.
    pub days: u32,
}

pub struct GatherReward {
    pub group_id: u32,
    pub kind: u32,
    pub cap: u32,
    pub lucky_cap: u32,
    pub items: Vec<(u32, u32)>,
    /// Given instead of `items` when the client rolled a lucky finish.
    pub lucky_items: Vec<(u32, u32)>,
}

fn boss_rush_rules(season: &Value) -> Option<BossRushChallengeRules> {
    Some(BossRushChallengeRules {
        ticket: u32_field(season, "battle_cost_item").filter(|&item| item > 0),
        tickets_per_day: u32_field(season, "cost_item_recover").unwrap_or(0),
        seconds: u32_field(season, "battle_time")
            .filter(|&time| time > 0)?
            .into(),
    })
}

fn array_field<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

#[derive(Clone, Debug)]
pub struct ConditionRule {
    pub id: u32,
    pub kind: u32,
    pub parameters: Vec<u32>,
    pub goal: u64,
    pub function: u32,
}

pub(crate) type ProgressIndex = std::collections::BTreeMap<(u32, Option<u32>), Vec<ConditionRule>>;

/// Kinds of gear, without their quality.
type GearFamilies = std::collections::BTreeSet<(u32, u32)>;

impl Catalog {
    pub fn moonstone_unlock_condition(&self, id: u32) -> bool {
        self.rows("MoonStone", "stone_unlock_data")
            .iter()
            .flat_map(|row| array_field(row, "stone_unlock_data_group_info"))
            .flat_map(|row| array_field(row, "unlock_achieve_i_d"))
            .any(|value| value.as_u64() == Some(u64::from(id)))
    }
    pub fn global_config(&self, key: &str) -> Option<&Value> {
        self.rows("GlobalConfig", "config")
            .iter()
            .find(|row| row.get("key").and_then(Value::as_str) == Some(key))
            .and_then(|row| row.get("values"))
    }

    /// Sender, title and text of a mail template with the days it stays, for `Mail.mail`.
    pub fn mail_template(&self, id: u32) -> Option<MailTemplate> {
        let row = self.row("Mail", "mail", id)?;
        let text = self.row(
            "String_Simplified",
            "string_mail",
            u32_field(row, "text_i_d")?,
        )?;
        let part = |index: usize| text["text"][index].as_str().unwrap_or_default().to_owned();
        Some(MailTemplate {
            title: part(0),
            sender: part(1),
            content: part(2),
            days: u32_field(row, "day").unwrap_or(0),
        })
    }

    pub fn global_config_str(&self, key: &str) -> Option<&str> {
        match self.global_config(key)? {
            Value::String(text) => Some(text.as_str()),
            Value::Array(items) => items.first().and_then(Value::as_str),
            _ => None,
        }
    }

    pub fn global_config_u32(&self, key: &str) -> Option<u32> {
        self.global_config_str(key)?.trim().parse::<u32>().ok()
    }

    pub fn global_config_str_list(&self, key: &str) -> Vec<String> {
        match self.global_config(key) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect(),
            Some(Value::String(text)) => vec![text.clone()],
            _ => Vec::new(),
        }
    }

    pub fn item_row(&self, id: u32) -> Option<&Value> {
        self.row("Item", "item", id)
    }

    pub fn item_relate_id(&self, id: u32) -> Option<u32> {
        let row = self.item_row(id)?;
        u32_field(row, "relate_i_d").filter(|&value| value != 0)
    }

    pub fn item_exists(&self, id: u32) -> bool {
        self.item_row(id).is_some()
    }

    /// Where a reward id of the data leads.
    ///
    /// The client (`IExcelSystem.Reward.GetRewardPool`) looks an id up in `world_level_pool` first
    /// and takes the entry of the player's world level, or the one without a level. Only scenic
    /// spots name an id that exists there alone. Nothing in the data names one of the pools with
    /// an entry for each world level, so the entry without a level is enough here.
    pub fn reward_reference(&self, id: u32) -> RewardPoolRef {
        let known = |id| self.row("Reward", "reward_pool", id).is_some();
        if known(id) {
            return RewardPoolRef::Group(id);
        }
        if self.row("Reward", "reward_item_pool", id).is_some() {
            return RewardPoolRef::Items(id);
        }
        let target = self
            .row("Reward", "world_level_pool", id)
            .into_iter()
            .flat_map(|row| array_field(row, "world_level_pool_group"))
            .find(|entry| u32_field(entry, "world_level").unwrap_or(0) == 0)
            .and_then(|entry| u32_field(entry, "pool_i_d"))
            .unwrap_or(id);
        if known(target) {
            RewardPoolRef::Group(target)
        } else {
            RewardPoolRef::Items(target)
        }
    }

    pub fn reward_specs(
        &self,
        reference: RewardPoolRef,
        level: u32,
    ) -> Option<Vec<RewardItemSpec>> {
        let mut result = Vec::new();
        match reference {
            RewardPoolRef::Group(id) => {
                let group = self.row("Reward", "reward_pool", id)?;
                for link in group.get("reward_pool_group")?.as_array()? {
                    self.extend_reward_specs(
                        u32_field(link, "reward_pool_group_i_d")?,
                        level,
                        &mut result,
                    )?;
                }
            }
            RewardPoolRef::Items(id) => self.extend_reward_specs(id, level, &mut result)?,
        }
        Some(result)
    }

    // Used by catalog previews and combat sources without an ownership context.
    pub fn reward_items(&self, reward_id: u32, player_level: u32) -> Option<Vec<(u32, u32)>> {
        if matches!(reward_id, 0 | 999_999_999) {
            return Some(Vec::new());
        }
        let entries = self.reward_specs(self.reward_reference(reward_id), player_level)?;
        let drops: Vec<_> = entries
            .into_iter()
            .enumerate()
            .filter_map(|(index, spec)| {
                spec.need_items.is_empty().then(|| {
                    let seed =
                        reward_entropy(u64::from(reward_id) << 32 | u64::from(player_level), index);
                    (spec.item_id, spec.amount(seed))
                })
            })
            .collect();
        (!drops.is_empty()).then_some(drops)
    }

    fn extend_reward_specs(
        &self,
        pool_id: u32,
        level: u32,
        out: &mut Vec<RewardItemSpec>,
    ) -> Option<()> {
        let row = self.row("Reward", "reward_item_pool", pool_id)?;
        for entry in row.get("reward_item_pool_group")?.as_array()? {
            let item_id = u32_field(entry, "item_i_d")?;
            let min_level = u32_field(entry, "min_level_limit").unwrap_or(1);
            let max_level = u32_field(entry, "max_level_limit").unwrap_or(u32::MAX);
            if min_level > max_level {
                return None;
            }
            if !(min_level..=max_level).contains(&level) || !self.item_is_released(item_id) {
                continue;
            }
            let min = u32_field(entry, "item_min_count");
            let max = u32_field(entry, "item_max_count");
            let min = min.or(max)?;
            let max = max.unwrap_or(min);
            if min > max || max == 0 {
                return None;
            }
            let need_items = if let Some(required) = entry.get("need_items") {
                required
                    .as_array()?
                    .iter()
                    .map(|id| u32::try_from(id.as_u64()?).ok().filter(|&id| id > 0))
                    .collect::<Option<_>>()?
            } else {
                Vec::new()
            };
            out.push(RewardItemSpec {
                item_id,
                min,
                max,
                need_items,
            });
        }
        Some(())
    }

    /// What one gift bag gives. Source: `GiftBag`, `Reward` and the bags' own texts (game data).
    /// A bag names a reward group, and every pool of the group pays one of its entries.
    /// A bag that rolls (`随机获得...之一`) lists all its prizes in one pool and then repeats
    /// them one by one for display, so only the pool with the choice pays.
    /// A bag of choice (`自行选择以下物品之一`) gives the chosen item and nothing without a choice.
    pub fn gift_bag_items(
        &self,
        gift_bag_id: u32,
        player_level: u32,
        choose_item_id: u32,
        seed: u64,
    ) -> Option<Vec<(u32, u32)>> {
        let row = self.row("GiftBag", "gift_bag", gift_bag_id)?;
        if player_level < u32_field(row, "player_lv").unwrap_or(1) {
            return None;
        }
        let mut pools = Vec::new();
        for group in row.get("gift_bag_group")?.as_array()? {
            let group_id = u32_field(group, "reward_pool_group_i_d")?;
            let pool_ids = match self.row("Reward", "reward_pool", group_id) {
                Some(row) => row
                    .get("reward_pool_group")?
                    .as_array()?
                    .iter()
                    .map(|link| u32_field(link, "reward_pool_group_i_d"))
                    .collect::<Option<Vec<_>>>()?,
                None => vec![group_id],
            };
            for pool_id in pool_ids {
                let mut specs = self.reward_specs(RewardPoolRef::Items(pool_id), player_level)?;
                specs.retain(|spec| spec.need_items.is_empty());
                if !specs.is_empty() {
                    pools.push(specs);
                }
            }
        }
        if u32_field(row, "new_special_gift_bag") == Some(1) {
            let spec = pools
                .iter()
                .flatten()
                .find(|spec| spec.item_id == choose_item_id)?;
            return Some(vec![(spec.item_id, spec.amount(seed))]);
        }
        if let Some(roll) = pools.iter().position(|pool| pool.len() > 1) {
            let shown_only = pools.iter().enumerate().all(|(index, pool)| {
                index == roll
                    || pool.iter().all(|spec| {
                        pools[roll].iter().any(|prize| {
                            (prize.item_id, prize.min, prize.max)
                                == (spec.item_id, spec.min, spec.max)
                        })
                    })
            });
            if shown_only {
                pools = vec![pools.swap_remove(roll)];
            }
        }
        let rewards: Vec<_> = pools
            .iter()
            .enumerate()
            .map(|(index, pool)| {
                let entropy = reward_entropy(seed, index);
                let spec = self.pick_bag_prize(pool, entropy);
                (spec.item_id, spec.amount(reward_entropy(entropy, index)))
            })
            .collect();
        (!rewards.is_empty()).then_some(rewards)
    }

    /// One prize of a pool, all equally likely, except for modules: the text of the supply crate
    /// `联合演算补给箱` promises mostly orange ones without a number. The project owner set
    /// 70% orange and 30% purple on 2026-12-27.
    fn pick_bag_prize<'a>(&self, pool: &'a [RewardItemSpec], entropy: u64) -> &'a RewardItemSpec {
        const ORANGE_MODULE_PERCENT: u64 = 70;
        let (orange, other): (Vec<_>, Vec<_>) = pool
            .iter()
            .partition(|spec| self.item_quality(spec.item_id) == Some(4));
        let modules = pool
            .iter()
            .all(|spec| self.item_tag(spec.item_id) == Some(3));
        if modules && !orange.is_empty() && !other.is_empty() {
            let side = if entropy % 100 < ORANGE_MODULE_PERCENT {
                orange
            } else {
                other
            };
            return side[(reward_entropy(entropy, 1) % side.len() as u64) as usize];
        }
        &pool[(entropy % pool.len() as u64) as usize]
    }

    pub fn quick_obtaining_tier(
        &self,
        item_id: u32,
        player_level: u32,
    ) -> Option<QuickObtainingTier> {
        let row = self.row("QuickObtaining", "quick_obtaining", item_id)?;
        let tiers = row.get("quick_obtaining_item").and_then(Value::as_array)?;
        let mut best: Option<(u32, u32, u32, u32)> = None;
        for tier in tiers {
            let req_lv = u32_field(tier, "player_level").unwrap_or(1);
            if req_lv > player_level {
                continue;
            }
            let num = u32_field(tier, "num").unwrap_or(0);
            let vitality = u32_field(tier, "need_vitality").unwrap_or(0);
            let special = u32_field(tier, "need_specialcurrency").unwrap_or(0);
            if best.is_none_or(|(best_lv, ..)| req_lv >= best_lv) {
                best = Some((req_lv, num, vitality, special));
            }
        }
        let (_, item_count, vitality, special_currency) = best?;
        (item_count > 0 && self.item_is_released(item_id)).then_some(QuickObtainingTier {
            item_count,
            vitality,
            special_currency,
        })
    }

    pub fn shop_info(&self, shop_id: u32) -> Option<&Value> {
        self.row("Shop", "info", shop_id)
    }

    pub fn shop_grid_rows(&self, shop_id: u32) -> Option<&[Value]> {
        let info = self.shop_info(shop_id)?;
        let grid_table_id = u32_field(info, "grid_i_d")?;
        let grid = self.row("Shop", "grid", grid_table_id)?;
        grid.get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
    }

    pub fn shop_offer(
        &self,
        shop_id: u32,
        grid_id: u32,
        player_level: u32,
        prior_buy_times: u32,
        selected: Option<(u32, u32)>,
    ) -> Option<ShopOffer> {
        let grids = self.shop_grid_rows(shop_id)?;
        let grid = grids
            .iter()
            .find(|g| u32_field(g, "grid_i_d") == Some(grid_id))?;
        let goods_id = grid
            .get("goods_i_d")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let default_pool = if prior_buy_times == 0 {
            u32_field(grid, "first_buy_shop_pool_i_d").or_else(|| u32_field(grid, "shop_pool_i_d"))
        } else {
            u32_field(grid, "shop_pool_i_d")
        }?;
        let pool_id = selected.map_or(default_pool, |(pool, _)| pool);
        if pool_id != default_pool
            && Some(pool_id) != u32_field(grid, "shop_pool_i_d")
            && Some(pool_id) != u32_field(grid, "first_buy_shop_pool_i_d")
        {
            return None;
        }
        let pool = self.row("Shop", "pool", pool_id)?;
        let entries = pool.get("items").and_then(Value::as_array)?;
        let entry = if let Some((_, index)) = selected {
            entries
                .iter()
                .find(|entry| u32_field(entry, "index").unwrap_or(1) == index)
        } else {
            entries.iter().find(|entry| {
                let min_lv = u32_field(entry, "min_level").unwrap_or(1);
                let max_lv = u32_field(entry, "max_level").unwrap_or(u32::MAX);
                (min_lv..=max_lv).contains(&player_level)
            })
        }?;
        let item_id = u32_field(entry, "item_i_d").unwrap_or(0);
        let item_num = u32_field(entry, "item_num").unwrap_or(1).max(1);
        let add_item_id = u32_field(entry, "add_item_i_d").unwrap_or(0);
        let add_item_num = u32_field(entry, "add_item_num").unwrap_or(0);
        if !self.item_is_released(item_id) || !self.item_is_released(add_item_id) {
            return None;
        }
        let pool_index = u32_field(entry, "index").unwrap_or(1);
        let buy_max_count = grid
            .get("buy_max_count")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let refresh_type = u32_field(grid, "new_shop_refresh_type").unwrap_or(0);
        let currency_entry = entry
            .get("shop_currency_item")
            .and_then(Value::as_array)
            .and_then(|list| list.first());
        let currency_id = currency_entry
            .and_then(|c| u32_field(c, "currency_i_d"))
            .unwrap_or(0);
        let base_price = currency_entry
            .and_then(|c| c.get("price").and_then(Value::as_u64))
            .unwrap_or(0);
        let increasing_id = currency_entry
            .and_then(|c| u32_field(c, "increasing_i_d"))
            .unwrap_or(0);
        let price = if increasing_id != 0 {
            self.shop_increasing_price(increasing_id, prior_buy_times)?
        } else {
            base_price
        };
        let is_real_money = !goods_id.is_empty() || (currency_id == 0 && price != 0);
        Some(ShopOffer {
            shop_id,
            grid_id,
            pool_id,
            pool_index,
            item_id,
            item_num,
            add_item_id,
            add_item_num,
            buy_max_count,
            currency_id,
            price,
            increasing_id,
            // GridData reads these separately from CurrencyData.Price.
            discount: entry.get("discount").and_then(Value::as_f64).unwrap_or(1.0),
            show_discount: entry
                .get("show_discount")
                .and_then(Value::as_f64)
                .unwrap_or(1.0),
            is_real_money,
            refresh_type,
        })
    }

    pub fn shop_increasing_price(&self, increasing_id: u32, buy_times: u32) -> Option<u64> {
        let row = self.row("Shop", "increasing", increasing_id)?;
        let items = row.get("items").and_then(Value::as_array)?;
        let idx = usize::try_from(buy_times).ok()?;
        items
            .get(idx)
            .or_else(|| items.last())
            .and_then(|entry| entry.get("price").and_then(Value::as_u64))
    }

    pub fn player_level_row(&self, level: u32) -> Option<&Value> {
        self.row("Level", "player_level", level)
    }

    pub fn quest_row(&self, quest_id: u32) -> Option<&Value> {
        self.row("Quest", "quest", quest_id)
    }

    pub fn story_row(&self, story_id: u32) -> Option<&Value> {
        self.row("Story", "story", story_id)
    }

    pub fn story_pre_story_unlock(&self, story_id: u32) -> Option<u32> {
        self.story_row(story_id)
            .and_then(|r| u32_field(r, "pre_story_unlock"))
            .filter(|&id| id != 0)
    }

    /// What `Story.story_chapter` asks for before the chapter of a story opens: every story of
    /// `pre_chapter_unlock`, and `map_completion_unlock`, a world and the percentage of it that has
    /// to be explored. The client checks the same (`StoryModel.IsChapterUnlock`).
    pub fn story_chapter_requirements(&self, story_id: u32) -> Option<StoryChapterRules> {
        let ids = |row, key| -> Vec<u32> {
            array_field(row, key)
                .filter_map(|v| u32::try_from(v.as_u64()?).ok())
                .filter(|&id| id != 0)
                .collect()
        };
        let chapter = self
            .rows("Story", "story_chapter")
            .iter()
            .find(|row| ids(row, "story_list").contains(&story_id))?;
        let earlier = u32_field(chapter, "pre_chapter_unlock")
            .and_then(|id| self.row("Story", "story_chapter", id))
            .map_or_else(Vec::new, |row| ids(row, "story_list"));
        let explored = match ids(chapter, "map_completion_unlock")[..] {
            [scene, percent] => Some((scene, percent)),
            _ => None,
        };
        Some(StoryChapterRules { earlier, explored })
    }

    pub fn scene_progress_total(&self, scene_id: u32) -> Option<u32> {
        let row = self.row("Scene", "scene_progress", scene_id)?;
        let total = array_field(row, "scene_progress_info")
            .filter_map(|entry| u32_field(entry, "total"))
            .fold(0_u32, u32::saturating_add);
        (total > 0).then_some(total)
    }

    pub fn scene_progress_totals(&self) -> Vec<(u32, u32)> {
        self.rows("Scene", "scene_progress")
            .iter()
            .filter_map(|row| {
                let id = u32_field(row, "i_d")?;
                let total = array_field(row, "scene_progress_info")
                    .filter_map(|entry| u32_field(entry, "total"))
                    .fold(0_u32, u32::saturating_add);
                (total > 0).then_some((id, total))
            })
            .collect()
    }

    pub fn is_explore_scene_box(&self, scene_id: u32, box_id: u32) -> bool {
        let in_scene = self
            .scene_treasure_boxes(scene_id)
            .is_some_and(|list| list.iter().any(|&(_, id)| id == box_id));
        if !in_scene {
            return false;
        }
        (scene_id == 100 && matches!(box_id, 30_001 | 30_002))
            || self.collection_treasure_box_refresh_seconds(box_id) == Some(0)
    }

    pub fn has_talk_condition_40(&self, id: u32) -> bool {
        if id == 0 {
            return false;
        }
        self.rows("Achieve", "achieve").iter().any(|row| {
            u32_field(row, "new_achieve_condition") == Some(40)
                && (u32_field(row, "i_d") == Some(id)
                    || array_field(row, "param")
                        .any(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()) == Some(id)))
        })
    }

    pub fn flag_explore_scene(&self, flag_id: u32) -> Option<u32> {
        for row in self.rows("Manual", "manual_dungeon") {
            for item in array_field(row, "manual_dungeon_items") {
                if u32_field(item, "flag_i_d") == Some(flag_id)
                    && let Some(sc) = u32_field(item, "transfer_scene_i_d").filter(|&s| s != 0)
                {
                    return Some(sc);
                }
            }
        }
        for row in self.rows("Manual", "manual") {
            for item in array_field(row, "manual_items") {
                if u32_field(item, "flag_i_d") == Some(flag_id)
                    && let Some(sc) = u32_field(item, "transfer_scene_i_d").filter(|&s| s != 0)
                {
                    return Some(sc);
                }
            }
        }
        None
    }

    pub fn progress_rules(
        &self,
        kind: u32,
        target: Option<u32>,
    ) -> impl Iterator<Item = &ConditionRule> {
        let index = self.progress_index.get_or_init(|| {
            let mut index = ProgressIndex::new();
            for row in self.rows("Achieve", "achieve") {
                let (Some(id), Some(kind), Some(goal)) = (
                    u32_field(row, "i_d"),
                    u32_field(row, "new_achieve_condition"),
                    row["count_param"].as_u64().filter(|&n| n > 0),
                ) else {
                    continue;
                };
                let parameters: Vec<u32> = array_field(row, "param")
                    .filter_map(|v| u32::try_from(v.as_u64()?).ok())
                    .collect();
                index
                    .entry((kind, parameters.first().copied()))
                    .or_default()
                    .push(ConditionRule {
                        id,
                        kind,
                        parameters,
                        goal,
                        function: u32_field(row, "new_function_of_achievement").unwrap_or(0),
                    });
            }
            index
        });
        index.get(&(kind, None)).into_iter().flatten().chain(
            target
                .into_iter()
                .flat_map(move |v| index.get(&(kind, Some(v))).into_iter().flatten()),
        )
    }

    pub fn progress_rules_of_kind(&self, kind: u32) -> impl Iterator<Item = &ConditionRule> {
        let index = self.progress_index.get_or_init(|| {
            let mut index = ProgressIndex::new();
            for row in self.rows("Achieve", "achieve") {
                let (Some(id), Some(kind), Some(goal)) = (
                    u32_field(row, "i_d"),
                    u32_field(row, "new_achieve_condition"),
                    row["count_param"].as_u64().filter(|&n| n > 0),
                ) else {
                    continue;
                };
                let parameters: Vec<u32> = array_field(row, "param")
                    .filter_map(|v| u32::try_from(v.as_u64()?).ok())
                    .collect();
                index
                    .entry((kind, parameters.first().copied()))
                    .or_default()
                    .push(ConditionRule {
                        id,
                        kind,
                        parameters,
                        goal,
                        function: u32_field(row, "new_function_of_achievement").unwrap_or(0),
                    });
            }
            index
        });
        index
            .iter()
            .filter(move |(k, _)| k.0 == kind)
            .flat_map(|(_, rules)| rules.iter())
    }

    /// Returns all BattlePass seasons sorted by `bp_id` ascending:
    /// `(bp_id, activity_id, shop_id, cfg_open_secs, cfg_close_secs)`.
    pub fn battle_pass_seasons(&self) -> Vec<(u32, u32, u32, i64, i64)> {
        let mut by_bp = std::collections::BTreeMap::<u32, (u32, u32, u32, i64, i64)>::new();
        for row in self.rows("Activity", "activity") {
            if u32_field(row, "new_activity_type") != Some(3) {
                continue;
            }
            let Some(act_id) = u32_field(row, "i_d") else {
                continue;
            };
            let bp_id = u32_field(row, "activity_i_d").unwrap_or(act_id);
            let Some(bp_row) = self.battle_pass_row(bp_id) else {
                continue;
            };
            let Some(shop_id) = u32_field(bp_row, "shop_i_d").filter(|&id| id != 0) else {
                continue;
            };
            let (start, end) = activity_times(row);
            let (start, end) = (start.unwrap_or(0), end.unwrap_or(0));
            by_bp.insert(bp_id, (bp_id, act_id, shop_id, start, end));
        }
        if by_bp.is_empty() {
            for bp_row in self.rows("BattlePass", "battle_pass") {
                let Some(bp_id) = u32_field(bp_row, "i_d") else {
                    continue;
                };
                let shop_id = u32_field(bp_row, "shop_i_d").unwrap_or(0);
                by_bp.insert(bp_id, (bp_id, bp_id, shop_id, 0, 0));
            }
        }
        by_bp.into_values().collect()
    }

    /// Resolves `(activity_id, bp_id, shop_id, open_secs, close_secs)` from the catalog for the
    /// given selection rule (`default`, `manual`, or `monthly` rotation modulo the season list).
    pub fn resolve_battle_pass_selection(
        &self,
        client_seconds: i64,
        selected_bp_id: Option<u32>,
        rotation_mode: &str,
        anchor_ym: i32,
    ) -> Option<(u32, u32, u32, i64, i64)> {
        let seasons = self.battle_pass_seasons();
        resolve_battle_pass_from_seasons(
            &seasons,
            client_seconds,
            selected_bp_id,
            rotation_mode,
            anchor_ym,
        )
    }

    pub fn battle_pass_activity(&self, pass: u32, client_seconds: i64) -> Option<u32> {
        let _ = self.battle_pass_row(pass)?;
        let mut bindings = self
            .rows("Activity", "activity")
            .iter()
            .filter(|r| r["new_activity_type"] == 3 && u32_field(r, "activity_i_d") == Some(pass))
            .peekable();
        if bindings.peek().is_none() {
            return Some(pass);
        }
        let hit = bindings.find_map(|r| {
            let start = parse_cn_datetime(r["opening_time"].as_str()?)?;
            let end = parse_cn_datetime(r["closing_time"].as_str()?)?;
            (start..=end)
                .contains(&client_seconds)
                .then(|| u32_field(r, "i_d"))
                .flatten()
        });
        if hit.is_some() {
            return hit;
        }
        self.active_battle_pass_activity(client_seconds)
            .and_then(|(act_id, bp_id, _, _)| (bp_id == pass).then_some(act_id))
    }

    /// Returns `(Activity.i_d, bp_id, open_secs, close_secs)` for the currently open BattlePass,
    /// falling back to the latest shipped BattlePass (`260815070` -> `10190`) on a rolling window
    /// when local host clock exceeds `closing_time` so the `通行证` HUD remains usable.
    pub fn active_battle_pass_activity(&self, client_seconds: i64) -> Option<(u32, u32, i64, i64)> {
        let (act_id, bp_id, _, open, close) =
            self.resolve_battle_pass_selection(client_seconds, None, "default", 0)?;
        Some((act_id, bp_id, open, close))
    }

    pub fn active_battle_pass_shop(
        &self,
        client_seconds: i64,
    ) -> Option<(u32, u32, u32, i64, i64)> {
        self.resolve_battle_pass_selection(client_seconds, None, "default", 0)
    }

    pub fn battle_pass_id_from_activity(&self, id: u32) -> Option<u32> {
        if self.battle_pass_row(id).is_some() {
            return Some(id);
        }
        let row = self.activity_row(id)?;
        if u32_field(row, "new_activity_type") != Some(3) {
            return None;
        }
        let bp_id = u32_field(row, "activity_i_d")?;
        self.battle_pass_row(bp_id).map(|_| bp_id)
    }

    pub fn achieve_row(&self, achieve_id: u32) -> Option<&Value> {
        self.row("Achieve", "achieve", achieve_id)
    }

    pub fn achieve_quest_by_group(&self, group_id: u32) -> Option<&Value> {
        self.rows("AchieveQuest", "achieve_quest")
            .iter()
            .find(|row| u32_field(row, "achieve_group_i_d") == Some(group_id))
    }

    pub fn achieve_group_entries(&self, group_id: u32) -> Option<&[Value]> {
        let row = self.row("AchieveQuest", "achieve_quest_group", group_id)?;
        row.get("achieve_quest_group_info")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
    }

    pub fn achieve_entry_reward(&self, achieve_id: u32) -> Option<(u32, u32)> {
        for group in self.rows("AchieveQuest", "achieve_quest_group") {
            let Some(group_id) = u32_field(group, "i_d") else {
                continue;
            };
            let Some(entries) = group
                .get("achieve_quest_group_info")
                .and_then(Value::as_array)
            else {
                continue;
            };
            for entry in entries {
                if u32_field(entry, "achieve_condition_i_d") == Some(achieve_id)
                    && let Some(reward_id) = u32_field(entry, "reward_i_d")
                {
                    return Some((group_id, reward_id));
                }
            }
        }
        None
    }

    pub fn manual_flag_entry_detail(&self, flag_id: u32) -> Option<ManualFlagEntry> {
        for (table, key, is_dungeon) in [
            ("manual", "manual_items", false),
            ("manual_dungeon", "manual_dungeon_items", true),
        ] {
            for group in self.rows("Manual", table) {
                let Some(items) = group.get(key).and_then(Value::as_array) else {
                    continue;
                };
                for item in items {
                    if u32_field(item, "flag_i_d") == Some(flag_id) {
                        let dungeon_id = is_dungeon
                            .then(|| {
                                self.flag_relations(flag_id)
                                    .into_iter()
                                    .find(|&id| self.dungeon_row(id).is_some())
                            })
                            .flatten();
                        return Some(ManualFlagEntry {
                            flag_id,
                            is_dungeon,
                            unlock_reward_id: u32_field(item, "un_lock_reward_i_d").unwrap_or(0),
                            display_reward_id: u32_field(item, "reward_i_d").unwrap_or(0),
                            dungeon_id,
                        });
                    }
                }
            }
        }
        None
    }

    pub fn manual_flag_entry(&self, flag_id: u32) -> Option<(bool, u32)> {
        let detail = self.manual_flag_entry_detail(flag_id)?;
        Some((detail.is_dungeon, detail.unlock_reward_id))
    }

    /// What a player has found in each world, keyed by achievement condition (91 files, 92 data,
    /// 93 tapes, 94 books, 95 crystals, 97 photos, 98 collectibles, 100 portals) and world.
    ///
    /// A photo shows a book and counts once that book is found. All 175 counts the original server
    /// sent for the owner's account follow this rule.
    pub fn world_finds(&self, owned: &BTreeSet<u32>) -> BTreeMap<(u32, u32), u64> {
        const PHOTO: u32 = 7;
        let mut finds = BTreeMap::new();
        for &id in owned {
            let Some(kind) = self
                .collection_item_row(id)
                .and_then(|row| u32_field(row, "new_collection_type"))
            else {
                continue;
            };
            let condition = match kind {
                1 => 91,
                2 => 98,
                3 => 94,
                4 => 93,
                5 => 100,
                6 => 92,
                PHOTO => 97,
                8 => 95,
                _ => continue,
            };
            if kind == PHOTO
                && !self
                    .row("CollectionItem", "collection_photo_data", id)
                    .and_then(|row| u32_field(row, "collect_item"))
                    .is_some_and(|book| owned.contains(&book))
            {
                continue;
            }
            if let Some(world) = Self::collection_region_scene(id) {
                *finds.entry((condition, world)).or_default() += 1;
            }
        }
        finds
    }

    /// The world whose map leads to a mutated space (`异变空间`), the game's mission type 5.
    pub fn mutated_space_world(&self, dungeon_id: u32) -> Option<u32> {
        self.flag_world(MISSION_DUNGEON, dungeon_id)
    }

    pub fn scenic_world(&self, scenic_id: u32) -> Option<u32> {
        self.flag_world(MISSION_SCENIC_SPOT, scenic_id)
    }

    fn flag_world(&self, mission_type: u32, mission_id: u32) -> Option<u32> {
        self.rows("Flag", "flag").iter().find_map(|flag| {
            array_field(flag, "flag_group_info")
                .any(|mission| {
                    u32_field(mission, "new_mission_type") == Some(mission_type)
                        && u32_field(mission, "relation_i_d") == Some(mission_id)
                })
                .then(|| u32_field(flag, "scene_i_d"))
                .flatten()
        })
    }

    /// The manual pages that list a dungeon, such as 3001 `生态模拟` and 4001 `幻月试炼`.
    pub fn manual_pages_for_dungeon(&self, dungeon_id: u32) -> Vec<u32> {
        self.rows("Manual", "manual")
            .iter()
            .filter(|page| {
                array_field(page, "manual_items")
                    .filter_map(|item| u32_field(item, "flag_i_d"))
                    .any(|flag| self.flag_relations(flag).contains(&dungeon_id))
            })
            .filter_map(|page| u32_field(page, "i_d"))
            .collect()
    }

    /// Whether a character's skill is the ultimate (`必杀技`), or `None` if no character has it. The
    /// character table keeps ultimates apart in `ex_spell_i_ds`, and only they use the materials
    /// that raise one.
    pub fn skill_is_ultimate(&self, skill_id: u32) -> Option<bool> {
        self.rows("Character", "character").iter().find_map(|row| {
            let has =
                |key| array_field(row, key).any(|id| id.as_u64() == Some(u64::from(skill_id)));
            if has("ex_spell_i_ds") {
                Some(true)
            } else {
                has("spell_i_ds").then_some(false)
            }
        })
    }

    pub fn manual_dungeon_flags_for_dungeon(&self, dungeon_id: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for group in self.rows("Manual", "manual_dungeon") {
            for item in array_field(group, "manual_dungeon_items") {
                if let Some(flag_id) = u32_field(item, "flag_i_d")
                    && self
                        .flag_relations(flag_id)
                        .into_iter()
                        .any(|id| id == dungeon_id && self.dungeon_row(id).is_some())
                    && !out.contains(&flag_id)
                {
                    out.push(flag_id);
                }
            }
        }
        out
    }

    pub fn manual_dungeon_flags_for_achieve(&self, achieve_id: u32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for group in self.rows("Manual", "manual_dungeon") {
            for item in array_field(group, "manual_dungeon_items") {
                if let Some(flag_id) = u32_field(item, "flag_i_d")
                    && let Some(did) = self
                        .flag_relations(flag_id)
                        .into_iter()
                        .find(|&id| self.dungeon_row(id).is_some())
                    && self.dungeon_quest_achieves(did).contains(&achieve_id)
                {
                    out.push((flag_id, did));
                }
            }
        }
        out
    }

    pub fn area_id_for_challenge(&self, challenge_id: u32) -> Option<u32> {
        self.rows("Area", "area_relation_data")
            .iter()
            .find_map(|group| {
                array_field(group, "area_relation_data_group")
                    .any(|entry| u32_field(entry, "challenge_i_d") == Some(challenge_id))
                    .then(|| u32_field(group, "i_d"))
                    .flatten()
            })
    }

    pub fn area_id_for_riddle(&self, riddle_id: u32) -> Option<u32> {
        self.rows("Area", "area_relation_data")
            .iter()
            .find_map(|group| {
                array_field(group, "area_relation_data_group")
                    .any(|entry| u32_field(entry, "riddle_i_d") == Some(riddle_id))
                    .then(|| u32_field(group, "i_d"))
                    .flatten()
            })
    }

    pub fn area_id_for_scenic(&self, scenic_id: u32) -> Option<u32> {
        self.rows("Area", "area_relation_data")
            .iter()
            .find_map(|group| {
                array_field(group, "area_relation_data_group")
                    .any(|entry| u32_field(entry, "scenic_i_d") == Some(scenic_id))
                    .then(|| u32_field(group, "i_d"))
                    .flatten()
            })
    }

    pub fn area_collection_for_item(&self, item_id: u32) -> Option<(u32, u32)> {
        const COLS: &[(&str, u32)] = &[
            ("collect_file_i_d", 12),
            ("collect_item_i_d", 13),
            ("collect_book_i_d", 14),
            ("collect_tape_i_d", 15),
            ("collect_portal_i_d", 16),
            ("collect_data_i_d", 17),
        ];
        self.rows("Area", "area_relation_data")
            .iter()
            .find_map(|group| {
                let area_id = u32_field(group, "i_d")?;
                array_field(group, "area_relation_data_group").find_map(|entry| {
                    COLS.iter()
                        .find(|&&(col, _)| u32_field(entry, col) == Some(item_id))
                        .map(|&(_, cond)| (area_id, cond))
                })
            })
    }

    pub fn is_area_mission_achieve(&self, achieve_id: u32) -> bool {
        self.rows("Area", "area_mission_data").iter().any(|group| {
            array_field(group, "area_mission_data_group")
                .any(|entry| u32_field(entry, "achieve_condition_i_d") == Some(achieve_id))
        })
    }

    pub fn daily_task_reward_row(&self, step: u32) -> Option<&Value> {
        self.rows("DailyTask", "daily_task_reward")
            .iter()
            .find(|row| u32_field(row, "i_d") == Some(step) || u32_field(row, "step") == Some(step))
    }

    pub fn character_row(&self, character_id: u32) -> Option<&Value> {
        self.row("Character", "character", character_id)
    }

    pub fn character_level_tier(&self, character_id: u32, level: u32) -> Option<(u32, u32, f64)> {
        let char_row = self.character_row(character_id)?;
        let growth_id = u32_field(char_row, "growth_level_i_d").unwrap_or(1);
        let level_table = self.row("Character", "level", growth_id)?;
        let infos = level_table.get("level_info").and_then(Value::as_array)?;
        let entry = infos
            .iter()
            .find(|row| u32_field(row, "level") == Some(level))?;
        let need_player_level = u32_field(entry, "need_player_level").unwrap_or(1);
        let need_exp = u32_field(entry, "need_exp")?;
        let exp_to_coin = entry
            .get("exp_to_coin")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        Some((need_player_level, need_exp, exp_to_coin))
    }

    pub fn character_level_break_tier(
        &self,
        character_id: u32,
        current_max_level: u32,
    ) -> Option<(u32, Vec<(u32, u32)>)> {
        let char_row = self.character_row(character_id)?;
        let rule_id = u32_field(char_row, "rule_i_d").unwrap_or(character_id);
        let rule_row = self.row("Character", "level_rule", rule_id)?;
        let entries = rule_row.get("level_rule_info").and_then(Value::as_array)?;
        let entry = entries
            .iter()
            .find(|row| u32_field(row, "top_level") == Some(current_max_level))?;
        let next_max = u32_field(entry, "top_max_level")?;
        let costs = parse_need_items(entry.get("rule_need_item"));
        Some((next_max, costs))
    }

    pub fn initial_character_max_level(&self, character_id: u32) -> u32 {
        self.character_row(character_id)
            .and_then(|char_row| {
                let rule_id = u32_field(char_row, "rule_i_d").unwrap_or(character_id);
                let rule_row = self.row("Character", "level_rule", rule_id)?;
                rule_row
                    .get("level_rule_info")
                    .and_then(Value::as_array)?
                    .iter()
                    .filter_map(|row| u32_field(row, "top_level"))
                    .min()
            })
            .unwrap_or(20)
    }

    /// Portrait of `Head.head` that an achievement about a character unlocks.
    pub fn head_for_achieve(&self, achieve_id: u32) -> Option<u32> {
        self.rows("Head", "head")
            .iter()
            .find(|row| u32_field(row, "achieve_condition_i_d") == Some(achieve_id))
            .and_then(|row| u32_field(row, "i_d"))
    }

    pub fn character_break_level(&self, character_id: u32, max_level: u32) -> u32 {
        let Some(char_row) = self.character_row(character_id) else {
            return 0;
        };
        let rule_id = u32_field(char_row, "rule_i_d").unwrap_or(character_id);
        let Some(rule_row) = self.row("Character", "level_rule", rule_id) else {
            return 0;
        };
        rule_row
            .get("level_rule_info")
            .and_then(Value::as_array)
            .map_or(0, |entries| {
                u32::try_from(
                    entries
                        .iter()
                        .filter(|row| {
                            u32_field(row, "top_max_level")
                                .is_some_and(|cap| cap > 0 && cap <= max_level)
                        })
                        .count(),
                )
                .unwrap_or(u32::MAX)
            })
    }

    pub fn character_star_cost(&self, character_id: u32, next_star: u32) -> Option<(u32, u32)> {
        let char_row = self.character_row(character_id)?;
        let repeat_item_id = u32_field(char_row, "repeat_item_i_d")?;
        let star_id = u32_field(char_row, "star_effect_i_d").unwrap_or(1);
        let star_row = self
            .row("Character", "character_star", star_id)
            .or_else(|| self.row("Character", "character_star", 1))?;
        let entries = star_row.get("star_info").and_then(Value::as_array)?;
        let entry = entries
            .iter()
            .find(|row| u32_field(row, "star") == Some(next_star))?;
        let item_num = u32_field(entry, "item_num")?;
        Some((repeat_item_id, item_num))
    }

    pub fn character_achieves(&self, character_id: u32) -> Vec<CharacterAchieveEntry> {
        let Some(char_row) = self.character_row(character_id) else {
            return Vec::new();
        };
        let achieve_id = u32_field(char_row, "character_achieve_i_d").unwrap_or(character_id);
        let Some(row) = self.row("Character", "character_achieve", achieve_id) else {
            return Vec::new();
        };
        row.get("achieve_info")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some(CharacterAchieveEntry {
                    achieve_id: u32_field(entry, "achieve_i_d")?,
                    item_id: u32_field(entry, "item_i_d").unwrap_or(0),
                    item_count: u32_field(entry, "item_count").unwrap_or(0),
                })
            })
            .collect()
    }

    pub fn character_achieve_rewards(&self, character_id: u32) -> Vec<CharacterAchieveRewardEntry> {
        let Some(char_row) = self.character_row(character_id) else {
            return Vec::new();
        };
        let reward_id = u32_field(char_row, "achieve_reward_i_d").unwrap_or(character_id);
        let Some(row) = self.row("Character", "character_achieve_reward", reward_id) else {
            return Vec::new();
        };
        row.get("achieve_reward_info")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some(CharacterAchieveRewardEntry {
                    num: u32_field(entry, "num")?,
                    unlock_item_id: u32_field(entry, "unlock_item_i_d").unwrap_or(0),
                    unlock_item_count: u32_field(entry, "unlock_item_count").unwrap_or(0),
                    reward_item_id: u32_field(entry, "reward_item_i_d")?,
                    reward_item_count: u32_field(entry, "reward_item_count").unwrap_or(1).max(1),
                    is_payment: u32_field(entry, "new_reward_price_type").unwrap_or(0) != 0,
                })
            })
            .collect()
    }

    pub fn spell_level_cost(&self, skill_id: u32, current_level: u32) -> Option<Vec<(u32, u32)>> {
        let spell = self.row("Spell", "spell_info", skill_id)?;
        let configs = spell
            .get("spell_configure_items")
            .and_then(Value::as_array)?;
        let entry = configs
            .iter()
            .find(|row| u32_field(row, "level") == Some(current_level))?;
        let cost_id = u32_field(entry, "cost_i_d")?;
        let cost_row = self.row("Spell", "spell_level_up_info", cost_id)?;
        let items = cost_row
            .get("spell_level_up_info_item")
            .and_then(Value::as_array)?;
        let mut costs = Vec::new();
        for item in items {
            let ids = item.get("item_i_d").and_then(Value::as_array)?;
            let nums = item.get("num").and_then(Value::as_array)?;
            for (id_v, num_v) in ids.iter().zip(nums.iter()) {
                let id = u32::try_from(id_v.as_u64()?).ok()?;
                let num = u32::try_from(num_v.as_u64()?).ok()?;
                costs.push((id, num));
            }
        }
        Some(costs)
    }

    pub fn weapon_row(&self, weapon_id: u32) -> Option<&Value> {
        self.row("Weapon", "weapon", weapon_id)
    }

    pub fn weapon_system_type(&self, weapon_id: u32) -> Option<u32> {
        let row = self.weapon_row(weapon_id)?;
        u32_field(row, "new_weapon_system_type")
    }

    pub fn weapon_property_tier(&self, weapon_id: u32, level: u32) -> Option<WeaponStatTemplate> {
        let weapon = self.weapon_row(weapon_id)?;
        let prop_id = u32_field(weapon, "weapon_property_i_d")?;
        let prop_row = self.row("Weapon", "weapon_property", prop_id)?;
        let entries = prop_row
            .get("weapon_property_group_info")
            .and_then(Value::as_array)?;
        let tier = entries
            .iter()
            .find(|entry| {
                let min_lv = u32_field(entry, "min_level").unwrap_or(1);
                let max_lv = u32_field(entry, "max_level").unwrap_or(u32::MAX);
                (min_lv..=max_lv).contains(&level)
            })
            .or_else(|| entries.first())?;
        let f = |key: &str| {
            tier.get(key)
                .and_then(Value::as_f64)
                .map_or(0, |v| (v.max(0.0).round()) as u32)
        };
        Some(WeaponStatTemplate {
            min_attack: f("min_attack"),
            max_attack: f("max_attack"),
            min_damage_balance: tier
                .get("min_damage_balance")
                .and_then(Value::as_f64)
                .map_or(100, |v| GearUnits::RatioToPoints.encode(v)),
            min_critical_ratio: tier
                .get("min_critical_ratio")
                .and_then(Value::as_f64)
                .map_or(0, |v| GearUnits::RatioToPoints.encode(v)),
            strengthen_id: u32_field(tier, "strengthen_i_d").unwrap_or(0),
            disassemble_id: u32_field(tier, "disassemble_i_d").unwrap_or(0),
        })
    }

    /// Cost of the next strength level. The client adds its bonus to the base stat by itself.
    pub fn weapon_strengthen_step(
        &self,
        weapon_id: u32,
        level: u32,
        next_strength_level: u32,
    ) -> Option<Vec<(u32, u32)>> {
        let tier = self.weapon_property_tier(weapon_id, level)?;
        let row = self.row("Weapon", "weapon_strengthen", tier.strengthen_id)?;
        let entries = row
            .get("weapon_strengthen_group_info")
            .and_then(Value::as_array)?;
        let step = entries
            .iter()
            .find(|entry| u32_field(entry, "level") == Some(next_strength_level))?;
        Some(parse_need_items(step.get("weapon_strength_need_item")))
    }

    pub fn weapon_disassemble_items(
        &self,
        weapon_id: u32,
        level: u32,
    ) -> Option<Vec<DisassembleDrop>> {
        let tier = self.weapon_property_tier(weapon_id, level)?;
        let row = self.row("Weapon", "weapon_disassemble", tier.disassemble_id)?;
        let entries = row
            .get("weapon_disassemble_item")
            .and_then(Value::as_array)?;
        Some(parse_disassemble_entries(entries))
    }

    pub fn armor_row(&self, armor_id: u32) -> Option<&Value> {
        self.row("Armor", "armor", armor_id)
    }

    pub fn armor_property_tier(&self, armor_id: u32, level: u32) -> Option<ArmorStatTemplate> {
        let armor = self.armor_row(armor_id)?;
        let equip_type = self.armor_slot(armor_id)?;
        let prop_id = u32_field(armor, "armor_property_i_d")?;
        let prop_row = self.row("Armor", "armor_property", prop_id)?;
        let entries = prop_row
            .get("armor_property_group_info")
            .and_then(Value::as_array)?;
        let tier = entries
            .iter()
            .find(|entry| {
                let min_lv = u32_field(entry, "min_level").unwrap_or(1);
                let max_lv = u32_field(entry, "max_level").unwrap_or(u32::MAX);
                (min_lv..=max_lv).contains(&level)
            })
            .or_else(|| entries.first())?;
        let main_property_val = tier
            .get("min_ext_hp")
            .and_then(Value::as_f64)
            .map_or(0, |v| v.max(0.0).round() as u32);
        Some(ArmorStatTemplate {
            equip_type,
            main_property_type: 1,
            main_property_val,
            strengthen_id: u32_field(tier, "strengthen_i_d").unwrap_or(0),
            disassemble_id: u32_field(tier, "disassemble_i_d").unwrap_or(0),
        })
    }

    /// The value a main stat had before versions before W6.0.0 added strength bonuses to it, or
    /// `None` when `stored` needs no repair. Those versions added `add_attack` to weapons and
    /// `add_ext_hp` to modules, whatever their main stat was, at every step they strengthened. The
    /// tables bound the base value at each level, so taking the steps back one by one ends at the
    /// only value that fits. More than one that fits is left alone.
    pub fn base_before_strength_bonus(
        &self,
        weapon: bool,
        config_id: u32,
        level: u32,
        main_property_type: u32,
        strength_level: u32,
        stored: u32,
    ) -> Option<u32> {
        let (sheet, entry, link, tiers, group, column, units, step_sheet, steps, bonus) = if weapon
        {
            (
                "Weapon",
                self.weapon_row(config_id)?,
                "weapon_property_i_d",
                "weapon_property",
                "weapon_property_group_info",
                "attack",
                GearUnits::CatalogRaw,
                "weapon_strengthen",
                "weapon_strengthen_group_info",
                "add_attack",
            )
        } else {
            let (column, units) = match main_property_type {
                1 => ("hp_percent", GearUnits::RatioToPoints),
                3 => ("attack_percent", GearUnits::RatioToPoints),
                6 => ("defense_percent", GearUnits::RatioToPoints),
                7 => ("critical_ratio", GearUnits::RatioToPoints),
                8 => ("critical_damage_percent", GearUnits::RatioToPoints),
                34 => ("recover_percent", GearUnits::RatioToPoints),
                39 => ("ext_attack", GearUnits::CatalogRaw),
                40 => ("ext_defense", GearUnits::CatalogRaw),
                41 => ("ext_hp", GearUnits::CatalogRaw),
                _ => return None,
            };
            (
                "Armor",
                self.armor_row(config_id)?,
                "armor_property_i_d",
                "armor_property",
                "armor_property_group_info",
                column,
                units,
                "armor_strengthen",
                "armor_strengthen_group_info",
                "add_ext_hp",
            )
        };
        let property = self.row(sheet, tiers, u32_field(entry, link)?)?;
        let (tier, min_level, max_level) = array_field(property, group).find_map(|tier| {
            let bounds = (u32_field(tier, "min_level")?, u32_field(tier, "max_level")?);
            (bounds.0..=bounds.1)
                .contains(&level)
                .then_some((tier, bounds.0, bounds.1))
        })?;
        let number = |key: &str| tier.get(key).and_then(Value::as_f64);
        let (from, to) = (
            number(&format!("min_{column}"))?,
            number(&format!("max_{column}"))?,
        );
        let part = f64::from(level - min_level) / f64::from((max_level - min_level).max(1));
        let full = from + (to - from) * part;
        // One unit of slack for the rounding on either side.
        let low = units
            .encode(full * number("min_float_value")?)
            .saturating_sub(1);
        let high = units.encode(full * number("max_float_value")?) + 1;
        if stored <= high {
            return None;
        }
        let row = self.row(sheet, step_sheet, u32_field(tier, "strengthen_i_d")?)?;
        let mut left = i64::from(stored);
        let mut found = None;
        for step in (1..=strength_level).rev() {
            let added = array_field(row, steps)
                .find(|entry| u32_field(entry, "level") == Some(step))?
                .get(bonus)?
                .as_f64()?;
            left -= added.round() as i64;
            if (i64::from(low)..=i64::from(high)).contains(&left)
                && found.replace(left as u32).is_some()
            {
                return None;
            }
        }
        found
    }

    /// Cost of the next strength level. The client adds its bonus to the base stat by itself.
    pub fn armor_strengthen_step(
        &self,
        armor_id: u32,
        level: u32,
        next_strength_level: u32,
    ) -> Option<Vec<(u32, u32)>> {
        let tier = self.armor_property_tier(armor_id, level)?;
        let row = self.row("Armor", "armor_strengthen", tier.strengthen_id)?;
        let entries = row
            .get("armor_strengthen_group_info")
            .and_then(Value::as_array)?;
        let step = entries
            .iter()
            .find(|entry| u32_field(entry, "level") == Some(next_strength_level))?;
        Some(parse_need_items(step.get("armor_strength_need_item")))
    }

    pub fn armor_disassemble_items(
        &self,
        armor_id: u32,
        level: u32,
    ) -> Option<Vec<DisassembleDrop>> {
        let tier = self.armor_property_tier(armor_id, level)?;
        let row = self.row("Armor", "armor_disassemble", tier.disassemble_id)?;
        let entries = row
            .get("armor_disassemble_item")
            .and_then(Value::as_array)?;
        Some(parse_disassemble_entries(entries))
    }

    pub fn poster_max_star(&self, poster_id: u32) -> Option<u32> {
        let poster = self.row("Poster", "poster", poster_id)?;
        let prop_id = u32_field(poster, "property_i_d").unwrap_or(poster_id);
        let prop = self.row("Poster", "poster_property", prop_id)?;
        let entries = prop
            .get("poster_property_group_info")
            .and_then(Value::as_array)?;
        entries
            .iter()
            .filter_map(|row| u32_field(row, "star"))
            .max()
            .filter(|&max| max > 0)
    }

    pub fn inscription_row(&self, id: u32) -> Option<&Value> {
        self.row("Inscription", "inscription", id)
    }

    pub fn fashion_row(&self, id: u32) -> Option<&Value> {
        self.row("Fashion", "fashion_info", id)
    }

    pub fn dye_data_row(&self, id: u32) -> Option<&Value> {
        self.row("DyeStuff", "dye_data", id)
    }

    pub fn head_row(&self, id: u32) -> Option<&Value> {
        self.row("Head", "head", id)
    }

    // --- Batch 4: Combat & Dungeon ---

    pub fn dungeon_row(&self, dungeon_id: u32) -> Option<&Value> {
        self.row("Dungeon", "dungeon", dungeon_id)
    }

    pub fn dungeon_prereq_id(&self, dungeon_id: u32) -> Option<u32> {
        let row = self.dungeon_row(dungeon_id)?;
        u32_field(row, "dungeon_i_d").filter(|&id| id != 0)
    }

    pub fn dungeon_is_abyss(&self, dungeon_id: u32) -> bool {
        self.dungeon_row(dungeon_id)
            .and_then(|r| u32_field(r, "new_mission_type"))
            == Some(8)
    }

    pub fn dungeon_spawn_points(&self, dungeon_id: u32) -> Vec<([f64; 3], [f64; 3])> {
        let Some(asset) = self.dungeon_asset(dungeon_id) else {
            return Vec::new();
        };
        array_field(asset, "Born")
            .map(|entry| {
                let pos = &entry["Position"];
                let rot = &entry["Rotation"];
                (
                    [
                        pos["x"].as_f64().unwrap_or(0.0),
                        pos["y"].as_f64().unwrap_or(0.0),
                        pos["z"].as_f64().unwrap_or(0.0),
                    ],
                    [
                        rot["x"].as_f64().unwrap_or(0.0),
                        rot["y"].as_f64().unwrap_or(0.0),
                        rot["z"].as_f64().unwrap_or(0.0),
                    ],
                )
            })
            .collect()
    }

    pub fn dungeon_quest_achieves(&self, dungeon_id: u32) -> Vec<u32> {
        let Some(row) = self.dungeon_row(dungeon_id) else {
            return Vec::new();
        };
        let Some(quest_id) =
            u32_field(row, "dengeon_quest_i_d").or_else(|| u32_field(row, "dungeon_quest_i_d"))
        else {
            return Vec::new();
        };
        self.row("Dungeon", "dungeon_quest", quest_id)
            .and_then(|q| q.get("dungeon_quest_group_info"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| u32_field(e, "achieve_condition_i_d"))
            .collect()
    }

    pub fn battle_encounter_row(&self, id: u32) -> Option<&Value> {
        self.row("BattleEncounter", "battle_encounter", id)
    }

    pub fn encounter_has_gift_box(&self, encounter_id: u32) -> Option<u32> {
        let row = self.battle_encounter_row(encounter_id)?;
        // Only true special encounters (`is_special: true`, 13/428 in CN Nov25) carry overworld gift boxes.
        if row.get("is_special").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        self.default_encounter_box_id()
    }

    pub fn flag_row(&self, id: u32) -> Option<&Value> {
        self.row("Flag", "flag", id)
    }

    pub fn flag_ids_for_battle(&self, battle_id: u32) -> Vec<u32> {
        self.rows("Flag", "flag")
            .iter()
            .filter(|row| {
                array_field(row, "flag_group_info")
                    .any(|g| u32_field(g, "relation_i_d") == Some(battle_id))
            })
            .filter_map(|row| u32_field(row, "i_d"))
            .collect()
    }

    pub fn world_mission_matches(&self, flag: u32, battle: u32, mission: i32, scene: u32) -> bool {
        matches!(mission, 0 | 2 | 3 | 4 | 6)
            && self.flag_row(flag).is_some_and(|row| {
                u32_field(row, "scene_i_d") == Some(scene)
                    && array_field(row, "flag_group_info").any(|group| {
                        u32_field(group, "relation_i_d") == Some(battle)
                            && u32_field(group, "new_mission_type").unwrap_or(0) == mission as u32
                    })
            })
    }

    pub fn flag_relations(&self, flag_id: u32) -> Vec<u32> {
        let Some(row) = self.flag_row(flag_id) else {
            return Vec::new();
        };
        array_field(row, "flag_group_info")
            .filter_map(|g| u32_field(g, "relation_i_d"))
            .collect()
    }

    /// Whether a flag marks a place that is on the map without a quest. The client's
    /// `EMissionType` tells places from battles: a scenic spot is on the map unless a main quest
    /// sends the player to see it, and a dungeon is there unless the in-game manual says it has to
    /// be unlocked first.
    pub fn is_default_scene_flag(&self, flag_id: u32) -> bool {
        const FINISH_MISSION: u32 = 4;
        let Some(flag) = self.flag_row(flag_id) else {
            return false;
        };
        array_field(flag, "flag_group_info").any(|mission| {
            match u32_field(mission, "new_mission_type").unwrap_or(0) {
                MISSION_SCENIC_SPOT => u32_field(mission, "relation_i_d")
                    .is_some_and(|spot| !self.main_quest_asks_for(FINISH_MISSION, spot)),
                MISSION_DUNGEON | MISSION_RESOURCE_DUNGEON => self.manual_lists_from_start(flag_id),
                _ => false,
            }
        })
    }

    fn main_quest_asks_for(&self, condition_kind: u32, target: u32) -> bool {
        const MAIN_QUEST: u32 = 1;
        let conditions: Vec<u32> = self
            .rows("Achieve", "achieve")
            .iter()
            .filter(|row| {
                u32_field(row, "new_achieve_condition") == Some(condition_kind)
                    && array_field(row, "param").any(|v| v.as_u64() == Some(u64::from(target)))
            })
            .filter_map(|row| u32_field(row, "i_d"))
            .collect();
        !conditions.is_empty()
            && self
                .rows("Quest", "quest")
                .iter()
                .filter(|quest| u32_field(quest, "new_type") == Some(MAIN_QUEST))
                .filter_map(|quest| u32_field(quest, "i_d"))
                .any(|quest| {
                    self.quest_condition_ids(quest)
                        .iter()
                        .any(|id| conditions.contains(id))
                })
    }

    fn manual_lists_from_start(&self, flag_id: u32) -> bool {
        [
            ("manual", "manual_items"),
            ("manual_dungeon", "manual_dungeon_items"),
        ]
        .into_iter()
        .flat_map(|(table, list)| {
            self.rows("Manual", table)
                .iter()
                .flat_map(move |page| array_field(page, list))
        })
        .any(|entry| {
            u32_field(entry, "flag_i_d") == Some(flag_id)
                && entry.get("is_show_unlock").and_then(Value::as_bool) != Some(true)
        })
    }

    pub fn quest_condition_ids(&self, quest_id: u32) -> Vec<u32> {
        self.quest_condition_sets(quest_id)
            .into_iter()
            .flatten()
            .collect()
    }

    pub fn quest_condition_sets(&self, quest_id: u32) -> Vec<Vec<u32>> {
        let Some(q_row) = self.quest_row(quest_id) else {
            return Vec::new();
        };
        let Some(group_id) = u32_field(q_row, "condition_set_group_i_d") else {
            return Vec::new();
        };
        let Some(group) = self.row("Quest", "condition_set_group", group_id) else {
            return Vec::new();
        };
        array_field(group, "quest_condition_set")
            .map(|set| {
                array_field(set, "achieve_condition_i_d")
                    .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                    .collect()
            })
            .collect()
    }

    pub fn achieve_count_param(&self, achieve_id: u32) -> u32 {
        self.achieve_row(achieve_id)
            .and_then(|r| u32_field(r, "count_param"))
            .unwrap_or(1)
            .max(1)
    }

    pub fn quest_is_immed_reward(&self, quest_id: u32) -> bool {
        self.quest_row(quest_id)
            .and_then(|r| r.get("is_immed_reward"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// A SideQuest in the event list has a tracked flag and a FinishMission
    /// condition. Cross-check the two joins before assigning its battle.
    pub fn event_mission(&self, quest: u32) -> Option<(u32, u32, u32)> {
        let cfg = self.quest_row(quest)?;
        if u32_field(cfg, "new_type") != Some(2) || self.quest_is_immed_reward(quest) {
            return None;
        }
        let resources = self.row("Quest", "quest_resource", quest)?;
        let resource = array_field(resources, "quest_resource_items")
            .find(|r| u32_field(r, "new_quest_resource_type") == Some(1))?;
        let flag = u32_field(resource, "quest_resource_i_d")?;
        let scene = u32_field(resource, "scene_i_d")?;
        let conditions = self.quest_condition_ids(quest);
        let &[condition] = conditions.as_slice() else {
            return None;
        };
        let achieve = self.achieve_row(condition)?;
        if u32_field(achieve, "new_achieve_condition") != Some(4)
            || u32_field(self.flag_row(flag)?, "scene_i_d") != Some(scene)
        {
            return None;
        }
        let battle = u32::try_from(achieve["param"][0].as_u64()?).ok()?;
        self.flag_relations(flag)
            .contains(&battle)
            .then_some((scene, flag, battle))
    }

    pub fn quest_next_in_group(&self, quest_id: u32) -> Option<u32> {
        let rows = self.rows("Quest", "quest");
        let idx = rows
            .iter()
            .position(|r| u32_field(r, "i_d") == Some(quest_id))?;
        let group = u32_field(&rows[idx], "quest_group").filter(|&g| g != 0)?;
        let next = rows.get(idx + 1)?;
        if u32_field(next, "quest_group") == Some(group) {
            u32_field(next, "i_d")
        } else {
            None
        }
    }

    /// The first completion pays `first_reward` instead of `reward`, never both.
    /// Source: the client's side quest page (`UIPlotTasksSystem.OnClickSidePageButton`)
    /// shows `FirstReward` when `CompleteTimes` is 0 and `Reward` otherwise.
    pub fn quest_reward_id(&self, quest_id: u32, first_clear: bool) -> Option<u32> {
        let cfg = self.quest_row(quest_id)?;
        if first_clear {
            u32_field(cfg, "first_reward")
                .filter(|&id| id != 0)
                .or_else(|| u32_field(cfg, "reward").filter(|&id| id != 0))
        } else {
            u32_field(cfg, "reward").filter(|&id| id != 0)
        }
    }

    /// Resolves `Achieve` condition `37` (`QuestTalk`) from either the achieve ID
    /// (`NpcSystem.<QuestDialog>g__OnDialogFinish`) or dialog ID (`param[1]`).
    /// Never matches raw `param[0]` (`npc_id`) alone.
    pub fn quest_talk_pair(&self, req_id: u32) -> Option<(u32, u32)> {
        if req_id == 0 {
            return None;
        }
        for row in self.rows("Achieve", "achieve") {
            if u32_field(row, "new_achieve_condition") != Some(37) {
                continue;
            }
            let Some(achieve_id) = u32_field(row, "i_d") else {
                continue;
            };
            let params: Vec<u32> = array_field(row, "param")
                .filter_map(|v| u32::try_from(v.as_u64()?).ok())
                .collect();
            if params.len() < 2 {
                continue;
            }
            let (npc_id, dialog_id) = (params[0], params[1]);
            if achieve_id == req_id || dialog_id == req_id {
                return Some((npc_id, dialog_id));
            }
        }
        None
    }

    pub fn scene_id_for_area(&self, area_id: u32) -> Option<u32> {
        self.rows("Area", "area_data").iter().find_map(|row| {
            let matches = array_field(row, "area_data_group")
                .any(|entry| u32_field(entry, "area_i_d") == Some(area_id));
            matches.then(|| u32_field(row, "i_d")).flatten()
        })
    }

    pub fn gacha_quest_unlock(&self) -> Option<(u32, u32)> {
        let vals = self.global_config_str_list("Gacha_QuestUnlock");
        let quest_id = vals.first()?.parse::<u32>().ok()?;
        let gacha_id = vals.get(1)?.parse::<u32>().ok()?;
        Some((quest_id, gacha_id))
    }

    pub fn story_quest_chain(&self, story_id: u32) -> Vec<u32> {
        let Some(start) = self
            .story_row(story_id)
            .and_then(|r| u32_field(r, "quest_i_d"))
            .filter(|&id| id != 0)
        else {
            return Vec::new();
        };
        let mut chain = Vec::new();
        let mut cur = Some(start);
        while let Some(id) = cur {
            if chain.contains(&id) || chain.len() >= 64 {
                break;
            }
            chain.push(id);
            cur = self.quest_next_in_group(id);
        }
        chain
    }

    pub fn flag_ids_for_achieve_conditions(&self, condition_ids: &[u32]) -> Vec<u32> {
        let mut params = std::collections::BTreeSet::new();
        for &cid in condition_ids {
            if let Some(ach) = self.row("Achieve", "achieve", cid) {
                for v in array_field(ach, "param") {
                    if let Some(p) = v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                        params.insert(p);
                    }
                }
            }
        }
        if params.is_empty() {
            return Vec::new();
        }
        self.rows("Flag", "flag")
            .iter()
            .filter(|row| {
                array_field(row, "flag_group_info")
                    .any(|g| u32_field(g, "relation_i_d").is_some_and(|r| params.contains(&r)))
            })
            .filter_map(|row| u32_field(row, "i_d"))
            .collect()
    }

    pub fn achieve_ids_for_battle(&self, battle_id: u32) -> Vec<u32> {
        self.rows("Achieve", "achieve")
            .iter()
            .filter(|row| {
                u32_field(row, "new_achieve_condition").is_none_or(|kind| kind == 4)
                    && array_field(row, "param").any(|v| v.as_u64() == Some(u64::from(battle_id)))
            })
            .filter_map(|row| u32_field(row, "i_d"))
            .collect()
    }

    pub fn scene_visible_flag_ids(
        &self,
        scene_id: u32,
        unlocked_manual_flags: &std::collections::BTreeSet<u32>,
        active_quest_conditions: &[u32],
        finished_battles: &std::collections::BTreeSet<u32>,
    ) -> Vec<u32> {
        let quest_flags: std::collections::BTreeSet<u32> = self
            .flag_ids_for_achieve_conditions(active_quest_conditions)
            .into_iter()
            .collect();
        self.rows("Flag", "flag")
            .iter()
            .filter(|row| u32_field(row, "scene_i_d") == Some(scene_id))
            .filter_map(|row| {
                let flag_id = u32_field(row, "i_d")?;
                let finished = |mission: &Value| {
                    u32_field(mission, "relation_i_d")
                        .is_some_and(|r| finished_battles.contains(&r))
                };
                let is_spot = |mission: &Value| {
                    u32_field(mission, "new_mission_type") == Some(MISSION_SCENIC_SPOT)
                };
                // A finished battle leaves the map; a scenic spot stays once it has been seen.
                if array_field(row, "flag_group_info").any(|m| finished(m) && !is_spot(m)) {
                    return None;
                }
                let visible = quest_flags.contains(&flag_id)
                    || unlocked_manual_flags.contains(&flag_id)
                    || array_field(row, "flag_group_info").any(|m| finished(m) && is_spot(m))
                    || self.is_default_scene_flag(flag_id);
                visible.then_some(flag_id)
            })
            .collect()
    }

    pub fn monster_row(&self, id: u32) -> Option<&Value> {
        self.row("Monster", "monster_character_data", id)
    }

    pub fn monster_tag(&self, id: u32) -> Option<u32> {
        u32_field(self.monster_row(id)?, "new_tag")
    }

    pub fn abyss_season_row(&self, season_id: u32) -> Option<&Value> {
        self.row("Abyss", "abyss_season", season_id)
    }

    pub fn abyss_latest_season_id(&self) -> u32 {
        self.rows("Abyss", "abyss_season")
            .iter()
            .filter_map(|r| u32_field(r, "i_d"))
            .max()
            .unwrap_or(1)
    }

    pub fn abyss_active_season_id(&self, client_secs: i64) -> u32 {
        let pairs: Vec<(u32, String, String)> = self
            .rows("Abyss", "abyss_season")
            .iter()
            .filter_map(|r| {
                let sid = u32_field(r, "i_d")?;
                let start = r
                    .get("start_time")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let end = r
                    .get("end_time")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Some((sid, start, end))
            })
            .collect();
        if pairs.is_empty() {
            return self.abyss_latest_season_id();
        }
        abyss_active_season_from_rows(&pairs, client_secs)
    }

    pub fn abyss_season_unlock_dungeon(&self, season_id: u32) -> Option<u32> {
        self.abyss_season_row(season_id)
            .and_then(|r| u32_field(r, "unlock_dungeon_i_d"))
            .filter(|&id| id != 0)
    }

    pub fn abyss_stage_meta(&self, season_id: u32, dungeon_id: u32) -> Option<bool> {
        let season = self.abyss_season_row(season_id)?;
        let stage_id = u32_field(season, "season_stage").unwrap_or(season_id);
        let group = self
            .row("Abyss", "abyss_stage", stage_id)?
            .get("abyss_stage_group_info")?
            .as_array()?;
        group.iter().find_map(|e| {
            (u32_field(e, "dungeon_i_d") == Some(dungeon_id)).then(|| {
                e.get("is_double_team")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            })
        })
    }

    pub fn abyss_find_stage_season(
        &self,
        dungeon_id: u32,
        active_season_id: u32,
    ) -> Option<(u32, bool)> {
        for sid in [ABYSS_REGULAR_SEASON_ID, active_season_id] {
            if let Some(is_double) = self.abyss_stage_meta(sid, dungeon_id) {
                return Some((sid, is_double));
            }
        }
        for row in self.rows("Abyss", "abyss_season") {
            let Some(sid) = u32_field(row, "i_d") else {
                continue;
            };
            if let Some(is_double) = self.abyss_stage_meta(sid, dungeon_id) {
                return Some((sid, is_double));
            }
        }
        None
    }

    pub fn abyss_stage_entries(&self, season_id: u32) -> Vec<(u32, bool)> {
        let Some(season) = self.abyss_season_row(season_id) else {
            return Vec::new();
        };
        let stage_id = u32_field(season, "season_stage").unwrap_or(season_id);
        self.row("Abyss", "abyss_stage", stage_id)
            .and_then(|s| s.get("abyss_stage_group_info"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let id = u32_field(e, "dungeon_i_d")?;
                let is_challenge = e
                    .get("is_challenge_dungeon")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Some((id, is_challenge))
            })
            .collect()
    }

    pub fn abyss_stage_dungeons(&self, season_id: u32) -> Vec<u32> {
        self.abyss_stage_entries(season_id)
            .into_iter()
            .map(|(id, _)| id)
            .collect()
    }

    pub fn abyss_non_challenge_stage_dungeons(&self, season_id: u32) -> Vec<u32> {
        self.abyss_stage_entries(season_id)
            .into_iter()
            .filter_map(|(id, is_challenge)| (!is_challenge).then_some(id))
            .collect()
    }

    pub fn abyss_season_conditions(&self, season_id: u32) -> Vec<u32> {
        let Some(season) = self.abyss_season_row(season_id) else {
            return Vec::new();
        };
        self.row(
            "Abyss",
            "season_achieve",
            u32_field(season, "season_achieve").unwrap_or(season_id),
        )
        .into_iter()
        .flat_map(|r| array_field(r, "season_achieve_group_info"))
        .filter_map(|r| u32_field(r, "achieve_i_d"))
        .collect()
    }
    pub fn abyss_season_achieve_reward(&self, season_id: u32, condition_id: u32) -> Option<u32> {
        let season = self.abyss_season_row(season_id)?;
        let achieve_group_id = u32_field(season, "season_achieve").unwrap_or(season_id);
        let group = self.row("Abyss", "season_achieve", achieve_group_id)?;
        group
            .get("season_achieve_group_info")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "achieve_i_d") == Some(condition_id))
            .and_then(|e| u32_field(e, "reward_i_d"))
    }

    pub fn boss_rush_season_row(&self, season_id: u32) -> Option<&Value> {
        self.row("BossRush", "boss_rush_season", season_id)
    }

    pub fn boss_rush_stages(&self, season_id: u32) -> Vec<BossRushStageTemplate> {
        let Some(season) = self.boss_rush_season_row(season_id) else {
            return Vec::new();
        };
        let stage_id = u32_field(season, "season_stage").unwrap_or(season_id);
        self.row("BossRush", "boss_rush_stage", stage_id)
            .and_then(|s| s.get("boss_rush_stage_group_info"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(idx, e)| {
                Some(BossRushStageTemplate {
                    stage_index: i32::try_from(idx).ok()?,
                    dungeon_id: u32_field(e, "dungeon_i_d")?,
                    max_hp: e.get("max_h_p")?.as_u64().filter(|&hp| hp > 0)?,
                    begin_day: u32_field(e, "begin_day").unwrap_or(1).max(1),
                })
            })
            .collect()
    }

    pub fn boss_rush_window(&self, season_id: u32) -> Option<BossRushWindow> {
        let row = self.boss_rush_season_row(season_id)?;
        let start = parse_cn_datetime(row["start_time"].as_str()?)?;
        let end = parse_cn_datetime(row["end_time"].as_str()?)?;
        let show_rank = row["show_rank_time"]
            .as_str()
            .and_then(parse_cn_datetime)
            .unwrap_or(start);
        (start < end).then_some(BossRushWindow {
            start,
            end,
            show_rank,
        })
    }

    pub fn boss_rush_challenge_rules(&self, season_id: u32) -> Option<BossRushChallengeRules> {
        boss_rush_rules(self.boss_rush_season_row(season_id)?)
    }

    /// The ticket and how many of it each day brings. Every season of the data names the same.
    pub fn boss_rush_daily_ticket(&self) -> Option<(u32, u32)> {
        self.rows("BossRush", "boss_rush_season")
            .iter()
            .filter_map(boss_rush_rules)
            .find_map(|rules| Some((rules.ticket?, rules.tickets_per_day)))
            .filter(|&(_, count)| count > 0)
    }

    pub fn boss_rush_stage_open(
        &self,
        season_id: u32,
        stage_index: i32,
        client_seconds: i64,
    ) -> Option<BossRushStageTemplate> {
        let row = self.boss_rush_season_row(season_id)?;
        let stage = self
            .boss_rush_stages(season_id)
            .into_iter()
            .find(|s| s.stage_index == stage_index)?;
        if let Some(window) = self.boss_rush_window(season_id) {
            return (window.stage_opens(stage.begin_day)..=window.end)
                .contains(&client_seconds)
                .then_some(stage);
        }
        (row.get("start_time").is_none() && row.get("end_time").is_none()).then_some(stage)
    }

    pub fn boss_rush_achieve_reward(&self, season_id: u32, achieve_id: u32) -> Option<u32> {
        let season = self.boss_rush_season_row(season_id)?;
        let group_id = u32_field(season, "season_achieve").unwrap_or(season_id);
        let group = self.row("BossRush", "boss_rush_achieve", group_id)?;
        group
            .get("boss_rush_achieve_group_info")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))
            .and_then(|e| u32_field(e, "reward_i_d"))
    }

    /// Where a total score stands among all players of a season, in hundredths of a percent, as
    /// `boss_rush_rank` divides them. The players of the original server are gone, so the scores to
    /// compare with are the ones the game's data adds to every season (`season_rank_add`). The data
    /// gives each group a lowest and a highest score; spreading the group evenly between the two is
    /// this project's choice. No score has no rank.
    pub fn boss_rush_rank_ratio(&self, season_id: u32, score: u64) -> u32 {
        if score == 0 {
            return 0;
        }
        let Some(stuff) = self
            .boss_rush_season_row(season_id)
            .and_then(|season| u32_field(season, "season_rank_add"))
            .and_then(|id| self.row("BossRush", "boss_rush_rank_stuff", id))
        else {
            return 0;
        };
        let (mut all, mut better) = (1_u64, 0_u64);
        for group in array_field(stuff, "boss_rush_rank_stuff_info") {
            let field = |key: &str| group[key].as_u64().unwrap_or(0);
            let (count, low) = (field("num"), field("score_min"));
            let span = field("score_max").saturating_sub(low);
            all += count;
            better += (0..count)
                .filter(|&i| low + span * (2 * i + 1) / (2 * count) > score)
                .count() as u64;
        }
        if all == 1 {
            return 0;
        }
        u32::try_from(((better + 1) * 10_000).div_ceil(all).min(9_999)).unwrap_or(9_999)
    }

    /// The reward of a rank. The ranges leave out their upper end, as the client reads them
    /// (`BossRushModel.GetBossRushRankGroupInfo`).
    pub fn boss_rush_rank_reward(&self, season_id: u32, ratio: u32) -> Option<u32> {
        let id = u32_field(self.boss_rush_season_row(season_id)?, "season_rank_reward")?;
        let tiers = self.row("BossRush", "boss_rush_rank", id)?;
        array_field(tiers, "boss_rush_rank_group_info")
            .find(|tier| {
                let edge = |at: usize| tier["rank_range"][at].as_u64().unwrap_or(0);
                ratio > 0 && (edge(0)..edge(1)).contains(&u64::from(ratio))
            })
            .and_then(|tier| u32_field(tier, "reward_i_d"))
    }

    /// The season that runs at `now`, or else the last one: the client itself tells the player when
    /// the next one starts (`next_season`, `Text_BossRush_Tips4`).
    pub fn boss_rush_current_season(&self, now: i64) -> Option<u32> {
        self.rows("BossRush", "boss_rush_season")
            .iter()
            .filter_map(|row| u32_field(row, "i_d"))
            .filter_map(|id| Some((self.boss_rush_window(id)?.start, id)))
            .filter(|&(start, _)| start <= now)
            .max()
            .map(|(_, id)| id)
    }

    /// The seasons that are over at `now`, oldest first.
    pub fn boss_rush_seasons_ended(&self, now: i64) -> Vec<u32> {
        let mut ended: Vec<(i64, u32)> = self
            .rows("BossRush", "boss_rush_season")
            .iter()
            .filter_map(|row| u32_field(row, "i_d"))
            .filter_map(|id| Some((self.boss_rush_window(id)?.end, id)))
            .filter(|&(end, _)| end < now)
            .collect();
        ended.sort_unstable();
        ended.into_iter().map(|(_, id)| id).collect()
    }

    // --- Batch 5: Exploration & Ability Systems ---

    pub fn challenge_row(&self, id: u32) -> Option<&Value> {
        self.row("Challenge", "challenge", id)
    }

    pub fn riddle_row(&self, id: u32) -> Option<&Value> {
        self.row("Riddle", "riddle", id)
    }

    pub fn collection_item_row(&self, id: u32) -> Option<&Value> {
        self.row("CollectionItem", "collection_item", id)
    }

    pub fn collection_read_reward(&self, item_id: u32) -> Option<u32> {
        let row = self.collection_item_row(item_id)?;
        let table = match u32_field(row, "new_collection_type")? {
            1 => "collection_item_file",
            2 => "collection_item_item",
            3 => "collection_item_book",
            6 => "collection_item_data",
            _ => return None,
        };
        let id = u32_field(row, "relate_i_d").unwrap_or(item_id);
        u32_field(self.row("CollectionItem", table, id)?, "reward_i_d").filter(|&id| id > 0)
    }

    pub fn collection_photo_reward(&self, item_id: u32) -> Option<u32> {
        self.row("CollectionItem", "collect_item_photo_item", item_id)
            .and_then(|r| u32_field(r, "reward_i_d"))
            .or_else(|| {
                self.collection_item_row(item_id)
                    .and_then(|r| u32_field(r, "reward_i_d"))
            })
    }

    pub fn treasure_box_row(&self, id: u32) -> Option<&Value> {
        self.row("TreasureBox", "treasure_box", id)
            .or_else(|| self.row("TreasureBox", "collection_treasure_box", id))
            .or_else(|| self.row("TreasureBox", "game_treasure_box", id))
            .or_else(|| self.row("TreasureBox", "riddle_treasure_box", id))
            .or_else(|| self.row("TreasureBox", "encounter_treasure_box", id))
    }

    pub fn collection_treasure_box_refresh_seconds(&self, box_id: u32) -> Option<u64> {
        let direct = self
            .row("TreasureBox", "collection_treasure_box", box_id)
            .or_else(|| {
                let tb = self.row("TreasureBox", "treasure_box", box_id)?;
                let relate = u32_field(tb, "relate_i_d").filter(|&id| id != 0)?;
                self.row("TreasureBox", "collection_treasure_box", relate)
            })?;
        array_field(direct, "refresh_time")
            .filter_map(|v| v.as_u64())
            .next()
    }

    pub fn encounter_treasure_box_disappear(&self, box_id: u32) -> (i64, i64) {
        let row = self
            .row("TreasureBox", "encounter_treasure_box", box_id)
            .or_else(|| self.rows("TreasureBox", "encounter_treasure_box").first());
        let auto_disappear = row
            .and_then(|r| r.get("auto_disappear").and_then(Value::as_i64))
            .filter(|&v| v > 0)
            .unwrap_or(180);
        let disappear = row
            .and_then(|r| r.get("disappear").and_then(Value::as_i64))
            .filter(|&v| v > 0)
            .unwrap_or(5);
        (auto_disappear, disappear)
    }

    pub fn default_encounter_box_id(&self) -> Option<u32> {
        if let Some(id) = self.global_config_u32("Encounter_Box_ID")
            && self.treasure_box_row(id).is_some()
        {
            return Some(id);
        }
        self.rows("TreasureBox", "encounter_treasure_box")
            .first()
            .and_then(|r| u32_field(r, "i_d"))
    }

    fn scene_asset(&self, scene_id: u32) -> Option<&Value> {
        self.resources.get("data/ScenesConfigAsset.json")?["Scenes"]
            .as_array()?
            .iter()
            .find(|scene| u32_field(scene, "ID") == Some(scene_id))
    }

    fn dungeon_asset(&self, dungeon_id: u32) -> Option<&Value> {
        self.resources.get("data/ScenesConfigAsset.json")?["Dungeons"]
            .as_array()?
            .iter()
            .find(|dungeon| u32_field(dungeon, "ID") == Some(dungeon_id))
    }

    /// Resolves a dungeon coin placement (`CoinInfos`) independently of `Reward` tables.
    /// Returns `Some(explicit_reward_pool)` when the placement exists; `CoinInfos.ID` is a
    /// star/coin identity, never a `Reward.reward_pool` / `reward_item_pool` fallback key.
    pub fn dungeon_coin_placement(&self, dungeon_id: u32, index: u32) -> Option<Option<u32>> {
        let asset = self.dungeon_asset(dungeon_id)?;
        let mut coins = array_field(asset, "CoinInfos")
            .filter(|row| u32_field(row, "Index").unwrap_or(0) == index);
        let coin = coins.next()?;
        if coins.next().is_some() {
            return None;
        }
        let explicit_pool = u32_field(coin, "RewardID").filter(|&pool| {
            self.row("Reward", "reward_pool", pool).is_some()
                || self.row("Reward", "reward_item_pool", pool).is_some()
        });
        Some(explicit_pool)
    }

    pub fn dungeon_coin_pool(&self, dungeon_id: u32, index: u32) -> Option<u32> {
        self.dungeon_coin_placement(dungeon_id, index).flatten()
    }

    pub fn dungeon_coin_indices(&self, dungeon_id: u32) -> Option<Vec<u32>> {
        let asset = self.dungeon_asset(dungeon_id)?;
        Some(
            array_field(asset, "CoinInfos")
                .map(|row| u32_field(row, "Index").unwrap_or(0))
                .collect(),
        )
    }

    pub fn scene_treasure_boxes(&self, scene_id: u32) -> Option<Vec<(u32, u32)>> {
        let placements = self
            .scene_asset(scene_id)?
            .get("CollectionTreasureInfos")?
            .as_array()?;
        Some(
            placements
                .iter()
                .enumerate()
                .filter_map(|(pos, box_)| {
                    Some((
                        u32_field(box_, "Index").unwrap_or(u32::try_from(pos).unwrap_or(0)),
                        u32_field(box_, "ID")?,
                    ))
                })
                .collect(),
        )
    }

    pub fn dungeon_treasure_boxes(&self, dungeon_id: u32) -> Option<Vec<(u32, u32)>> {
        let placements = self
            .dungeon_asset(dungeon_id)?
            .get("CollectionTreasureInfos")?
            .as_array()?;
        Some(
            placements
                .iter()
                .enumerate()
                .filter_map(|(pos, box_)| {
                    Some((
                        u32_field(box_, "Index").unwrap_or(u32::try_from(pos).unwrap_or(0)),
                        u32_field(box_, "ID")?,
                    ))
                })
                .collect(),
        )
    }

    pub fn scene_area_relations(&self, scene_id: u32) -> impl Iterator<Item = &Value> {
        self.row("Area", "area_data", scene_id)
            .into_iter()
            .flat_map(|row| array_field(row, "area_data_group"))
            .filter_map(|row| {
                self.row(
                    "Area",
                    "area_relation_data",
                    u32_field(row, "relevance_pool_i_d")?,
                )
            })
            .flat_map(|row| array_field(row, "area_relation_data_group"))
    }

    pub fn scene_collection_items(&self, scene_id: u32) -> std::collections::BTreeMap<u32, u32> {
        let relations: Vec<_> = self.scene_area_relations(scene_id).collect();
        let mut items = std::collections::BTreeMap::new();
        for (kind, key) in [
            (1, "collect_file_i_d"),
            (2, "collect_item_i_d"),
            (3, "collect_book_i_d"),
            (4, "collect_tape_i_d"),
            (5, "collect_portal_i_d"),
            (6, "collect_data_i_d"),
        ] {
            items.extend(
                relations
                    .iter()
                    .filter_map(|row| u32_field(row, key))
                    .map(|id| (id, kind)),
            );
        }
        // Photo and crystal IDs share the area prefix. Require their catalog totals to agree.
        let codes: std::collections::BTreeSet<_> = items.keys().map(|id| id / 1000 % 100).collect();
        if codes.len() == 1 {
            let code = *codes.first().unwrap();
            let progress = self
                .row("Scene", "scene", scene_id)
                .and_then(|row| u32_field(row, "progress_i_d"))
                .and_then(|id| self.row("Scene", "scene_progress", id));
            for (kind, progress_kind) in [(7, 4), (8, 3)] {
                let total = progress
                    .and_then(|row| {
                        array_field(row, "scene_progress_info").find(|entry| {
                            u32_field(entry, "new_progress_type") == Some(progress_kind)
                        })
                    })
                    .and_then(|entry| u32_field(entry, "total"));
                let mut scoped: Vec<_> = self
                    .rows("CollectionItem", "collection_item")
                    .iter()
                    .filter(|row| u32_field(row, "new_collection_type") == Some(kind))
                    .filter_map(|row| u32_field(row, "i_d"))
                    .filter(|id| id / 1000 % 100 == code)
                    .collect();
                // CN Nov25 scene 3 has 269 crystal rows, but only IDs 10803001–10803264
                // occur in the original capture and account for all 264 progress slots.
                if (scene_id, kind, total) == (3, 8, Some(264)) {
                    scoped.retain(|id| (10_803_001..=10_803_264).contains(id));
                }
                if total == u32::try_from(scoped.len()).ok() {
                    items.extend(scoped.into_iter().map(|id| (id, kind)));
                }
            }
        }
        if items.is_empty() && scene_id == 9999 {
            for row in self.rows("CollectionItem", "collection_item") {
                let Some(id) = u32_field(row, "i_d") else {
                    continue;
                };
                let Some(kind) = u32_field(row, "new_collection_type") else {
                    continue;
                };
                if (id / 1000) % 100 == 99 && (1..=6).contains(&kind) {
                    items.insert(id, kind);
                }
            }
        }
        items
    }

    /// Collection items carry their region code in the id. Source: the game data. Counting `CollectionItem`
    /// rows per code gives the totals of `Scene.scene_progress`, and each scene listed there fits exactly
    /// one code. In scene 3 the total for kind 8 is 264, not the 269 rows present.
    ///
    /// Code 50 for scene 1000 is inferred, not counted: that scene has no `scene_progress` row. It follows
    /// the pattern of the three codes after it, which are counted.
    pub fn scene_visible_collection_items(
        &self,
        scene_id: u32,
    ) -> std::collections::BTreeMap<u32, u32> {
        let mut items = self.scene_collection_items(scene_id);
        let region_code = match scene_id {
            100 => Some(0),
            1..=5 => Some(scene_id),
            1000 => Some(50),
            1001 => Some(51),
            1002 => Some(52),
            1003 => Some(53),
            9999 => Some(99),
            _ => None,
        };
        if let Some(code) = region_code {
            for row in self.rows("CollectionItem", "collection_item") {
                let Some(id) = u32_field(row, "i_d") else {
                    continue;
                };
                let Some(kind) = u32_field(row, "new_collection_type") else {
                    continue;
                };
                if (1..=9).contains(&kind) && (id / 1000) % 100 == code {
                    if scene_id == 3 && kind == 8 && !(10_803_001..=10_803_264).contains(&id) {
                        continue;
                    }
                    items.entry(id).or_insert(kind);
                }
            }
        }
        items
    }

    /// Returns the scene ID encoded by a CN collection/moon item ID's region code (`(id/1000)%100`).
    /// See [`Self::scene_visible_collection_items`] for the source of the codes.
    pub fn collection_region_scene(item_id: u32) -> Option<u32> {
        match (item_id / 1000) % 100 {
            0 if item_id >= 10_000_000 => Some(100),
            code @ 1..=5 if item_id >= 10_000_000 => Some(code),
            50 if item_id >= 10_000_000 => Some(1000),
            51 if item_id >= 10_000_000 => Some(1001),
            52 if item_id >= 10_000_000 => Some(1002),
            53 if item_id >= 10_000_000 => Some(1003),
            99 if item_id >= 10_000_000 => Some(9999),
            _ => None,
        }
    }

    /// C01: Determines whether `item_id` may be picked up via `CollectingReq` in `scene_id`.
    /// Rejects Moon types (10/11) which have dedicated RPCs, and rejects items belonging to a different scene.
    pub fn can_collect_in_scene(&self, scene_id: u32, item_id: u32) -> bool {
        let Some(row) = self.collection_item_row(item_id) else {
            return false;
        };
        let Some(kind) = u32_field(row, "new_collection_type") else {
            return false;
        };
        if !(1..=9).contains(&kind) {
            return false;
        }
        if self
            .scene_visible_collection_items(scene_id)
            .contains_key(&item_id)
        {
            return true;
        }
        if let Some(expected_scene) = Self::collection_region_scene(item_id)
            && expected_scene != scene_id
        {
            return false;
        }
        let mut any_relation = false;
        for area in self.rows("Area", "area_data") {
            let Some(area_scene) = u32_field(area, "scene_i_d") else {
                continue;
            };
            for group in array_field(area, "area_data_group") {
                for rel in array_field(group, "area_relation_data") {
                    any_relation = true;
                    for key in [
                        "collect_file_i_d",
                        "collect_item_i_d",
                        "collect_book_i_d",
                        "collect_tape_i_d",
                        "collect_portal_i_d",
                        "collect_data_i_d",
                    ] {
                        if u32_field(rel, key) == Some(item_id) {
                            return area_scene == scene_id;
                        }
                    }
                }
            }
        }
        !any_relation && item_id < 10_000_000
    }

    /// C03: Validates a Moon Piece (`expected_type = 10`) or Emotion Moon (`expected_type = 11`)
    /// against `CollectionItem.collection_item` and scene membership.
    pub fn validate_moon_in_scene(&self, expected_type: u32, moon_id: u32, scene_id: u32) -> bool {
        let Some(row) = self.collection_item_row(moon_id) else {
            return false;
        };
        if u32_field(row, "new_collection_type") != Some(expected_type) {
            return false;
        }
        if let Some(explicit_scene) = u32_field(row, "scene_i_d").filter(|&s| s != 0) {
            return explicit_scene == scene_id;
        }
        if let Some(expected_scene) = Self::collection_region_scene(moon_id) {
            return expected_scene == scene_id;
        }
        moon_id < 10_000_000
    }

    /// The big moons ("祈愿奇迹") of a scene that come and go, in the order of a day. The client shows
    /// one of these only while `GetCollectMoonInfoRsp.emotion_moons` names it; the others, ids 111xx, always
    /// stand there (`SceneCollectionsSystem.CheckUpdateMoon`).
    pub fn passing_miracles(&self, scene_id: u32, day: i64) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .rows("CollectionItem", "collection_item")
            .iter()
            .filter(|row| u32_field(row, "new_collection_type") == Some(11))
            .filter_map(|row| u32_field(row, "i_d"))
            .filter(|id| {
                id / 100_000 == 112 && Self::collection_region_scene(*id) == Some(scene_id)
            })
            .collect();
        ids.sort_by_cached_key(|id| crate::sha256(format!("{day}:{id}").as_bytes()));
        ids
    }

    pub fn collection_level_progress(
        &self,
        scene_id: u32,
        col_type: u32,
        count: u32,
    ) -> (u32, u32) {
        let sheet = match col_type {
            1 => "file_level",
            2 => "collect_item_level",
            3 => "book_level",
            4 => "tape_level",
            5 => "portal_level",
            6 => "data_level",
            7 => "photo_level",
            8 => "crystal_level",
            _ => return (1, count),
        };
        let info_key = format!("{sheet}_info");
        let Some(row) = self.row("Level", sheet, scene_id) else {
            return (1, count);
        };
        let mut level = 1;
        let mut exp = count;
        for entry in array_field(row, &info_key) {
            let Some(need) = u32_field(entry, "need_exp").filter(|&n| n > 0) else {
                break;
            };
            if exp < need {
                break;
            }
            exp -= need;
            level = u32_field(entry, "level").unwrap_or(level) + 1;
        }
        (level, exp)
    }

    pub fn is_public_scene(&self, scene_id: u32) -> bool {
        self.row("Scene", "scene", scene_id)
            .is_some_and(|row| matches!(u32_field(row, "new_scene_type"), Some(1 | 3)))
            && self.scene_asset(scene_id).is_some()
    }

    pub fn public_scene_spawn(&self, scene_id: u32) -> Option<([f64; 3], f64)> {
        let spawn = array_field(self.scene_asset(scene_id)?, "Born").next()?;
        let pos = &spawn["Position"];
        Some((
            [
                pos["x"].as_f64().unwrap_or(0.0),
                pos["y"].as_f64().unwrap_or(0.0),
                pos["z"].as_f64().unwrap_or(0.0),
            ],
            spawn["Rotation"]["y"].as_f64().unwrap_or(0.0),
        ))
    }

    fn resolve_gather_entry(
        &self,
        limit_scene_id: u32,
        point: &Value,
        reward_hint: i32,
        allow_unlimited_fallback: bool,
    ) -> Option<GatherReward> {
        let group_id = u32_field(point, "GatherID")?;
        let group = self.row("Gather", "gather", group_id)?;
        let entries = group.get("gather_group_info").and_then(Value::as_array)?;
        let entry = if reward_hint == 0 {
            entries.first()
        } else {
            let wanted = u32::try_from(reward_hint).ok()?;
            entries
                .iter()
                .find(|row| u32_field(row, "reward") == Some(wanted))
        }?;
        let reward_id = u32_field(entry, "reward")?;
        let reward_row = self.row("Gather", "gather_reward", reward_id)?;
        let rows = |lucky: bool| {
            array_field(reward_row, "gather_reward_group_info")
                .filter(move |entry| (entry["lucky"].as_bool() == Some(true)) == lucky)
                .filter_map(|e| Some((u32_field(e, "item_i_d")?, u32_field(e, "count")?.max(1))))
                .collect::<Vec<_>>()
        };
        let items = rows(false);
        if items.is_empty() {
            return None;
        }
        // The CN catalog uses weapon type All for hand-picked objects such as seashells.
        let kind = match u32_field(entry, "new_weapon_type")? {
            tool @ 4..=8 => tool - 4,
            15 => 5,
            _ => return None,
        };
        let (cap, lucky_cap) = match self.gather_limit(limit_scene_id, kind) {
            Some(pair) => pair,
            None if allow_unlimited_fallback => (9999, 9999),
            None => return None,
        };
        Some(GatherReward {
            group_id,
            kind,
            cap,
            lucky_cap,
            items,
            lucky_items: rows(true),
        })
    }

    pub fn gather_reward(
        &self,
        scene_id: u32,
        index: u32,
        reward_hint: i32,
    ) -> Option<GatherReward> {
        let point = array_field(self.scene_asset(scene_id)?, "GatherPointSetInfo")
            .flat_map(|grid| array_field(grid, "GatherPointSets"))
            .flat_map(|cell| array_field(cell, "LifeGatherPointers"))
            .find(|point| u32_field(point, "Index") == Some(index))?;
        self.resolve_gather_entry(scene_id, point, reward_hint, false)
    }

    /// All gathering points of a scene.
    pub fn scene_gather_indices(&self, scene_id: u32) -> Vec<u32> {
        let Some(asset) = self.scene_asset(scene_id) else {
            return Vec::new();
        };
        array_field(asset, "GatherPointSetInfo")
            .flat_map(|grid| array_field(grid, "GatherPointSets"))
            .flat_map(|cell| array_field(cell, "LifeGatherPointers"))
            .filter_map(|point| u32_field(point, "Index"))
            .collect()
    }

    pub fn dungeon_gather_reward(
        &self,
        dungeon_id: u32,
        index: u32,
        reward_hint: i32,
    ) -> Option<(u32, GatherReward)> {
        let point = array_field(self.dungeon_asset(dungeon_id)?, "GatherPointSetInfo")
            .flat_map(|grid| array_field(grid, "GatherPointSets"))
            .flat_map(|cell| array_field(cell, "LifeGatherPointers"))
            .find(|point| u32_field(point, "Index") == Some(index))?;
        let limit_scene_id = u32_field(self.dungeon_row(dungeon_id)?, "scene_i_d")?;
        let reward = self.resolve_gather_entry(limit_scene_id, point, reward_hint, true)?;
        Some((limit_scene_id, reward))
    }

    pub fn dungeon_gather_indices(&self, dungeon_id: u32) -> Vec<u32> {
        let Some(asset) = self.dungeon_asset(dungeon_id) else {
            return Vec::new();
        };
        array_field(asset, "GatherPointSetInfo")
            .flat_map(|grid| array_field(grid, "GatherPointSets"))
            .flat_map(|cell| array_field(cell, "LifeGatherPointers"))
            .filter_map(|point| u32_field(point, "Index"))
            .collect()
    }

    fn scene_gather_rule(&self, scene_id: u32) -> Option<&Value> {
        let rule_id = u32_field(self.row("Scene", "scene", scene_id)?, "gather_rule_i_d")?;
        self.row("Gather", "gather_rule", rule_id)
            .or_else(|| {
                (scene_id == 9999 && rule_id == 9999)
                    .then(|| {
                        self.rows("Gather", "gather_rule")
                            .iter()
                            .find(|row| row.get("i_d").is_none())
                    })
                    .flatten()
            })
            .or_else(|| self.row("Scene", "gather_number", rule_id))
    }

    pub fn scene_gather_group(&self, scene_id: u32) -> u32 {
        // The garden's rule omits its ID in the catalog, which decodes as zero.
        self.scene_gather_rule(scene_id)
            .and_then(|rule| u32_field(rule, "i_d"))
            .unwrap_or_default()
    }

    pub fn gather_limit(&self, scene_id: u32, kind: u32) -> Option<(u32, u32)> {
        let (cap_key, lucky_key) = *[
            ("flower_num", "lucky_finishflower_num"),
            ("wood_num", "lucky_finishwood_num"),
            ("stone_num", "lucky_finishstone_num"),
            ("butterfly_num", "lucky_finishbutterfly_num"),
            ("water_num", "lucky_finishwater_num"),
            ("pick_num", "lucky_finishpick_num"),
        ]
        .get(kind as usize)?;
        let rule = self.scene_gather_rule(scene_id)?;
        Some((
            u32_field(rule, cap_key)?,
            u32_field(rule, lucky_key).unwrap_or(0),
        ))
    }

    pub fn area_data_entry(&self, area_id: u32) -> Option<&Value> {
        for group in self.rows("Area", "area_data") {
            let Some(entries) = group.get("area_data_group").and_then(Value::as_array) else {
                continue;
            };
            if let Some(found) = entries
                .iter()
                .find(|e| u32_field(e, "area_i_d") == Some(area_id))
            {
                return Some(found);
            }
        }
        None
    }

    pub fn area_level_entry(&self, area_id: u32, level: u32) -> Option<&Value> {
        let area = self.area_data_entry(area_id)?;
        let lv_table_id = u32_field(area, "area_level_i_d").unwrap_or(area_id);
        let row = self.row("Area", "area_level_data", lv_table_id)?;
        row.get("area_level_data_group")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "level") == Some(level))
    }

    pub fn area_level_mission_achieves(&self, area_id: u32, level: u32) -> Vec<u32> {
        let Some(lv_entry) = self.area_level_entry(area_id, level) else {
            return Vec::new();
        };
        let Some(pool_id) = u32_field(lv_entry, "mission_pool_i_d") else {
            return Vec::new();
        };
        let Some(m_row) = self.row("Area", "area_mission_data", pool_id) else {
            return Vec::new();
        };
        m_row
            .get("area_mission_data_group")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|m| u32_field(m, "achieve_condition_i_d"))
            .collect()
    }

    pub fn area_mission_achieves(&self, area_id: u32) -> Vec<u32> {
        let Some(area) = self.area_data_entry(area_id) else {
            return Vec::new();
        };
        let lv_table_id = u32_field(area, "area_level_i_d").unwrap_or(area_id);
        let Some(lv_row) = self.row("Area", "area_level_data", lv_table_id) else {
            return Vec::new();
        };
        let mut achieves = Vec::new();
        for lv_entry in lv_row
            .get("area_level_data_group")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(pool_id) = u32_field(lv_entry, "mission_pool_i_d")
                && let Some(m_row) = self.row("Area", "area_mission_data", pool_id)
            {
                for m in m_row
                    .get("area_mission_data_group")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(aid) = u32_field(m, "achieve_condition_i_d") {
                        achieves.push(aid);
                    }
                }
            }
        }
        achieves
    }

    pub fn voice_region_row(&self, voice_id: u32) -> Option<&Value> {
        self.row("VoiceRegion", "region", voice_id)
    }

    /// Returns the catalog scene ID if a `VoiceRegion` row explicitly defines `scene_i_d`.
    /// Note: CN Nov25 `VoiceRegion.json` (17 rows `101..117`) carries no `scene_i_d` column.
    pub fn voice_region_scene_id(&self, voice_id: u32) -> Option<u32> {
        self.voice_region_row(voice_id)
            .and_then(|row| u32_field(row, "scene_i_d"))
            .filter(|&id| id != 0)
    }

    pub fn moon_spot_row(&self, id: u32) -> Option<&Value> {
        self.row("MoonSpot", "moon_spot", id)
    }

    pub fn moon_spot_config(&self, id: u32) -> Option<(i64, f64)> {
        let row = self.moon_spot_row(id)?;
        let recycle_secs = row
            .get("recycle_seconds")
            .and_then(Value::as_i64)
            .filter(|&v| v > 0)
            .unwrap_or(1_209_600);
        let range_radius = row
            .get("range_radius")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(10.0);
        Some((recycle_secs, range_radius))
    }

    pub fn campfire_ttl_secs(&self, action_id: u32) -> i64 {
        for pair in self.global_config_str_list("BonfireTime") {
            if let Some((k, v)) = pair.split_once(':')
                && k.trim().parse::<u32>().ok() == Some(action_id)
                && let Ok(secs) = v.trim().parse::<i64>()
                && secs > 0
            {
                return secs;
            }
        }
        300
    }

    pub fn campfire_detection_radius(&self) -> f64 {
        self.global_config_str("CampsiteDetectionRadius")
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(6.0)
    }

    pub fn archaeology_collection_reward(&self, arch_type: i32, id: u32) -> Option<u32> {
        let (file, table) = match arch_type {
            0 => ("Book", "book"),
            1 => ("Treasure", "treasure"),
            2 => ("Utensil", "utensil"),
            3 => ("Furniture", "furniture"),
            4 => ("Shovel", "shovel"),
            _ => return None,
        };
        let row = self.row(file, table, id)?;
        u32_field(row, "collection_i_d")
    }

    pub fn archaeology_achieve_reward(&self, arch_type: i32, achieve_id: u32) -> Option<u32> {
        for group in self.rows("ArchaeologyAchieve", "archaeology_achieve") {
            let group_type = group
                .get("new_archaeology_type")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok());
            if group_type.unwrap_or(0) != arch_type {
                continue;
            }
            let Some(items) = group.get("items").and_then(Value::as_array) else {
                continue;
            };
            if let Some(found) = items
                .iter()
                .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))
            {
                return u32_field(found, "reward_i_d");
            }
        }
        None
    }

    pub fn ability_row(&self, ability_id: u32) -> Option<&Value> {
        self.row("Ability", "ability", ability_id)
    }

    pub fn ability_need_item_id(&self, ability_id: u32) -> Option<u32> {
        self.ability_row(ability_id)
            .and_then(|row| u32_field(row, "need_item_i_d"))
            .filter(|&id| id != 0)
    }

    pub fn player_ability_row(&self, reward_item_id: u32) -> Option<&Value> {
        self.row("PlayerAbility", "player_ability", reward_item_id)
    }

    pub fn ability_level_entry(&self, ability_id: u32, level: u32) -> Option<AbilityLevelTemplate> {
        let row = self.ability_row(ability_id)?;
        let entry = row
            .get("level_info")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "level") == Some(level))?;
        Some(AbilityLevelTemplate {
            level,
            cost_item_id: u32_field(entry, "cost_item_i_d").unwrap_or(0),
            cost_count: u32_field(entry, "cost_count").unwrap_or(0),
            reward_item_id: u32_field(entry, "reward_item_i_d").unwrap_or(0),
        })
    }

    pub fn moonstone_area_for_page(&self, page: u32) -> Option<&Value> {
        self.row("MoonStone", "stone_area_data", page).or_else(|| {
            self.rows("MoonStone", "stone_area_data").iter().find(|r| {
                u32_field(r, "scene_i_d") == Some(page) || u32_field(r, "unlock_i_d") == Some(page)
            })
        })
    }

    pub fn moonstone_box_entry(&self, page: u32, box_id: u32) -> Option<MoonStoneBoxTemplate> {
        let area = self.moonstone_area_for_page(page)?;
        let unlock_id = u32_field(area, "unlock_i_d").unwrap_or(page);
        let row = self.row("MoonStone", "stone_unlock_data", unlock_id)?;
        let entry = row
            .get("stone_unlock_data_group_info")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "box_i_d") == Some(box_id))?;
        let relate_box_ids = entry
            .get("relate_box_i_ds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|x| u32::try_from(x).ok()))
            .collect();
        let unlock_achieves = entry
            .get("unlock_achieve_i_d")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|x| u32::try_from(x).ok()))
            .collect();
        Some(MoonStoneBoxTemplate {
            box_id,
            icon_id: u32_field(entry, "icon_i_d").unwrap_or(0),
            cost_item_id: u32_field(entry, "item_i_d").unwrap_or(0),
            cost_count: u32_field(entry, "item_count").unwrap_or(0),
            relate_box_ids,
            unlock_achieves,
        })
    }

    pub fn moonstone_achieve_exists(&self, achieve_id: u32) -> bool {
        self.rows("MoonStone", "stone_reward_quest_data")
            .iter()
            .any(|row| {
                row.get("stone_reward_quest_data_group_info")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .any(|e| u32_field(e, "achieve_condition_i_d") == Some(achieve_id))
            })
    }

    pub fn blessing_tree_row(&self, def_id: u32) -> Option<&Value> {
        self.row("BlessingTree", "blessing_tree", def_id)
    }

    pub fn bless_tree_window_open(&self, def_id: u32, client_secs: i64) -> bool {
        let Some(row) = self.blessing_tree_row(def_id) else {
            return false;
        };
        let open = row
            .get("opening_time")
            .and_then(Value::as_str)
            .and_then(parse_cn_datetime);
        let close = row
            .get("closing_time")
            .and_then(Value::as_str)
            .and_then(parse_cn_datetime);
        if let Some(open) = open
            && client_secs < open
        {
            return false;
        }
        if let Some(close) = close
            && client_secs > close
        {
            return false;
        }
        true
    }

    pub fn open_bless_tree_ids(&self, client_secs: i64) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .rows("BlessingTree", "blessing_tree")
            .iter()
            .filter_map(|row| u32_field(row, "i_d"))
            .filter(|&def_id| self.bless_tree_window_open(def_id, client_secs))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// Maps canonical `(def_id, level)` from `player_bless_nodes` into box IDs using the
    /// catalog tree root chain (`relate_box_i_d`), never blindly assuming `level 1 == box 1`.
    pub fn bless_tree_root_chain(&self, def_id: u32, level: u32) -> Vec<u32> {
        if level == 0 {
            return Vec::new();
        }
        let Some(tree) = self.blessing_tree_row(def_id) else {
            return Vec::new();
        };
        let info_id = u32_field(tree, "blessing_tree_info_i_d").unwrap_or(def_id);
        let Some(row) = self.row("BlessingTree", "blessing_tree_info", info_id) else {
            return Vec::new();
        };
        let Some(entries) = row
            .get("blessing_tree_info_group_info")
            .and_then(Value::as_array)
        else {
            return Vec::new();
        };
        let mut nodes: Vec<(u32, Option<u32>)> = entries
            .iter()
            .filter_map(|e| {
                let box_id = u32_field(e, "box_i_d")?;
                let parent = u32_field(e, "relate_box_i_d").filter(|&v| v != 0);
                Some((box_id, parent))
            })
            .collect();
        nodes.sort_by_key(|&(box_id, _)| box_id);
        let Some(&(root_id, _)) = nodes.iter().find(|&&(_, parent)| parent.is_none()) else {
            return Vec::new();
        };
        let mut chain = vec![root_id];
        let mut cur = root_id;
        while chain.len() < usize::try_from(level).unwrap_or(usize::MAX) {
            let children: Vec<u32> = nodes
                .iter()
                .filter_map(|&(bid, parent)| (parent == Some(cur)).then_some(bid))
                .collect();
            let Some(&next) = children
                .iter()
                .find(|&&bid| bid % 10 == 1)
                .or_else(|| children.first())
            else {
                break;
            };
            chain.push(next);
            cur = next;
        }
        chain
    }

    pub fn blessing_tree_node(
        &self,
        def_id: u32,
        tree_id: u32,
    ) -> Option<BlessingTreeNodeTemplate> {
        let tree = self.blessing_tree_row(def_id)?;
        let info_id = u32_field(tree, "blessing_tree_info_i_d").unwrap_or(def_id);
        let row = self.row("BlessingTree", "blessing_tree_info", info_id)?;
        let entry = row
            .get("blessing_tree_info_group_info")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "box_i_d") == Some(tree_id))?;
        Some(BlessingTreeNodeTemplate {
            box_id: tree_id,
            relate_box_id: u32_field(entry, "relate_box_i_d").filter(|&v| v != 0),
            cost_item_id: u32_field(entry, "item_i_d").unwrap_or(0),
            cost_count: u32_field(entry, "item_count").unwrap_or(0),
            reward_item_id: u32_field(entry, "reward_item_i_d").unwrap_or(0),
            reward_item_count: u32_field(entry, "reward_item_count").unwrap_or(1).max(1),
        })
    }

    // --- Batch 6: Gacha, Life, Garden, Activities, Companions & World Extras ---

    pub fn gacha_banner(&self, gacha_id: u32) -> Option<GachaBannerTemplate> {
        let row = self.row("Gacha", "info", gacha_id)?;
        let range = row
            .get("card_pool_range")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|x| u32::try_from(x).ok()))
            .collect();
        Some(GachaBannerTemplate {
            gacha_id,
            ui_gacha_type: u32_field(row, "new_u_i_gacha_type").unwrap_or(1),
            show_type: u32_field(row, "new_show_type").unwrap_or(1),
            pool_id: u32_field(row, "method1_i_d").unwrap_or(gacha_id),
            cost1_id: u32_field(row, "consume_item1_i_d").unwrap_or(0),
            cost1_num: u32_field(row, "consume_item1_num").unwrap_or(1),
            method1_count: u32_field(row, "method1_count").unwrap_or(1),
            cost2_id: u32_field(row, "consume_item2_i_d").unwrap_or(0),
            cost2_num: u32_field(row, "consume_item2_num").unwrap_or(10),
            method2_count: u32_field(row, "method2_count").unwrap_or(10),
            max_times: u32_field(row, "max_times").unwrap_or(0),
            optional_num: u32_field(row, "optional_num").unwrap_or(0),
            optional_pool_id: u32_field(row, "optional_pool_i_d").unwrap_or(0),
            big_guarantee_pool_id: u32_field(row, "big_guarantee_pool_i_d").unwrap_or(0),
            card_pool_range: range,
            featured_item_id: u32_field(row, "character_i_d1")
                .or_else(|| u32_field(row, "poster_i_d1"))
                .filter(|&v| v != 0),
        })
    }

    pub fn gacha_all_banners(&self) -> Vec<GachaBannerTemplate> {
        self.rows("Gacha", "info")
            .iter()
            .filter_map(|row| u32_field(row, "i_d").and_then(|id| self.gacha_banner(id)))
            .collect()
    }

    pub fn gacha_banner_window(&self, gacha_id: u32) -> (Option<i64>, Option<i64>) {
        let Some(row) = self.row("Gacha", "info", gacha_id) else {
            return (None, None);
        };
        let open = row
            .get("opening_time")
            .and_then(Value::as_str)
            .and_then(parse_cn_datetime);
        let close = row
            .get("closing_time")
            .and_then(Value::as_str)
            .and_then(parse_cn_datetime);
        (open, close)
    }

    pub fn gacha_pool_subpools(&self, pool_id: u32) -> Vec<u32> {
        self.row("Gacha", "pool", pool_id)
            .and_then(|row| row.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| u32_field(e, "free_gacha_pool_i_d"))
            .collect()
    }

    pub fn gacha_reward_pool_items(&self, reward_pool_id: u32) -> Vec<u32> {
        self.gacha_reward_pool_items_at(reward_pool_id, None)
    }

    pub fn gacha_reward_pool_items_at(
        &self,
        reward_pool_id: u32,
        now_secs: Option<i64>,
    ) -> Vec<u32> {
        self.row("Gacha", "reward_pool", reward_pool_id)
            .and_then(|row| row.get("items"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|e| {
                let Some(now) = now_secs else {
                    return true;
                };
                let open_ok = e
                    .get("opening_time")
                    .and_then(Value::as_str)
                    .and_then(parse_cn_datetime)
                    .is_none_or(|open| open <= now);
                let close_ok = e
                    .get("closing_time")
                    .and_then(Value::as_str)
                    .and_then(parse_cn_datetime)
                    .is_none_or(|close| close >= now);
                open_ok && close_ok
            })
            .filter_map(|e| u32_field(e, "item_i_d"))
            .collect()
    }

    fn life_recipe_table(
        life_type: u32,
    ) -> Option<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )> {
        Some(match life_type {
            1 => (
                "Cooking",
                "cook_food",
                "cook_level",
                "cook_food_items",
                "food_item_i_d",
                "food_item_count",
            ),
            3 => (
                "Make",
                "make_item",
                "make_level",
                "make_items",
                "item_i_d",
                "item_count",
            ),
            4 => (
                "Handicraft",
                "handicraft_item",
                "handicraft_level",
                "handicraft_items",
                "item_i_d",
                "item_count",
            ),
            5 => (
                "Spin",
                "spin_item",
                "spin_level",
                "spin_items",
                "item_i_d",
                "item_count",
            ),
            _ => return None,
        })
    }

    pub fn life_recipe(&self, life_type: u32, recipe_id: u32) -> Option<LifeRecipeTemplate> {
        let (file, table, lv_key, items_key, id_key, cnt_key) = Self::life_recipe_table(life_type)?;
        let row = self.row(file, table, recipe_id)?;
        let output_item_id = u32_field(row, "get_item_i_d").unwrap_or(recipe_id);
        if !self.item_is_released(recipe_id) || !self.item_is_released(output_item_id) {
            return None;
        }
        let ingredients: Vec<(u32, u32)> = row
            .get(items_key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| Some((u32_field(e, id_key)?, u32_field(e, cnt_key)?.max(1))))
            .collect();
        let formula_item_id = u32_field(row, "need_formula_item_i_d").filter(|&id| id != 0);
        let stamina_id = u32_field(row, "need_item_i_d").unwrap_or(0);
        let stamina_count = u32_field(row, "need_item_count").unwrap_or(0);
        let success_prob_bps = row
            .get("successful_probability")
            .and_then(Value::as_f64)
            .map(|p| (p.clamp(0.0, 1.0) * 10_000.0).round() as u32)
            .unwrap_or(10_000);
        let kind = if !ingredients.is_empty() {
            LifeRecipeKind::Standard
        } else if formula_item_id.is_some() && stamina_id != 0 && stamina_count > 0 {
            LifeRecipeKind::FormulaStaminaOnly
        } else {
            LifeRecipeKind::Malformed
        };
        Some(LifeRecipeTemplate {
            recipe_id,
            need_level: u32_field(row, lv_key).unwrap_or(1),
            formula_item_id,
            stamina_id,
            stamina_count,
            ingredients,
            output_item_id,
            success_prob_bps,
            is_processing: ["new_cook_food_type", "new_handicraft_type", "new_spin_type"]
                .iter()
                .any(|key| u32_field(row, key) == Some(1)),
            kind,
        })
    }

    pub fn all_life_recipes(&self) -> Vec<(u32, u32, LifeRecipeTemplate)> {
        let mut out = Vec::new();
        for life_type in [1_u32, 3, 4, 5] {
            let Some((file, table, _, _, _, _)) = Self::life_recipe_table(life_type) else {
                continue;
            };
            for row in self.rows(file, table) {
                if let Some(id) = u32_field(row, "i_d")
                    && let Some(tpl) = self.life_recipe(life_type, id)
                {
                    out.push((life_type, id, tpl));
                }
            }
        }
        out
    }

    pub fn life_book_item(&self, life_type: u32, id: u32) -> bool {
        let (file, table) = match life_type {
            1 => ("Cooking", "cook_food"),
            2 => return self.fishing_info_row(id).is_some(),
            3 => ("Make", "make_item"),
            4 => ("Handicraft", "handicraft_item"),
            5 => ("Spin", "spin_item"),
            6 => return self.row("LifeGather", "life_gather_item", id).is_some(),
            _ => return false,
        };
        self.row(file, table, id).is_some()
            || self
                .rows(file, table)
                .iter()
                .any(|row| u32_field(row, "get_item_i_d") == Some(id))
    }

    /// Cost to leave `level`: proficiency, item and item count. Each row holds
    /// the price of moving on from its own level, so the last row has none.
    /// `None` means there is no next level.
    pub fn life_level_up_cost(&self, life_type: u32, level: u32) -> Option<(u32, u32, u32)> {
        let (file, table) = match life_type {
            1 => ("Cooking", "cook_level"),
            2 => ("Fishing", "fishing_level"),
            3 => ("Make", "make_level"),
            4 => ("Handicraft", "handicraft_level"),
            5 => ("Spin", "spin_level"),
            6 => ("LifeGather", "life_gather"),
            _ => return None,
        };
        self.row(file, table, level.checked_add(1)?)?;
        let row = self.row(file, table, level)?;
        // In fishing_level, `need_item` is the price of one cast.
        let (item, count) = if life_type == 2 {
            ("up_level_need_item_i_d", "up_level_need_item_count")
        } else {
            ("need_item_i_d", "need_item_count")
        };
        Some((
            u32_field(row, "upgrade_level_by_proficiency").unwrap_or(0),
            u32_field(row, item).unwrap_or(0),
            u32_field(row, count).unwrap_or(0),
        ))
    }

    fn life_spell_table(
        life_type: u32,
    ) -> Option<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    )> {
        Some(match life_type {
            1 => (
                "Cooking",
                "cook_spell",
                "cook_spell_items",
                "need_cook_level",
                "cook_need_item",
            ),
            2 => (
                "Fishing",
                "fishing_spell",
                "fishing_spell_items",
                "need_fish_level",
                "fishing_need_item",
            ),
            3 => (
                "Make",
                "make_spell",
                "make_spell_items",
                "need_make_level",
                "make_need_item",
            ),
            4 => (
                "Handicraft",
                "handicraft_spell",
                "handicraft_spell_items",
                "need_handicraft_level",
                "handicraft_need_item",
            ),
            5 => (
                "Spin",
                "spin_spell",
                "spin_spell_items",
                "need_spin_level",
                "spin_need_item",
            ),
            6 => (
                "LifeGather",
                "life_gather_spell",
                "life_gather_spell_items",
                "need_gather_level",
                "gather_need_item",
            ),
            _ => return None,
        })
    }

    fn parse_skill_step(
        step: &Value,
        lv_key: &str,
        extra_cost_key: &str,
    ) -> Option<LifeSkillStepTemplate> {
        let level = u32_field(step, "level")?;
        let mut costs = parse_need_items(step.get(extra_cost_key));
        if let (Some(cid), Some(cnt)) = (
            u32_field(step, "need_currency_i_d").filter(|&x| x != 0),
            u32_field(step, "need_currency_count").filter(|&x| x != 0),
        ) {
            costs.push((cid, cnt));
        }
        Some(LifeSkillStepTemplate {
            level,
            need_life_level: u32_field(step, lv_key)
                .or_else(|| u32_field(step, "need_level"))
                .unwrap_or(1),
            need_time: step.get("need_time").and_then(Value::as_i64).unwrap_or(0),
            costs,
        })
    }

    /// `Item.relate_i_d` of a food names its row in `Cooking.cook_affect`.
    pub fn food_effect(&self, item_id: u32) -> Option<FoodEffectTemplate> {
        /// `new_cook_food_effect_type` of effects that last for a time, the only kind in the data.
        const LASTS: u32 = 1;
        let row = self.row("Cooking", "cook_affect", self.item_relate_id(item_id)?)?;
        if u32_field(row, "new_cook_food_effect_type") != Some(LASTS) {
            return None;
        }
        Some(FoodEffectTemplate {
            buff_id: u32_field(row, "buff_i_d").filter(|&id| id != 0)?,
            group: u32_field(row, "new_cook_food_affect_type").unwrap_or(0),
            seconds: row.get("food_effect_type_param")?.as_i64()?,
        })
    }

    /// Effects of learned skills, given as (skill, level).
    pub fn life_skill_effects(&self, life_type: u32, skills: &[(u32, u32)]) -> LifeSkillEffects {
        let mut effects = LifeSkillEffects::default();
        let Some((file, table, items_key, _, _)) = Self::life_spell_table(life_type) else {
            return effects;
        };
        for &(skill, level) in skills {
            let Some(step) = self.row(file, table, skill).and_then(|row| {
                array_field(row, items_key).find(|step| u32_field(step, "level") == Some(level))
            }) else {
                continue;
            };
            // The fishing table names the parameters differently.
            let Some(value) = ["spell_param1", "param1"]
                .iter()
                .find_map(|key| step.get(key)?.as_f64())
            else {
                continue;
            };
            let count = step
                .get("spell_param2")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            // Effect 0 is left out of the data.
            let kind = u32_field(step, "new_life_spell_effect_type").unwrap_or(0);
            let entry = effects.0.entry(kind).or_default();
            entry.0 += value as f32;
            entry.1 = entry.1.saturating_add(count as u32);
        }
        effects
    }

    pub fn life_skill_step(
        &self,
        life_type: u32,
        skill_id: u32,
        next_level: u32,
    ) -> Option<LifeSkillStepTemplate> {
        let (file, table, items_key, lv_key, extra_cost_key) = Self::life_spell_table(life_type)?;
        let row = self.row(file, table, skill_id)?;
        let step = row
            .get(items_key)
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "level") == Some(next_level))?;
        Self::parse_skill_step(step, lv_key, extra_cost_key)
    }

    /// Garden decoration points added by learned furniture-making skills, as (skill, level).
    pub fn garden_point_bonus(&self, skills: &[(u32, u32)]) -> u32 {
        const MAKE_ITEM_MAX_POINT_ADD: u32 = 19;
        skills
            .iter()
            .filter_map(|&(skill, level)| {
                array_field(self.row("Make", "make_spell", skill)?, "make_spell_items")
                    .find(|step| {
                        u32_field(step, "level") == Some(level)
                            && u32_field(step, "new_life_spell_effect_type")
                                == Some(MAKE_ITEM_MAX_POINT_ADD)
                    })?
                    .get("spell_param1")?
                    .as_f64()
            })
            .map(|points| points as u32)
            .fold(0, u32::saturating_add)
    }

    pub fn all_life_skill_tiers(&self) -> Vec<(u32, u32, LifeSkillStepTemplate)> {
        let mut out = Vec::new();
        for life_type in 1..=6_u32 {
            let Some((file, table, items_key, lv_key, extra_cost_key)) =
                Self::life_spell_table(life_type)
            else {
                continue;
            };
            for row in self.rows(file, table) {
                let Some(skill_id) = u32_field(row, "i_d") else {
                    continue;
                };
                for step in array_field(row, items_key) {
                    if let Some(parsed) = Self::parse_skill_step(step, lv_key, extra_cost_key) {
                        out.push((life_type, skill_id, parsed));
                    }
                }
            }
        }
        out
    }

    /// Source: the game data. These are the file, table and field names of the game's own life skill
    /// tables, in the order of the client enum `LifeType`.
    fn life_reward_table(life_type: u32) -> Option<(&'static str, &'static str, &'static str)> {
        Some(match life_type {
            1 => ("Cooking", "cook_food", "cook_food_quest_rewards"),
            2 => ("Fishing", "fishing_info", "fish_achieve_rewards"),
            3 => ("Make", "make_item", "make_achieve_rewards"),
            4 => (
                "Handicraft",
                "handicraft_item",
                "handicraft_achieve_rewards",
            ),
            5 => ("Spin", "spin_item", "spin_achieve_rewards"),
            6 => (
                "LifeGather",
                "life_gather_item",
                "life_gather_achieve_rewards",
            ),
            _ => return None,
        })
    }

    pub fn life_craft_achievement_ids(&self, life_type: u32, product_id: u32) -> Vec<u32> {
        let Some((file, table, list_key)) = Self::life_reward_table(life_type) else {
            return Vec::new();
        };
        self.rows(file, table)
            .iter()
            .filter(|row| {
                u32_field(row, "get_item_i_d")
                    .or_else(|| u32_field(row, "item_i_d"))
                    .or_else(|| u32_field(row, "i_d"))
                    == Some(product_id)
            })
            .flat_map(|row| array_field(row, list_key))
            .filter_map(|row| u32_field(row, "achieve_condition_i_d"))
            .filter(|&id| self.achieve_row(id).is_some())
            .collect()
    }

    fn life_level_quest_table(
        life_type: u32,
    ) -> Option<(&'static str, &'static str, &'static str)> {
        Some(match life_type {
            1 => ("Cooking", "cook_level", "cook_level_quest"),
            2 => ("Fishing", "fishing_level", "fishing_level_quest"),
            3 => ("Make", "make_level", "make_level_achieve"),
            4 => ("Handicraft", "handicraft_level", "handicraft_level_achieve"),
            5 => ("Spin", "spin_level", "spin_level_achieve"),
            _ => return None,
        })
    }

    pub fn life_level_quests(&self, life_type: u32, level: u32) -> Vec<LifeLevelQuest> {
        let Some((file, table, list_key)) = Self::life_level_quest_table(life_type) else {
            return Vec::new();
        };
        self.row(file, table, level)
            .into_iter()
            .flat_map(|row| array_field(row, list_key))
            .filter_map(|entry| {
                let condition_id = u32_field(entry, "achieve_condition_i_d")?;
                let condition = self.achieve_row(condition_id)?;
                let kind = u32_field(condition, "new_achieve_condition")?;
                let param = array_field(condition, "param")
                    .find_map(|v| v.as_u64().and_then(|v| u32::try_from(v).ok()))
                    // The "large fish" quest carries its size class in `count_param`.
                    .or_else(|| {
                        (kind == 31)
                            .then(|| u32_field(condition, "count_param"))
                            .flatten()
                    });
                Some(LifeLevelQuest {
                    condition_id,
                    kind,
                    param,
                    proficiency: u32_field(entry, "proficiency")?,
                    limit: u32_field(entry, "complete_limit").unwrap_or(1),
                })
            })
            .collect()
    }

    /// Condition IDs of all level quests of one life skill.
    pub fn life_level_quest_ids(&self, life_type: u32) -> std::collections::BTreeSet<u32> {
        let Some((file, table, list_key)) = Self::life_level_quest_table(life_type) else {
            return Default::default();
        };
        self.rows(file, table)
            .iter()
            .flat_map(|row| array_field(row, list_key))
            .filter_map(|entry| u32_field(entry, "achieve_condition_i_d"))
            .collect()
    }

    /// `EAchieveCondition` signals, with their parameter, of one successful craft.
    pub fn life_craft_signals(
        &self,
        life_type: u32,
        recipe_id: u32,
        output_item_id: u32,
    ) -> Vec<(u32, Option<u32>)> {
        let row = Self::life_recipe_table(life_type)
            .and_then(|(file, table, ..)| self.row(file, table, recipe_id));
        let field = |key| row.and_then(|row| u32_field(row, key));
        let output = Some(output_item_id);
        match life_type {
            1 => {
                let mut signals = vec![(22, None), (20, output)];
                if let Some(tool) = field("new_cook_tool_type") {
                    signals.push((21, Some(tool)));
                }
                signals
            }
            // The game calls every use of the furniture bench "加工" on its button and has no second
            // recipe kind for it (`eMakePageType`), unlike the craft and spinning tables. So one
            // piece counts for "家具制作成功" (47) and "家具加工" (50) alike.
            3 => vec![(47, None), (50, None), (56, output)],
            4 => {
                let processed = field("new_handicraft_type") == Some(1);
                vec![(if processed { 49 } else { 46 }, None), (55, output)]
            }
            5 => {
                let mut signals = vec![(57, output)];
                if field("new_spin_type") == Some(1) {
                    signals.push((51, None));
                }
                if field("new_spin_tool_type") == Some(1) {
                    signals.push((48, None));
                }
                signals
            }
            _ => Vec::new(),
        }
    }

    /// `EAchieveCondition` signals of one caught fish.
    pub fn fish_signals(&self, fish_id: u32) -> Vec<(u32, Option<u32>)> {
        let mut signals = vec![(26, None), (28, Some(fish_id))];
        if let Some(size) = self
            .fishing_info_row(fish_id)
            .and_then(|row| u32_field(row, "new_size_type"))
        {
            signals.push((31, Some(size)));
        }
        signals
    }

    pub fn life_achieve_reward(&self, life_type: u32, achieve_id: u32) -> Option<u32> {
        let scan_table = |lt: u32| -> Option<u32> {
            let (file, table, list_key) = Self::life_reward_table(lt)?;
            for row in self.rows(file, table) {
                if let Some(found) = row
                    .get(list_key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|e| u32_field(e, "achieve_condition_i_d") == Some(achieve_id))
                {
                    return u32_field(found, "reward_i_d");
                }
            }
            None
        };
        if let Some(hit) = scan_table(life_type) {
            return Some(hit);
        }
        for lt in 1..=6_u32 {
            if lt != life_type
                && let Some(hit) = scan_table(lt)
            {
                return Some(hit);
            }
        }
        None
    }

    pub fn action_ids_for_item(&self, item_id: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for row in self.rows("Expression", "expression") {
            for entry in array_field(row, "expression_group_info") {
                let Some(action_id) = u32_field(entry, "action_i_d") else {
                    continue;
                };
                let Some(achieve_id) = u32_field(entry, "achieve_condition_i_d") else {
                    continue;
                };
                let Some(achieve_row) = self.achieve_row(achieve_id) else {
                    continue;
                };
                if u32_field(achieve_row, "new_achieve_condition") == Some(2)
                    && u32_field(achieve_row, "new_function_of_achievement") == Some(22)
                    && array_field(achieve_row, "param")
                        .next()
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        == Some(item_id)
                    && !out.contains(&action_id)
                {
                    out.push(action_id);
                }
            }
        }
        out
    }

    pub fn derive_unlocked_actions_from_items(
        &self,
        item_ids: impl IntoIterator<Item = u32>,
    ) -> Vec<u32> {
        let wanted: std::collections::BTreeSet<u32> = item_ids.into_iter().collect();
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut out = std::collections::BTreeSet::new();
        for row in self.rows("Expression", "expression") {
            for entry in array_field(row, "expression_group_info") {
                let Some(action_id) = u32_field(entry, "action_i_d") else {
                    continue;
                };
                let Some(achieve_id) = u32_field(entry, "achieve_condition_i_d") else {
                    continue;
                };
                let Some(achieve_row) = self.achieve_row(achieve_id) else {
                    continue;
                };
                if u32_field(achieve_row, "new_achieve_condition") == Some(2)
                    && u32_field(achieve_row, "new_function_of_achievement") == Some(22)
                    && let Some(req_item) = array_field(achieve_row, "param")
                        .next()
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                    && wanted.contains(&req_item)
                {
                    out.insert(action_id);
                }
            }
        }
        out.into_iter().collect()
    }

    pub fn is_chat_emotion_item(&self, item_id: u32) -> bool {
        self.item_tag(item_id) == Some(40)
    }

    pub fn fishing_info_row(&self, fish_id: u32) -> Option<&Value> {
        self.row("Fishing", "fishing_info", fish_id)
    }

    pub fn fishing_all_infos(&self) -> &[Value] {
        self.rows("Fishing", "fishing_info")
    }

    pub fn fish_pond_row(&self, pond_id: u32) -> Option<&Value> {
        self.row("FishPond", "fish_pond", pond_id)
    }

    /// Item and amount one cast costs at a fishing level.
    pub fn fishing_cast_cost(&self, level: u32) -> Option<(u32, u32)> {
        let row = self.row("Fishing", "fishing_level", level)?;
        let item = u32_field(row, "need_item_i_d").filter(|&id| id != 0)?;
        let count = u32_field(row, "need_item_count").filter(|&n| n != 0)?;
        Some((item, count))
    }

    pub fn fishing_events(&self) -> Vec<FishingEvent> {
        let mut entries = Vec::new();
        for row in self.rows("Fishing", "fishing_event") {
            let Some(event_id) = u32_field(row, "i_d") else {
                continue;
            };
            for item in array_field(row, "fishing_event_items") {
                entries.push(FishingEvent {
                    id: event_id,
                    index: u32_field(item, "index").unwrap_or(1).max(1),
                    stage: u32_field(item, "new_fish_action_type").unwrap_or(0),
                    kind: u32_field(item, "new_fish_event_type").unwrap_or(0),
                    param: item.get("param1").and_then(Value::as_f64).unwrap_or(0.0),
                });
            }
        }
        entries
    }

    /// Returns all sorted `Quest.quest` IDs with `new_type == 7` (`RandomEventQuest` / daily tasks).
    pub fn random_event_quest_ids(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self
            .rows("Quest", "quest")
            .iter()
            .filter(|row| u32_field(row, "new_type") == Some(7))
            .filter_map(|row| u32_field(row, "i_d"))
            .collect();
        ids.sort_unstable();
        ids
    }

    pub fn weather_forecast_hours(&self) -> usize {
        self.global_config_u32("WeatherForecastHour")
            .unwrap_or(12)
            .clamp(1, 24) as usize
    }

    pub fn home_item_row(&self, id: u32) -> Option<&Value> {
        self.row("HomeItem", "home_item", id)
    }

    pub fn home_item_type(&self, id: u32) -> Option<u32> {
        self.home_item_row(id)
            .and_then(|row| u32_field(row, "new_home_item_type"))
    }

    pub fn room_decor_valid(&self, decor_id: u32, pos_id: u32) -> bool {
        self.row("HomeItem", "room_decor", decor_id)
            .and_then(|row| row.get("pos_decor_info"))
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(|e| u32_field(e, "pos_i_d") == Some(pos_id)))
    }

    pub fn activity_row(&self, activity_id: u32) -> Option<&Value> {
        self.row("Activity", "activity", activity_id)
    }

    pub fn active_activity_ids(&self, client_seconds: i64) -> Vec<u32> {
        let mut ids = Vec::new();
        for row in self.rows("Activity", "activity") {
            let Some(id) = u32_field(row, "i_d") else {
                continue;
            };
            let act_type = u32_field(row, "new_activity_type").unwrap_or(0);
            let (start, end) = activity_times(row);
            // Sign-In templates (`2001`/`2003`) lack dates and must not activate;
            // permanent non-sign activities (`4008 每日甜点补给`, `3001 新手礼包`) remain always active.
            let is_open = match (start, end) {
                (Some(s), Some(e)) => (s..=e).contains(&client_seconds),
                (Some(s), None) => client_seconds >= s,
                (None, None) => !matches!(act_type, 1 | 14),
                (None, Some(e)) => client_seconds <= e,
            };
            if is_open {
                ids.push(id);
            }
        }
        ids
    }

    pub fn activity_window(&self, activity_id: u32) -> Option<(i64, i64)> {
        let row = self.row("Activity", "activity", activity_id).or_else(|| {
            self.rows("Activity", "activity")
                .iter()
                .find(|r| u32_field(r, "activity_i_d") == Some(activity_id))
        })?;
        let act_type = u32_field(row, "new_activity_type").unwrap_or(0);
        let (start, end) = activity_times(row);
        let end = end.unwrap_or(0);
        match start {
            Some(s) => Some((s, end)),
            None if !matches!(act_type, 1 | 14) => Some((0, end)),
            None => None,
        }
    }

    /// Reads `GlobalConfig[3801]` `TurntableFirstOneNeed = ["108", "6"]` (default `(108, 6)`).
    pub fn turntable_first_single_cost(&self) -> (u32, u32) {
        self.rows("GlobalConfig", "config")
            .iter()
            .find(|r| r.get("key").and_then(Value::as_str) == Some("TurntableFirstOneNeed"))
            .and_then(|r| r.get("values").and_then(Value::as_array))
            .and_then(|arr| {
                let item = arr.first()?.as_str()?.parse::<u32>().ok()?;
                let num = arr.get(1)?.as_str()?.parse::<u32>().ok()?;
                (item > 0 && num > 0).then_some((item, num))
            })
            .unwrap_or((108, 6))
    }

    /// Every capsule machine of the game stays open. The latest dated instance owns each pool.
    pub fn active_turntable_activities(&self, client_seconds: i64) -> Vec<(u32, u32, i64, i64)> {
        const CLOSE: i64 = REOPENED_UNTIL;
        if client_seconds > CLOSE {
            return Vec::new();
        }
        let mut pools = std::collections::BTreeMap::new();
        for row in self.rows("Activity", "activity") {
            if u32_field(row, "new_activity_type") != Some(6) {
                continue;
            }
            let (Some(id), Some(cfg), Some(start)) = (
                u32_field(row, "i_d"),
                u32_field(row, "activity_i_d"),
                row["opening_time"].as_str().and_then(parse_cn_datetime),
            ) else {
                continue;
            };
            if self.turntable_rule(id).is_none() {
                continue;
            }
            let Some(pool) = self
                .row("ActivityTurntable", "activity_turntable", cfg)
                .and_then(|r| u32_field(r, "turntable_pool_i_d"))
            else {
                continue;
            };
            let candidate = (start, id, cfg);
            let current = pools.entry(pool).or_insert(candidate);
            *current = (*current).max(candidate);
        }
        pools
            .into_values()
            .map(|(start, id, cfg)| (id, cfg, start.min(client_seconds), CLOSE))
            .collect()
    }

    pub fn active_home_stage_theme(&self, now_secs: i64) -> Option<&str> {
        let mut active: Option<(i64, &str)> = None;
        for row in self.rows("Scene", "scene_theme") {
            let Some(path) = row["asset_path"].as_str() else {
                continue;
            };
            let open = row["opening_time"].as_str().and_then(parse_cn_datetime);
            let close = row["closing_time"].as_str().and_then(parse_cn_datetime);
            if let (Some(start), Some(end)) = (open, close)
                && (start..=end).contains(&now_secs)
            {
                let replace = active.is_none_or(|(prev_start, _)| start >= prev_start);
                if replace {
                    active = Some((start, path));
                }
            }
        }
        active.map(|(_, path)| path)
    }

    pub fn activity_config_id(&self, activity_id: u32) -> u32 {
        self.activity_row(activity_id)
            .and_then(|r| u32_field(r, "activity_i_d"))
            .filter(|&id| id != 0)
            .unwrap_or(activity_id)
    }

    pub fn activity_regular_row(&self, activity_id: u32) -> Option<&Value> {
        self.row(
            "ActivityRegular",
            "activity_regular",
            self.activity_config_id(activity_id),
        )
    }

    pub fn activity_quest_row(&self, activity_id: u32) -> Option<&Value> {
        self.row(
            "ActivityQuest",
            "activity_quest",
            self.activity_config_id(activity_id),
        )
    }

    pub fn active_activity_ids_for(
        &self,
        table: &str,
        section: &str,
        required_type: Option<u32>,
        client_seconds: i64,
    ) -> Vec<u32> {
        let mut out = Vec::new();
        for row in self.rows("Activity", "activity") {
            if let Some(req_type) = required_type
                && u32_field(row, "new_activity_type") != Some(req_type)
            {
                continue;
            }
            let Some(act_id) = u32_field(row, "i_d") else {
                continue;
            };
            let cfg_id = u32_field(row, "activity_i_d")
                .filter(|&id| id != 0)
                .unwrap_or(act_id);
            if self.row(table, section, cfg_id).is_none() {
                continue;
            }
            let (start, end) = activity_times(row);
            let (start, end) = (start.unwrap_or(0), end.unwrap_or(0));
            if (start == 0 && end == 0)
                || (client_seconds >= start && (end == 0 || client_seconds <= end))
            {
                out.push(act_id);
            }
        }
        out
    }

    pub fn area_relation_ids_for_cond(&self, area_id: u32, cond: u32) -> Vec<u32> {
        let col = match cond {
            11 => "scenic_i_d",
            12 => "collect_file_i_d",
            13 => "collect_item_i_d",
            14 => "collect_book_i_d",
            15 => "collect_tape_i_d",
            16 => "collect_portal_i_d",
            17 => "collect_data_i_d",
            18 => "challenge_i_d",
            19 => "riddle_i_d",
            _ => return Vec::new(),
        };
        let Some(group) = self.row("Area", "area_relation_data", area_id) else {
            return Vec::new();
        };
        array_field(group, "area_relation_data_group")
            .filter_map(|entry| u32_field(entry, col).filter(|&id| id != 0))
            .collect()
    }

    pub fn collection_item_ids_of_type(&self, collection_type: u32) -> BTreeSet<u32> {
        self.rows("CollectionItem", "collection_item")
            .iter()
            .filter(|r| u32_field(r, "new_collection_type") == Some(collection_type))
            .filter_map(|r| u32_field(r, "i_d").filter(|&id| id != 0))
            .collect()
    }

    pub fn activity_quest_achieve_ids(&self, activity_id: u32) -> Vec<u32> {
        let Some(row) = self.activity_quest_row(activity_id) else {
            return Vec::new();
        };
        array_field(row, "activity_quest_achieve_items")
            .filter_map(|e| u32_field(e, "achieve_i_d").filter(|&id| id != 0))
            .collect()
    }

    pub fn activity_regular_pool_achieves(&self, activity_id: u32, pool_type: u32) -> Vec<u32> {
        let field = match pool_type {
            1 => "daily_pool_i_d",
            2 => "random_pool_i_d",
            3 => "pool_i_d",
            4 => "daily_refresh_pool_i_d",
            _ => return Vec::new(),
        };
        let Some(row) = self.activity_regular_row(activity_id) else {
            return Vec::new();
        };
        let Some(pool_id) = u32_field(row, field).filter(|&id| id != 0) else {
            return Vec::new();
        };
        let Some(pool) = self.row("ActivityRegular", "activity_regular_pool", pool_id) else {
            return Vec::new();
        };
        array_field(pool, "activity_regular_pool_item")
            .filter_map(|e| u32_field(e, "achieve_i_d"))
            .collect()
    }

    /// The one task of a daily refresh pool that is open `days_open` days after its activity started. The
    /// items are numbered by `days` from 1; after the last one the list starts over.
    pub fn activity_regular_refresh_achieve(
        &self,
        activity_id: u32,
        days_open: i64,
    ) -> Option<u32> {
        let row = self.activity_regular_row(activity_id)?;
        let pool_id = u32_field(row, "daily_refresh_pool_i_d")?;
        let pool = self.row("ActivityRegular", "activity_regular_pool", pool_id)?;
        let items = || array_field(pool, "activity_regular_pool_item");
        let length = items().filter_map(|e| u32_field(e, "days")).max()?;
        let day = days_open.rem_euclid(i64::from(length)) + 1;
        items()
            .find(|e| u32_field(e, "days").map(i64::from) == Some(day))
            .and_then(|e| u32_field(e, "achieve_i_d"))
    }

    pub fn is_daily_regular_achieve(&self, achieve_id: u32) -> bool {
        self.rows("ActivityRegular", "activity_regular")
            .iter()
            .any(|row| {
                ["daily_pool_i_d", "daily_refresh_pool_i_d"]
                    .iter()
                    .filter_map(|col| u32_field(row, col))
                    .filter_map(|pid| self.row("ActivityRegular", "activity_regular_pool", pid))
                    .any(|pool| {
                        array_field(pool, "activity_regular_pool_item")
                            .any(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))
                    })
            })
    }

    pub fn activity_regular_daily_achieves(&self, activity_id: u32) -> Vec<u32> {
        self.activity_regular_pool_achieves(activity_id, 1)
    }

    pub fn activity_regular_pool_type_for_achieve(
        &self,
        activity_id: u32,
        achieve_id: u32,
    ) -> Option<u32> {
        const POOLS: &[(u32, &str)] = &[
            (1, "daily_pool_i_d"),
            (2, "random_pool_i_d"),
            (3, "pool_i_d"),
            (4, "daily_refresh_pool_i_d"),
        ];
        let row = self.activity_regular_row(activity_id)?;
        for &(pool_type, field) in POOLS {
            let Some(pool_id) = u32_field(row, field).filter(|&id| id != 0) else {
                continue;
            };
            let Some(pool) = self.row("ActivityRegular", "activity_regular_pool", pool_id) else {
                continue;
            };
            if array_field(pool, "activity_regular_pool_item")
                .any(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))
            {
                return Some(pool_type);
            }
        }
        None
    }

    pub fn activity_quest_progress_indexes(&self, activity_id: u32) -> Vec<u32> {
        let Some(row) = self.activity_quest_row(activity_id) else {
            return Vec::new();
        };
        let cfg_id = self.activity_config_id(activity_id);
        let reward_id = u32_field(row, "activity_quest_reward_i_d").unwrap_or(cfg_id);
        let Some(r_row) = self.row("ActivityQuest", "activity_quest_reward", reward_id) else {
            return Vec::new();
        };
        array_field(r_row, "activity_quest_reward_item")
            .filter_map(|e| u32_field(e, "index"))
            .collect()
    }

    /// Returns `(Activity.i_d, gift_cfg_id, open_secs, close_secs)` for open `ActivityGift` (`type == 2`) rows.
    pub fn active_gift_activities(&self, client_seconds: i64) -> Vec<(u32, u32, i64, i64)> {
        let mut out = Vec::new();
        for row in self.rows("Activity", "activity") {
            if u32_field(row, "new_activity_type") != Some(2) {
                continue;
            }
            let Some(act_id) = u32_field(row, "i_d") else {
                continue;
            };
            let cfg_id = u32_field(row, "activity_i_d")
                .filter(|&id| id != 0)
                .unwrap_or(act_id);
            if self.row("ActivityGift", "activity_gift", cfg_id).is_none() {
                continue;
            }
            let (start, end) = activity_times(row);
            let (start, end) = (start.unwrap_or(0), end.unwrap_or(0));
            if (start == 0 && end == 0)
                || (client_seconds >= start && (end == 0 || client_seconds <= end))
            {
                out.push((act_id, cfg_id, start, end));
            }
        }
        out
    }

    pub fn activity_gift_achieves(&self, activity_id: u32) -> Vec<u32> {
        let resolved = self.activity_config_id(activity_id);
        let Some(row) = self.row("ActivityGift", "activity_gift", resolved) else {
            return Vec::new();
        };
        array_field(row, "activity_gift_item")
            .filter_map(|e| u32_field(e, "achieve_i_d"))
            .collect()
    }

    /// ActivityModel indexes by Activity.ID. The schedule points to a separate
    /// ActivitySign.ID which can be shared by many consecutive instances.
    pub fn sign_schedule(&self, activity_id: u32) -> Option<(u32, u32)> {
        let row = self.activity_row(activity_id)?;
        if !matches!(u32_field(row, "new_activity_type"), Some(1 | 14)) {
            return None;
        }
        let schedule = u32_field(row, "activity_i_d")?;
        let entries = self
            .row("ActivitySign", "activity_sign", schedule)?
            .get("activity_sign_item")?
            .as_array()?;
        if entries.is_empty()
            || entries.len() > 31
            || !entries
                .iter()
                .enumerate()
                .all(|(i, entry)| u32_field(entry, "days") == Some(i as u32 + 1))
        {
            return None;
        }
        Some((schedule, entries.len() as u32))
    }

    pub fn activity_sign_rewards(&self, activity_id: u32, day: u32) -> Option<Vec<(u32, u32)>> {
        let row = self.row("ActivitySign", "activity_sign", activity_id)?;
        let entry = row
            .get("activity_sign_item")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "days") == Some(day))?;
        Some(parse_reward_pairs(entry.get("activity_sign_reward_item")))
    }

    pub fn activity_quest_achieve_rewards(
        &self,
        activity_id: u32,
        achieve_id: u32,
    ) -> Option<Vec<(u32, u32)>> {
        let row = self.activity_quest_row(activity_id)?;
        let entry = row
            .get("activity_quest_achieve_items")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))?;
        Some(parse_reward_pairs(entry.get("activity_quest_item")))
    }

    #[expect(clippy::type_complexity)]
    pub fn activity_quest_day_achieves(
        &self,
        activity_id: u32,
        day: u32,
    ) -> Option<Vec<(u32, Vec<(u32, u32)>)>> {
        let row = self.activity_quest_row(activity_id)?;
        let items = row
            .get("activity_quest_achieve_items")
            .and_then(Value::as_array)?;
        let entries: Vec<(u32, Vec<(u32, u32)>)> = items
            .iter()
            .filter(|e| u32_field(e, "days") == Some(day))
            .filter_map(|e| {
                let achieve_id = u32_field(e, "achieve_i_d")?;
                Some((achieve_id, parse_reward_pairs(e.get("activity_quest_item"))))
            })
            .collect();
        (!entries.is_empty()).then_some(entries)
    }

    pub fn activity_quest_progress_reward(
        &self,
        activity_id: u32,
        index: u32,
    ) -> Option<(u32, u32, u32, u32)> {
        let row = self.activity_quest_row(activity_id)?;
        let cfg_id = self.activity_config_id(activity_id);
        let reward_id = u32_field(row, "activity_quest_reward_i_d").unwrap_or(cfg_id);
        let r_row = self.row("ActivityQuest", "activity_quest_reward", reward_id)?;
        let entry = r_row
            .get("activity_quest_reward_item")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "index") == Some(index))?;
        Some((
            u32_field(entry, "condition_item_i_d").unwrap_or(0),
            u32_field(entry, "condition_item_num").unwrap_or(0),
            u32_field(entry, "reward_item_i_d")?,
            u32_field(entry, "reward_item_num").unwrap_or(1).max(1),
        ))
    }

    pub fn activity_regular_reward(
        &self,
        activity_id: u32,
        pool_type: u32,
        achieve_id: u32,
    ) -> Option<Vec<(u32, u32)>> {
        let row = self.activity_regular_row(activity_id)?;
        // Client UIActivitySystem.GetPoolType / OnReward (dump.cs:612163,611979):
        // 1=daily, 2=random, 3=pool, 4=daily_refresh. No cross-pool fallback.
        let pool_id = match pool_type {
            1 => u32_field(row, "daily_pool_i_d"),
            2 => u32_field(row, "random_pool_i_d"),
            3 => u32_field(row, "pool_i_d"),
            4 => u32_field(row, "daily_refresh_pool_i_d"),
            _ => None,
        }
        .filter(|&id| id != 0)?;
        let pool = self.row("ActivityRegular", "activity_regular_pool", pool_id)?;
        let entry = pool
            .get("activity_regular_pool_item")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))?;
        Some(parse_reward_pairs(
            entry.get("activity_regular_pool_reward_item"),
        ))
    }

    pub fn activity_gift_reward(
        &self,
        activity_id: u32,
        achieve_id: u32,
    ) -> Option<Vec<(u32, u32)>> {
        let cfg_id = self.activity_config_id(activity_id);
        let row = self.row("ActivityGift", "activity_gift", cfg_id)?;
        let entry = row
            .get("activity_gift_item")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))?;
        Some(parse_reward_pairs(entry.get("a_activity_gift_reward_item")))
    }

    pub fn battle_pass_row(&self, bp_id: u32) -> Option<&Value> {
        self.row("BattlePass", "battle_pass", bp_id)
    }

    pub fn battle_pass_level_reward(
        &self,
        bp_id: u32,
        level: u32,
        is_free: bool,
    ) -> Option<(u32, u32)> {
        let row = self.battle_pass_row(bp_id)?;
        let entry = row
            .get("battle_pass_level_ups")
            .and_then(Value::as_array)?
            .iter()
            .find(|e| u32_field(e, "level") == Some(level))?;
        let rewards = entry.get("battle_pass_reward").and_then(Value::as_array)?;
        let picked = if is_free {
            rewards.first()
        } else {
            rewards.get(1).or_else(|| rewards.first())
        }?;
        Some((
            u32_field(picked, "item_i_d")?,
            u32_field(picked, "item_num").unwrap_or(1).max(1),
        ))
    }

    pub fn battle_pass_quest_exp(&self, bp_id: u32, achieve_id: u32) -> Option<u32> {
        self.battle_pass_quest(bp_id, achieve_id)
            .map(|(_, exp)| exp)
    }

    pub fn battle_pass_quest(&self, bp_id: u32, achieve_id: u32) -> Option<(u8, u32)> {
        let row = self.battle_pass_row(bp_id)?;
        for (period, key) in [
            (1, "day_quest_i_d"),
            (2, "week_quest_i_d"),
            (0, "season_quest_i_d"),
        ] {
            if let Some(qid) = u32_field(row, key)
                && let Some(q_row) = self.row("BattlePass", "battle_pass_queset", qid)
                && let Some(found) = q_row
                    .get("battle_pass_queset_item")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|e| u32_field(e, "achieve_i_d") == Some(achieve_id))
            {
                return Some((period, u32_field(found, "exp")?));
            }
        }
        None
    }

    pub fn battle_pass_max_week_exp(&self, bp_id: u32) -> Option<u32> {
        let row = self.battle_pass_row(bp_id)?;
        u32_field(row, "max_exp").filter(|&v| v > 0)
    }

    pub fn battle_pass_all_quests(&self, bp_id: u32) -> Vec<(u8, u32, u32)> {
        let Some(row) = self.battle_pass_row(bp_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (period, key) in [
            (1_u8, "day_quest_i_d"),
            (2_u8, "week_quest_i_d"),
            (0_u8, "season_quest_i_d"),
        ] {
            if let Some(qid) = u32_field(row, key)
                && let Some(q_row) = self.row("BattlePass", "battle_pass_queset", qid)
            {
                for entry in array_field(q_row, "battle_pass_queset_item") {
                    if let (Some(achieve_id), Some(exp)) =
                        (u32_field(entry, "achieve_i_d"), u32_field(entry, "exp"))
                    {
                        out.push((period, achieve_id, exp));
                    }
                }
            }
        }
        out
    }

    pub fn turntable_rule(&self, id: u32) -> Option<TurntableRule> {
        let (activity_id, config_id) = if let Some(act_row) = self
            .activity_row(id)
            .filter(|r| u32_field(r, "new_activity_type") == Some(6))
        {
            (id, u32_field(act_row, "activity_i_d").unwrap_or(id))
        } else {
            (id, id)
        };
        let row = self.row("ActivityTurntable", "activity_turntable", config_id)?;
        let pool_id = u32_field(row, "turntable_pool_i_d")?;
        let slots = self
            .row("ActivityTurntable", "turntable_pool", pool_id)?
            .get("turntable_pool_item")?
            .as_array()?;
        let mut indexes = std::collections::BTreeSet::new();
        let slots: Vec<_> = slots
            .iter()
            .map(|entry| {
                let index = u32_field(entry, "index").filter(|&n| n > 0)?;
                if !indexes.insert(index) {
                    return None;
                }
                let item_id =
                    u32_field(entry, "item_i_d").filter(|id| self.item_tag(*id).is_some())?;
                Some(TurntableSlotTemplate {
                    index,
                    item_id,
                    item_num: u32_field(entry, "item_num").filter(|&n| n > 0)?,
                    weight: u32_field(entry, "weight").filter(|&n| n > 0)?,
                    limit_num: u32_field(entry, "limit_num").filter(|&n| n > 0)?,
                    is_special: entry
                        .get("is_special")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect::<Option<_>>()?;
        if slots.is_empty() {
            return None;
        }
        let cost_item_id =
            u32_field(row, "cost_item_i_d").filter(|id| self.item_tag(*id).is_some())?;
        Some(TurntableRule {
            activity_id,
            config_id,
            cost_item_id,
            first_cost: u32_field(row, "first_one_need_item_num")?,
            next_cost: u32_field(row, "one_need_item_num").filter(|&n| n > 0)?,
            new_turntable_type: u32_field(row, "new_turntable_type").unwrap_or(0),
            slots,
        })
    }

    pub fn shovels(&self) -> Vec<ShovelTemplate> {
        self.rows("Shovel", "shovel")
            .iter()
            .filter_map(|row| {
                let id = u32_field(row, "i_d")?;
                let item_id = u32_field(row, "item_i_d").unwrap_or(id);
                Some(ShovelTemplate {
                    id,
                    item_id,
                    excavate_time: u32_field(row, "excavate_time").unwrap_or(0),
                    success_rate: u32_field(row, "success_rate").unwrap_or(1000),
                    collection_id: u32_field(row, "collection_i_d").unwrap_or(0),
                })
            })
            .collect()
    }

    /// Items that are treasure maps (bag tag 53).
    pub fn treasure_map_items(&self) -> Vec<u32> {
        self.rows("Item", "item")
            .iter()
            .filter(|row| u32_field(row, "new_bag_item_tag") == Some(53))
            .filter_map(|row| u32_field(row, "i_d"))
            .collect()
    }

    /// Open-world scenes that a treasure map may lead to: the ones the client lets this player
    /// enter (`SceneConfigData.IsUnLock`). It opens a scene by a finished quest (type 4) or by one
    /// that has started (type 5); no open-world scene of this data uses another type.
    /// `quests` holds the status of every quest of the player.
    pub fn treasure_map_scenes(&self, quests: &BTreeMap<u32, i32>) -> Vec<u32> {
        self.rows("Scene", "scene")
            .iter()
            .filter_map(|row| {
                let id = u32_field(row, "i_d").filter(|&id| self.is_public_scene(id))?;
                let needed = match u32_field(row, "new_scene_unlock_type") {
                    Some(4) => 3,
                    Some(5) => 1,
                    None => return Some(id),
                    Some(_) => return None,
                };
                let status = quests.get(&u32_field(row, "para1")?).copied();
                (status.unwrap_or(0) >= needed).then_some(id)
            })
            .collect()
    }

    pub fn restaurant_dungeon_by_activity(&self, activity_id: u32) -> Option<&Value> {
        self.rows("RestaurantGame", "restaurant_dungeon")
            .iter()
            .find(|r| {
                u32_field(r, "activity_i_d") == Some(activity_id)
                    || u32_field(r, "i_d") == Some(activity_id)
            })
    }

    pub fn restaurant_has_activity(&self, activity_id: u32) -> bool {
        self.restaurant_dungeon_by_activity(activity_id).is_some()
            || self
                .row("RestaurantGame", "restaurant_game_food", activity_id)
                .is_some()
    }

    pub fn restaurant_desk_bags(&self, activity_id: u32) -> Option<Vec<(u32, Option<u32>)>> {
        let row = self.row("RestaurantGame", "restaurant_desk_bag", activity_id)?;
        Some(
            array_field(row, "restaurant_desk_bag_group_info")
                .filter_map(|e| {
                    let bag_id = u32_field(e, "bag_i_d")?;
                    let unlock_dungeon = u32_field(e, "unlock_dungon_i_d").filter(|&d| d != 0);
                    Some((bag_id, unlock_dungeon))
                })
                .collect(),
        )
    }

    pub fn restaurant_random_pool(
        &self,
        activity_id: u32,
        pool_id: u32,
    ) -> Option<RestaurantPoolTemplate> {
        let row = self.row("RestaurantGame", "restaurant_random_pool", pool_id)?;
        if let Some(act) = u32_field(row, "activity_i_d")
            && act != activity_id
        {
            return None;
        }
        let food_ids: Vec<u32> = array_field(row, "restaurant_random_pool_group_info")
            .filter_map(|e| u32_field(e, "food_id"))
            .collect();
        if food_ids.is_empty() {
            return None;
        }
        let rate_min = u32_field(row, "rate_min").unwrap_or(1).max(1);
        let rate_max = u32_field(row, "rate_max").unwrap_or(rate_min).max(rate_min);
        Some(RestaurantPoolTemplate {
            pool_id,
            food_ids,
            rate_min,
            rate_max,
        })
    }

    pub fn restaurant_food(
        &self,
        activity_id: u32,
        food_id: u32,
    ) -> Option<RestaurantFoodTemplate> {
        let row = self.row("RestaurantGame", "restaurant_game_food", activity_id)?;
        let entry = array_field(row, "restaurant_game_food_group_info")
            .find(|e| u32_field(e, "food_i_d") == Some(food_id))?;
        Some(RestaurantFoodTemplate {
            food_id,
            food_level: u32_field(entry, "food_level").unwrap_or(1),
            food_type: u32_field(entry, "food_type").unwrap_or(1),
            synthetic_target: u32_field(entry, "synthetic_target").unwrap_or(0),
            recycling_price_min: u32_field(entry, "recycling_price_min").unwrap_or(0),
            recycling_price_max: u32_field(entry, "recycling_price_max").unwrap_or(0),
        })
    }

    pub fn restaurant_dungeons(&self, activity_id: u32) -> Vec<RestaurantDungeonTemplate> {
        self.rows("RestaurantGame", "restaurant_dungeon")
            .iter()
            .filter(|r| {
                u32_field(r, "activity_i_d") == Some(activity_id)
                    || u32_field(r, "i_d") == Some(activity_id)
            })
            .filter_map(|r| {
                let id = u32_field(r, "i_d")?;
                let orders = array_field(r, "restaurant_dungeon_group_info")
                    .map(|o| {
                        (
                            u32_field(o, "food_type").unwrap_or(1),
                            u32_field(o, "food_level").unwrap_or(1),
                            u32_field(o, "order_quantity").unwrap_or(1),
                        )
                    })
                    .collect();
                Some(RestaurantDungeonTemplate {
                    id,
                    unlock_dungeon_id: u32_field(r, "unlock_dungeon_i_d").unwrap_or(0),
                    is_refresh: r
                        .get("is_refresh")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    orders,
                })
            })
            .collect()
    }

    pub fn restaurant_quests(&self, activity_id: u32) -> Vec<RestaurantQuestTemplate> {
        let Some(row) = self.row("RestaurantGame", "restaurant_game_quest", activity_id) else {
            return Vec::new();
        };
        array_field(row, "restaurant_game_quest_group_info")
            .filter_map(|e| {
                Some(RestaurantQuestTemplate {
                    quest_id: u32_field(e, "game_quest_i_d")?,
                    coin_item_id: u32_field(e, "game_coin_i_d")?,
                    coin_num: u32_field(e, "game_coin").unwrap_or(0),
                    integral_item_id: u32_field(e, "game_integral_item").unwrap_or(0),
                    integral_num: u32_field(e, "game_integral").unwrap_or(0),
                    param_dungeon_id: u32_field(e, "param").unwrap_or(0),
                })
            })
            .collect()
    }

    pub fn restaurant_quest_reward(&self, quest_id: u32) -> Option<(u32, u32)> {
        for group in self.rows("RestaurantGame", "restaurant_game_quest") {
            if let Some(found) = group
                .get("restaurant_game_quest_group_info")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|e| u32_field(e, "game_quest_i_d") == Some(quest_id))
            {
                return Some((
                    u32_field(found, "game_coin_i_d")?,
                    u32_field(found, "game_coin").unwrap_or(1).max(1),
                ));
            }
        }
        None
    }

    pub fn sandbag_activity(&self, activity_id: u32) -> Option<SandbagActivityTemplate> {
        let resolved_id = self
            .row("InteractionActivity", "activity_interaction", activity_id)
            .and_then(|r| u32_field(r, "i_d"))
            .or_else(|| {
                self.row("Activity", "activity", activity_id)
                    .filter(|r| u32_field(r, "new_activity_type") == Some(12))
                    .and_then(|r| u32_field(r, "activity_i_d"))
            })?;
        let row = self.row("InteractionActivity", "activity_interaction", resolved_id)?;
        let object_id = u32_field(row, "object_i_d").unwrap_or(0);
        let pools = array_field(row, "activity_interaction_item")
            .filter_map(|e| {
                Some(SandbagPoolTemplate {
                    index: u32_field(e, "index")?,
                    reward_pool_group_id: u32_field(e, "reward_pool_group_i_d")?,
                    output_ceiling: u32_field(e, "output_ceiling").unwrap_or(1),
                    reset_type: u32_field(e, "reset_type").unwrap_or(0),
                    special_type: u32_field(e, "special_type").unwrap_or(0),
                })
            })
            .collect();
        let server_milestones = self
            .row("InteractionActivity", "full_server_activity", resolved_id)
            .map(|fsa| {
                array_field(fsa, "full_server_activity_item")
                    .filter_map(|e| {
                        Some(SandbagServerMilestone {
                            index: u32_field(e, "index")?,
                            completion_count: e
                                .get("completion_count")
                                .and_then(Value::as_i64)
                                .unwrap_or(0),
                            rewards: parse_reward_pairs(e.get("full_server_activity_reward_item")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(SandbagActivityTemplate {
            interaction_id: resolved_id,
            object_id,
            pools,
            server_milestones,
        })
    }

    pub fn jinli_row(&self, activity_id: u32) -> Option<&Value> {
        self.row("ActivityJinli", "jinli", activity_id)
    }

    pub fn explore_area_row(&self, explore_id: u32) -> Option<&Value> {
        self.row("Explore", "explore_area", explore_id)
    }

    pub fn explore_activity_row(&self, explore_id: u32) -> Option<&Value> {
        self.row("Explore", "explore_activity", explore_id)
    }

    pub fn explore_interval_row(&self, explore_id: u32) -> Option<&Value> {
        self.row("Explore", "explore_interval", explore_id)
    }

    pub fn explore_processing_max_count(&self) -> usize {
        self.global_config_u32("Explore_ProcessIng_MaxCount")
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(1)
    }

    pub fn explore_area_config(&self, explore_id: u32) -> Option<ExploreAreaTemplate> {
        let row = self.explore_area_row(explore_id)?;
        let need_secs = row
            .get("need_time")
            .and_then(Value::as_i64)
            .unwrap_or(600)
            .max(0);
        let mut item_ids = Vec::new();
        for entry in array_field(row, "explore_area_item") {
            if let Some(iid) = u32_field(entry, "rewar_item_i_d") {
                item_ids.push(iid);
            }
        }
        Some(ExploreAreaTemplate {
            explore_id,
            need_time_ms: need_secs.saturating_mul(1_000),
            quick_need_item: u32_field(row, "quick_need_item").unwrap_or(102),
            quick_need_item_count: u32_field(row, "quick_need_item_count").unwrap_or(1),
            need_scene_id: u32_field(row, "need_scene_i_d").unwrap_or(0),
            need_player_level: u32_field(row, "need_player_level").unwrap_or(1),
            need_item: u32_field(row, "need_item").unwrap_or(0),
            need_item_count: u32_field(row, "need_item_count").unwrap_or(0),
            special_reward_item_id: u32_field(row, "special_reward_item_i_d").filter(|&v| v != 0),
            difficulty: u32_field(row, "new_explore_difficulty").unwrap_or(0),
            item_ids,
        })
    }

    pub fn explore_activity_config(&self, explore_id: u32) -> Option<ExploreActivityTemplate> {
        let row = self.explore_activity_row(explore_id)?;
        let need_secs = row
            .get("need_time")
            .and_then(Value::as_i64)
            .unwrap_or(14_400)
            .max(0);
        let mut item_ids = Vec::new();
        for entry in array_field(row, "explore_activity_item") {
            if let Some(iid) = u32_field(entry, "rewar_item_i_d") {
                item_ids.push(iid);
            }
        }
        Some(ExploreActivityTemplate {
            explore_id,
            need_time_ms: need_secs.saturating_mul(1_000),
            max_times: u32_field(row, "max_times").unwrap_or(0),
            quick_need_item: u32_field(row, "quick_need_item").unwrap_or(102),
            quick_need_item_count: u32_field(row, "quick_need_item_count").unwrap_or(10),
            special_reward_item_id: u32_field(row, "special_reward_item_i_d").filter(|&v| v != 0),
            item_ids,
        })
    }

    pub fn explore_interval_config(&self, interval_id: u32) -> Option<ExploreIntervalTemplate> {
        let row = self.explore_interval_row(interval_id)?;
        let retention_secs = row
            .get("retention_time")
            .and_then(Value::as_i64)
            .unwrap_or(172_800)
            .max(0);
        let secs = row
            .get("time")
            .and_then(Value::as_i64)
            .unwrap_or(14_400)
            .max(0);
        Some(ExploreIntervalTemplate {
            interval_id,
            retention_time_ms: retention_secs.saturating_mul(1_000),
            time_ms: secs.saturating_mul(1_000),
            need_item_id: u32_field(row, "need_item_i_d").unwrap_or(0),
            captain_count: u32_field(row, "captain_count").unwrap_or(0),
            member_count: u32_field(row, "member_count").unwrap_or(0),
            quick_need_item: u32_field(row, "quick_need_item").unwrap_or(102),
            quick_need_item_count: u32_field(row, "quick_need_item_count").unwrap_or(10),
        })
    }

    pub fn pet_by_monster(&self, monster_id: u32) -> Option<&Value> {
        self.rows("Pet", "pet")
            .iter()
            .find(|r| u32_field(r, "monster_i_d") == Some(monster_id))
    }

    pub fn pet_row(&self, pet_item_id: u32) -> Option<&Value> {
        self.row("Pet", "pet", pet_item_id)
    }

    pub fn pet_template_by_monster(&self, monster_id: u32) -> Option<PetTemplate> {
        let row = self.pet_by_monster(monster_id)?;
        Some(PetTemplate {
            item_id: u32_field(row, "i_d")?,
            monster_id,
            hp: u32_field(row, "hp").unwrap_or(50),
            pow: u32_field(row, "pow").unwrap_or(50),
            str_val: u32_field(row, "str").unwrap_or(50),
            int_val: u32_field(row, "int").unwrap_or(50),
            dex: u32_field(row, "dex").unwrap_or(50),
            luc: u32_field(row, "luc").unwrap_or(50),
            rarity: u32_field(row, "rarity").unwrap_or(1),
            release_reward_ids: row
                .get("release_reward")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64().and_then(|x| u32::try_from(x).ok()))
                .collect(),
        })
    }

    /// How many of a catcher item one throw uses, or `None` when the item is not a catcher.
    /// Source: `catcher` in `Expression.json`.
    pub fn catcher_cost(&self, item_id: u32) -> Option<u32> {
        self.rows("Expression", "catcher")
            .iter()
            .find(|row| u32_field(row, "need_item_i_d") == Some(item_id))
            .and_then(|row| u32_field(row, "need_item_count"))
    }

    pub fn pet_nature_ids(&self) -> Vec<u32> {
        let ids: Vec<u32> = self
            .rows("Pet", "nature")
            .iter()
            .filter_map(|r| u32_field(r, "i_d"))
            .collect();
        if ids.is_empty() { vec![110] } else { ids }
    }

    pub fn pet_completeness_ids(&self) -> Vec<u32> {
        let ids: Vec<u32> = self
            .rows("Pet", "completeness")
            .iter()
            .filter_map(|r| u32_field(r, "i_d"))
            .collect();
        if ids.is_empty() { vec![100_000] } else { ids }
    }

    pub fn pet_bag_capacity(&self) -> usize {
        self.global_config_u32("PetBagOriginal")
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v > 0)
            .unwrap_or(100)
    }

    pub fn pet_release_rewards(&self, pet_item_id: u32) -> Vec<(u32, u32)> {
        self.pet_release_rewards_for_star(pet_item_id, 1)
    }

    pub fn pet_release_rewards_for_star(&self, pet_item_id: u32, star: u32) -> Vec<(u32, u32)> {
        let Some(pet) = self.pet_row(pet_item_id) else {
            return Vec::new();
        };
        let tier_idx = usize::try_from(star.saturating_sub(1)).unwrap_or(0);
        let mut items = Vec::new();
        for rid in pet
            .get("release_reward")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|x| u32::try_from(x).ok()))
        {
            if let Some(row) = self.row("Pet", "release_reward", rid)
                && let Some(arr) = row.get("release_reward_item").and_then(Value::as_array)
                && let Some(entry) = arr.get(tier_idx).or_else(|| arr.first())
                && let Some(item_id) = u32_field(entry, "release_reward_i_d")
            {
                let count = u32_field(entry, "release_reward_count").unwrap_or(1).max(1);
                items.push((item_id, count));
            }
        }
        items
    }

    pub fn action_row(&self, action_id: u32) -> Option<&Value> {
        self.row("Action", "action_info", action_id)
    }

    pub fn expression_row(&self, emoji_id: u32) -> Option<&Value> {
        self.row("Expression", "expression", emoji_id)
    }

    pub fn music_note_row(&self, note_id: u32) -> Option<&Value> {
        self.row("MusicNote", "music_note", note_id)
    }

    pub fn item_quality(&self, item_id: u32) -> Option<u32> {
        self.item_row(item_id).and_then(|r| u32_field(r, "quality"))
    }

    pub fn character_max_star(&self, character_id: u32) -> u32 {
        let Some(char_row) = self.character_row(character_id) else {
            return 5;
        };
        let star_id = u32_field(char_row, "star_effect_i_d").unwrap_or(1);
        let Some(star_row) = self
            .row("Character", "character_star", star_id)
            .or_else(|| self.row("Character", "character_star", 1))
        else {
            return 5;
        };
        star_row
            .get("star_info")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| u32_field(e, "star"))
            .max()
            .unwrap_or(5)
    }

    pub fn character_repeat_item(&self, character_id: u32) -> Option<u32> {
        self.character_row(character_id)
            .and_then(|r| u32_field(r, "repeat_item_i_d"))
    }

    pub fn gacha_config_reward(&self, key: &str) -> Option<(u32, u32)> {
        let raw = self.global_config_str(key)?;
        let (id_s, cnt_s) = raw.split_once(':')?;
        let id = id_s.trim().parse::<u32>().ok()?;
        let cnt = cnt_s.trim().parse::<u32>().ok()?.max(1);
        Some((id, cnt))
    }

    pub fn gacha_fashion_voucher(
        &self,
        ui_gacha_type: u32,
        is_character: bool,
        is_poster: bool,
        quality: u32,
    ) -> Option<(u32, u32)> {
        if ui_gacha_type == 5 || self.item_row(107).is_none() {
            return None;
        }
        if is_character {
            if quality >= 4 {
                return Some((107, 1500));
            }
            if quality == 3 {
                return Some((107, 500));
            }
        } else if is_poster {
            if quality >= 4 {
                return Some((107, 500));
            }
            if quality == 3 {
                return Some((107, 50));
            }
        }
        None
    }

    pub fn item_in_battle_bag(&self, item_id: u32) -> bool {
        let Some(tag) = self.item_tag(item_id) else {
            return false;
        };
        let rows = self.rows("Item", "item_tag");
        if rows.is_empty() {
            return matches!(tag, 2 | 3 | 8);
        }
        rows.iter().any(|row| {
            row.get("new_tag").and_then(Value::as_i64) == Some(i64::from(tag))
                && row.get("in_battle_bag").and_then(Value::as_bool) == Some(true)
        })
    }

    pub fn item_stack_limit(&self, item_id: u32) -> u32 {
        self.item_row(item_id)
            .and_then(|r| u32_field(r, "stack_count"))
            .unwrap_or(99)
            .max(1)
    }

    pub fn battle_bag_max_capacity(
        &self,
        ability_nodes: &[(u32, u32)],
        moonstone_pages: &[(u32, Vec<u32>)],
    ) -> u32 {
        let base = self
            .global_config_u32("Player_BattleBag_Max_Count")
            .unwrap_or(30);
        let ability_bonus: u32 = ability_nodes
            .iter()
            .filter(|&&(id, _)| id == 1040)
            .map(|&(_, lv)| lv)
            .sum();
        let mut moonstone_bonus = 0_u32;
        for (page, active_box_ids) in moonstone_pages {
            let Some(area) = self.moonstone_area_for_page(*page) else {
                continue;
            };
            let unlock_id = u32_field(area, "unlock_i_d").unwrap_or(*page);
            let Some(unlock_row) = self.row("MoonStone", "stone_unlock_data", unlock_id) else {
                continue;
            };
            let Some(groups) = unlock_row
                .get("stone_unlock_data_group_info")
                .and_then(Value::as_array)
            else {
                continue;
            };
            for &box_id in active_box_ids {
                let Some(entry) = groups
                    .iter()
                    .find(|e| u32_field(e, "box_i_d") == Some(box_id))
                else {
                    continue;
                };
                let Some(string_id) = u32_field(entry, "string_i_d") else {
                    continue;
                };
                let Some(str_row) =
                    self.row("String_Simplified", "string_moon_stone_text", string_id)
                else {
                    continue;
                };
                for text in array_field(str_row, "text").filter_map(Value::as_str) {
                    if let Some((_, tail)) = text.split_once("临时背包格子数量+")
                        && let Ok(n) = tail.trim().parse::<u32>()
                    {
                        moonstone_bonus = moonstone_bonus.saturating_add(n);
                    }
                }
            }
        }
        base.saturating_add(ability_bonus)
            .saturating_add(moonstone_bonus)
    }

    /// Render class and payout class are separate in the pinned table.
    pub fn treasure_box_needs_explicit_reward(&self, id: u32) -> bool {
        self.treasure_box_row(id).is_some_and(|r| {
            r["new_treasure_box_reward_type"] == 4 || r["new_treasure_box_reward_show_type"] == 1
        })
    }

    /// Single display entries in the overworld and DungeonSpecial placements
    /// require a single payout. A cost-bound activity chest has its own rule.
    pub fn hidden_chest(&self, id: u32) -> bool {
        self.treasure_box_row(id).is_some_and(|r| {
            r["new_treasure_box_type"] == 1
                && (r["new_treasure_box_reward_type"] == 4
                    || matches!(self.treasure_box_show_type(id), 1 | 3))
        })
    }

    pub fn hidden_chest_pool_v2(&self) -> Vec<u32> {
        let mut excluded = std::collections::BTreeSet::new();
        for (file, table, list) in [
            ("Gacha", "reward_pool", "items"),
            ("Shop", "pool", "items"),
            ("ActivityTurntable", "turntable_pool", "turntable_pool_item"),
        ] {
            for item in self
                .rows(file, table)
                .iter()
                .flat_map(|r| array_field(r, list))
            {
                for field in ["item_i_d", "add_item_i_d"] {
                    if let Some(id) = u32_field(item, field) {
                        excluded.insert(id);
                    }
                }
            }
        }
        for row in self.rows("BattlePass", "battle_pass") {
            for lv in array_field(row, "battle_pass_level_ups") {
                for k in ["free_reward", "payment_reward"] {
                    for it in array_field(lv, k) {
                        if let Some(id) = u32_field(it, "item_i_d") {
                            excluded.insert(id);
                        }
                    }
                }
            }
        }
        for row in self.rows("BlessingTree", "blessing_tree_info") {
            for node in array_field(row, "blessing_tree_info_group_info") {
                if let Some(id) = u32_field(node, "reward_item_i_d") {
                    excluded.insert(id);
                }
            }
        }
        // Wiki (kfkjof_wiki_full_text.json) + cn_nov25_compiled verified non-set, non-shop, non-Gacha pool:
        // - 1 loose red-chest fashion piece (所属套装 = 散件, 获取方式 = 红宝箱): 4100121 (蒸汽风礼帽)
        // - 13 空间红宝箱 weapons (tier 3)
        // - 28 异变红宝箱 weapons (tier 3)
        // - 11 Reward 1601..1652 red-chest umbrellas/gliders (tag 31)
        const VERIFIED_IDS: &[u32] = &[
            4100121, 1102303, 1102304, 1102305, 1102306, 1201305, 1202302, 1202307, 1302302,
            1302305, 1303304, 1401304, 1403303, 1403304, 1101305, 1101306, 1102302, 1103302,
            1103303, 1103304, 1104301, 1104302, 1104303, 1104304, 1104305, 1201302, 1201304,
            1201306, 1202303, 1302303, 1303302, 1303303, 1303305, 1303306, 1401303, 1401305,
            1401308, 1402302, 1402303, 1402304, 1402305, 1403302, 4054, 4062, 4063, 4153, 4200,
            4260, 4265, 4314, 4317, 4353, 4354,
        ];
        VERIFIED_IDS
            .iter()
            .copied()
            .filter(|&id| {
                self.item_row(id).is_some()
                    && !excluded.contains(&id)
                    && !self.is_dev_placeholder_item_text(id)
                    && self.item_is_released(id)
                    && match self.item_tag(id) {
                        Some(21) => {
                            self.fashion_row(id).is_some_and(|f| {
                                f["asset_full_name"].is_string()
                                    && f.get("only_character_i_d").is_none()
                            }) && self.row("Spin", "spin_item", id).is_some_and(|r| {
                                r["is_show"] == true && r["is_handbook_show"] == true
                            })
                        }
                        Some(2) => self.is_valid_drop_weapon(id),
                        Some(31) => true,
                        _ => false,
                    }
            })
            .collect()
    }

    pub fn treasure_box_explicit_pool(&self, id: u32) -> Option<u32> {
        let row = self.treasure_box_row(id)?;
        let pool = u32_field(row, "reward_i_d").or_else(|| u32_field(row, "relate_i_d"))?;
        (self.row("Reward", "reward_pool", pool).is_some()
            || self.row("Reward", "reward_item_pool", pool).is_some())
        .then_some(pool)
    }

    pub fn treasure_box_show_type(&self, box_id: u32) -> u32 {
        self.treasure_box_row(box_id)
            .and_then(|r| u32_field(r, "new_treasure_box_reward_show_type"))
            .unwrap_or(0)
    }

    pub fn item_display_name(&self, item_id: u32) -> Option<&str> {
        let text_id = self
            .item_row(item_id)
            .and_then(|r| u32_field(r, "text_i_d"))
            .unwrap_or(item_id);
        let row = self.row("String_Simplified", "string_item_text", text_id)?;
        row.get("text")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_str)
    }

    pub fn item_display_desc(&self, item_id: u32) -> Option<&str> {
        let text_id = self
            .item_row(item_id)
            .and_then(|r| u32_field(r, "text_i_d"))
            .unwrap_or(item_id);
        let row = self.row("String_Simplified", "string_item_text", text_id)?;
        row.get("text")
            .and_then(Value::as_array)
            .and_then(|arr| arr.get(1))
            .and_then(Value::as_str)
    }

    /// Release eligibility for new grants, independent of inventory replay.
    pub fn item_is_released(&self, item_id: u32) -> bool {
        !self.item_display_name(item_id).is_some_and(|name| {
            name.trim().starts_with("测试道具")
                || name.contains("（测试）")
                || name.contains("(测试)")
        })
    }

    pub fn is_dev_placeholder_item_text(&self, item_id: u32) -> bool {
        if self
            .rows("String_Simplified", "string_item_text")
            .is_empty()
        {
            return false;
        }
        let Some(name) = self.item_display_name(item_id) else {
            return true;
        };
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return true;
        }
        let desc = self.item_display_desc(item_id).unwrap_or("").trim();
        !self.item_is_released(item_id)
            || trimmed.contains('-')
                && (desc.ends_with("的描述")
                    || trimmed.contains("-L-")
                    || trimmed.contains("-M-")
                    || trimmed.contains("-R-")
                    || trimmed.contains("测试"))
    }

    pub fn is_valid_drop_weapon(&self, weapon_id: u32) -> bool {
        let Some(row) = self.weapon_row(weapon_id) else {
            return false;
        };
        if !matches!(u32_field(row, "new_weapon_system_type"), Some(1..=5)) {
            return false;
        }
        if let Some(item_ref) = u32_field(row, "item_i_d")
            && item_ref != weapon_id
        {
            return false;
        }
        if row.get("item_i_d").is_some() && u32_field(row, "item_i_d").unwrap_or(0) == 0 {
            return false;
        }
        let prop_id = u32_field(row, "weapon_property_i_d").unwrap_or(0);
        if prop_id == 0 || prop_id == 9_999_999 {
            return false;
        }
        if let Some(asset) = row.get("asset_full_name").and_then(Value::as_str)
            && (asset.is_empty() || asset.ends_with('/'))
        {
            return false;
        }
        if self.is_dev_placeholder_item_text(weapon_id) {
            return false;
        }
        if !self
            .weapon_property_tier(weapon_id, 1)
            .is_some_and(|tpl| tpl.min_attack >= 5)
        {
            return false;
        }
        let Some(prop_row) = self.row("Weapon", "weapon_property", prop_id) else {
            return false;
        };
        !array_field(prop_row, "weapon_property_group_info").any(|g| {
            u32_field(g, "min_level").is_some_and(|lv| lv >= 90)
                && g.get("max_attack").and_then(Value::as_f64).unwrap_or(0.0) < 100.0
        })
    }

    pub fn is_valid_drop_armor(&self, armor_id: u32) -> bool {
        let Some(row) = self.armor_row(armor_id) else {
            return false;
        };
        if let Some(suit_index) = u32_field(row, "suit_index")
            && suit_index >= 8
        {
            return false;
        }
        if let Some(item_ref) = u32_field(row, "item_i_d")
            && item_ref != armor_id
        {
            return false;
        }
        let prop_id = u32_field(row, "armor_property_i_d").unwrap_or(0);
        if prop_id == 0 || prop_id == 9_999_999 {
            return false;
        }
        if self.is_dev_placeholder_item_text(armor_id) {
            return false;
        }
        self.armor_property_tier(armor_id, 1).is_some()
    }

    pub fn world_level_gear_range(&self, world_level_wire: u32) -> (u32, u32) {
        let mut levels = self.world_levels().to_vec();
        levels.sort_by_key(|wl| wl.wire.get());
        if levels.is_empty() {
            return (1, 1);
        }
        let idx = levels
            .iter()
            .rposition(|wl| u32::from(wl.wire.get()) <= world_level_wire)
            .unwrap_or(0);
        let max_lv = levels[idx].monster_level.max(1);
        let min_lv = idx.checked_sub(1).map_or(1, |prev| {
            levels[prev].monster_level.saturating_add(1).min(max_lv)
        });
        (min_lv, max_lv)
    }

    pub fn scaled_weapon_template(
        &self,
        weapon_id: u32,
        requested_level: u32,
        seed: u64,
    ) -> Option<ScaledGearTemplate> {
        self.scaled_weapon_template_with_profile(
            weapon_id,
            requested_level,
            seed,
            GearRollProfile::StaminaFarm,
        )
    }

    pub fn scaled_weapon_template_with_profile(
        &self,
        weapon_id: u32,
        requested_level: u32,
        seed: u64,
        profile: GearRollProfile,
    ) -> Option<ScaledGearTemplate> {
        let weapon = self.weapon_row(weapon_id)?;
        let prop_id = u32_field(weapon, "weapon_property_i_d")?;
        if prop_id == 9_999_999 {
            return None;
        }
        let prop_row = self.row("Weapon", "weapon_property", prop_id)?;
        let entries = prop_row
            .get("weapon_property_group_info")
            .and_then(Value::as_array)?;
        if entries.is_empty() {
            return None;
        }
        let min_bound = entries
            .iter()
            .filter_map(|e| u32_field(e, "min_level"))
            .min()
            .unwrap_or(1);
        let max_bound = entries
            .iter()
            .filter_map(|e| u32_field(e, "max_level"))
            .max()
            .unwrap_or(100)
            .max(min_bound);
        let level = requested_level.clamp(min_bound, max_bound);
        let tier = entries
            .iter()
            .find(|entry| {
                let min_lv = u32_field(entry, "min_level").unwrap_or(1);
                let max_lv = u32_field(entry, "max_level").unwrap_or(u32::MAX);
                (min_lv..=max_lv).contains(&level)
            })
            .or_else(|| entries.last())?;

        let tier_min = u32_field(tier, "min_level").unwrap_or(level);
        let tier_max = u32_field(tier, "max_level")
            .unwrap_or(tier_min)
            .max(tier_min);
        let t = if tier_max > tier_min {
            f64::from(level - tier_min) / f64::from(tier_max - tier_min)
        } else {
            0.0
        };
        let min_flt = tier
            .get("min_float_value")
            .and_then(Value::as_f64)
            .unwrap_or(0.9);
        let max_flt = tier
            .get("max_float_value")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .max(min_flt);
        let flt_unit = {
            let u1 = f64::from(((seed >> 12) & 0xFFFF) as u32) / 65535.0;
            match profile {
                GearRollProfile::StaminaFarm => u1,
                GearRollProfile::NormalChest => {
                    let u2 = f64::from(((seed >> 28) & 0xFFFF) as u32) / 65535.0;
                    u1.min(u2)
                }
            }
        };
        let flt = min_flt + (max_flt - min_flt) * flt_unit;

        let min_atk = tier
            .get("min_attack")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let max_atk = tier
            .get("max_attack")
            .and_then(Value::as_f64)
            .unwrap_or(min_atk)
            .max(min_atk);
        let base_atk = min_atk + (max_atk - min_atk) * t;
        let atk_mult = match profile {
            GearRollProfile::StaminaFarm => flt,
            GearRollProfile::NormalChest => 0.85 * flt + 0.15 * min_flt,
        };
        let attack = GearUnits::CatalogRaw.encode(base_atk * atk_mult).max(1);

        let min_bal = tier
            .get("min_damage_balance")
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        let max_bal = tier
            .get("max_damage_balance")
            .and_then(Value::as_f64)
            .unwrap_or(min_bal)
            .max(min_bal);
        let damage_balance = match profile {
            GearRollProfile::StaminaFarm => GearUnits::RatioToPoints.encode(min_bal * flt),
            GearRollProfile::NormalChest => {
                // Normal chests skew balance toward the lower half below 100%.
                let bal_u1 = f64::from(((seed >> 44) & 0xFFFF) as u32) / 65535.0;
                let bal_u2 = f64::from(((seed >> 6) & 0xFFFF) as u32) / 65535.0;
                let skew = 0.55 + 0.35 * bal_u1.min(bal_u2);
                let bal_raw = (min_bal + (max_bal - min_bal) * 0.5) * skew;
                GearUnits::RatioToPoints.encode(bal_raw).min(90)
            }
        }
        .clamp(1, 100);

        let min_crit = tier
            .get("min_critical_ratio")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let critical_ratio = if min_crit > 0.0 {
            GearUnits::RatioToPoints.encode(min_crit * flt).max(1)
        } else {
            0
        };

        let sub_stats = roll_gear_substats(
            self,
            "Weapon",
            "weapon_random_property",
            "weapon_random_property_group_info",
            "weapon_random_value",
            "weapon_random_group_info",
            tier,
            level,
            seed,
            profile,
        );
        Some(ScaledGearTemplate {
            level,
            main_stats: serde_json::json!({
                "attack": attack,
                "damage_balance": damage_balance,
                "critical_ratio": critical_ratio,
                "strength_level": 0,
                "strength_exp": 0,
                "property_index": 0,
                "inscription1": 0,
                "durability": 100
            }),
            sub_stats: Value::Array(sub_stats),
        })
    }

    pub fn scaled_armor_template(
        &self,
        armor_id: u32,
        requested_level: u32,
        seed: u64,
    ) -> Option<ScaledGearTemplate> {
        self.scaled_armor_template_with_profile(
            armor_id,
            requested_level,
            seed,
            GearRollProfile::StaminaFarm,
        )
    }

    pub fn scaled_armor_template_with_profile(
        &self,
        armor_id: u32,
        requested_level: u32,
        seed: u64,
        profile: GearRollProfile,
    ) -> Option<ScaledGearTemplate> {
        let armor = self.armor_row(armor_id)?;
        let prop_id = u32_field(armor, "armor_property_i_d")?;
        if prop_id == 9_999_999 {
            return None;
        }
        let prop_row = self.row("Armor", "armor_property", prop_id)?;
        let entries = prop_row
            .get("armor_property_group_info")
            .and_then(Value::as_array)?;
        if entries.is_empty() {
            return None;
        }
        let min_bound = entries
            .iter()
            .filter_map(|e| u32_field(e, "min_level"))
            .min()
            .unwrap_or(1);
        let max_bound = entries
            .iter()
            .filter_map(|e| u32_field(e, "max_level"))
            .max()
            .unwrap_or(100)
            .max(min_bound);
        let level = requested_level.clamp(min_bound, max_bound);
        let tier = entries
            .iter()
            .find(|entry| {
                let min_lv = u32_field(entry, "min_level").unwrap_or(1);
                let max_lv = u32_field(entry, "max_level").unwrap_or(u32::MAX);
                (min_lv..=max_lv).contains(&level)
            })
            .or_else(|| entries.last())?;

        let tier_min = u32_field(tier, "min_level").unwrap_or(level);
        let tier_max = u32_field(tier, "max_level")
            .unwrap_or(tier_min)
            .max(tier_min);
        let t = if tier_max > tier_min {
            f64::from(level - tier_min) / f64::from(tier_max - tier_min)
        } else {
            0.0
        };
        let min_flt = tier
            .get("min_float_value")
            .and_then(Value::as_f64)
            .unwrap_or(0.85);
        let max_flt = tier
            .get("max_float_value")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .max(min_flt);
        let flt_unit = {
            let u1 = f64::from(((seed >> 12) & 0xFFFF) as u32) / 65535.0;
            match profile {
                GearRollProfile::StaminaFarm => u1,
                GearRollProfile::NormalChest => {
                    let u2 = f64::from(((seed >> 28) & 0xFFFF) as u32) / 65535.0;
                    u1.min(u2)
                }
            }
        };
        let flt = min_flt + (max_flt - min_flt) * flt_unit;

        let (main_property_type, column, units) =
            pick_module_main_stat(armor_id, reward_entropy(seed, 1));
        let bound = |side: &str| tier.get(format!("{side}_{column}")).and_then(Value::as_f64);
        let low = bound("min").unwrap_or(0.0);
        let high = bound("max").unwrap_or(low).max(low);
        let main_property_val = units.encode((low + (high - low) * t) * flt).max(1);

        let sub_stats = roll_gear_substats(
            self,
            "Armor",
            "armor_random_property",
            "armor_random_property_group_info",
            "armor_random_value",
            "armor_random_value_group_info",
            tier,
            level,
            seed,
            profile,
        );
        Some(ScaledGearTemplate {
            level,
            main_stats: serde_json::json!({
                "main_property_type": main_property_type,
                "main_property_val": main_property_val,
                "strength_level": 0,
                "strength_exp": 0,
                "property_index": 0
            }),
            sub_stats: Value::Array(sub_stats),
        })
    }

    pub fn weapon_family_key(weapon_id: u32) -> (u32, u32) {
        let tail = weapon_id % 100;
        (weapon_id / 1000, if tail == 0 { 1 } else { tail })
    }

    pub fn armor_family_key(armor_id: u32) -> (u32, u32) {
        (armor_id / 10000, armor_id % 1000)
    }

    /// The weapon and armor kinds a player has ever had. Chests and monsters drop only these.
    /// Weapons that first come from a banner are no exception: `string_gacha[4000]` says its
    /// limited weapons drop in the world once obtained, and `reward_item_pool` 1010101 lists
    /// them with `need_items` of their own kind.
    fn unlocked_gear_families(
        &self,
        unlocked_ids: &std::collections::BTreeSet<u32>,
    ) -> (GearFamilies, GearFamilies) {
        let weapons = unlocked_ids
            .iter()
            .copied()
            .filter(|&id| id >= 1_100_000 && self.weapon_row(id).is_some())
            .map(Self::weapon_family_key)
            .collect();
        let armors = unlocked_ids
            .iter()
            .copied()
            .filter(|&id| self.armor_row(id).is_some())
            .map(Self::armor_family_key)
            .collect();
        (weapons, armors)
    }

    pub fn world_level_quality_range(world_level_wire: u32) -> (u32, u32) {
        match world_level_wire {
            0..=1 => (0, 1),
            2 => (1, 2),
            3..=4 => (2, 3),
            _ => (3, 4),
        }
    }

    /// Returns quality weights `[Gray(0), Green(1), Blue(2), Purple(3), Gold(4)]`
    /// strictly bounded by current World Level (`0`-weight tiers stay `0`):
    /// - WL 1 (`wire 0..=1`): 65% Gray, 35% Green
    /// - WL 2 (`wire 2`): 40% Gray, 45% Green, 15% Blue
    /// - WL 3 (`wire 3`): 25% Gray, 40% Green, 28% Blue, 7% Purple
    /// - WL 4 (`wire 4`): 15% Gray, 35% Green, 35% Blue, 14% Purple, 1% Gold
    /// - WL 5 (`wire 5`): 10% Gray, 30% Green, 38% Blue, 19% Purple, 3% Gold
    ///
    /// The first-open modifiers (`+30%` / `+15%`) scale non-zero upper tiers.
    pub fn world_chest_quality_weights(
        world_level_wire: u32,
        mods: ChestLootModifiers,
    ) -> [u32; 5] {
        let base: [u32; 5] = match world_level_wire {
            0..=1 => [6_500, 3_500, 0, 0, 0],
            2 => [4_000, 4_500, 1_500, 0, 0],
            3 => [2_500, 4_000, 2_800, 700, 0],
            4 => [1_500, 3_500, 3_500, 1_400, 100],
            _ => [1_000, 3_000, 3_800, 1_900, 300],
        };
        // [SUY ĐOÁN — trải nghiệm dev về game gốc]
        let first_acct = if mods.account_first_open { 1.30 } else { 1.0 };
        let first_daily = if mods.daily_first_open { 1.15 } else { 1.0 };
        let mult = first_acct * first_daily;
        let mut out = base;
        for q in 1..5 {
            if base[q] > 0 {
                let tier_scale = match q {
                    1 => 1.0 + (mult - 1.0) * 0.4,
                    2 => 1.0 + (mult - 1.0) * 0.8,
                    _ => mult,
                };
                out[q] = (f64::from(base[q]) * tier_scale).round() as u32;
            }
        }
        out
    }

    /// Share of items and gold a chest still gives after `opens` chests that day.
    ///
    /// The fatigue pool is 140%: the first 40 chests are free, then each one costs the configured
    /// ratio down to the configured lower limit.
    pub fn chest_yield(&self, opens: u32) -> f64 {
        const POOL: f64 = 1.40;
        let setting = |key, default| {
            self.global_config_str(key)
                .and_then(|text| text.trim().parse::<f64>().ok())
                .filter(|value| (0.0..=1.0).contains(value))
                .unwrap_or(default)
        };
        let ratio = setting("TreasureDrop_Decay_Ratio", 0.01);
        let floor = setting("TreasureDrop_Decay_LowerLimit", 0.1);
        (POOL - ratio * f64::from(opens)).clamp(floor, 1.0)
    }

    fn pick_weighted_quality(weights: [u32; 5], roll: u64) -> u32 {
        let sum: u64 = weights.iter().map(|&w| u64::from(w)).sum();
        if sum == 0 {
            return 0;
        }
        let mut needle = roll % sum;
        for (q, &w) in weights.iter().enumerate() {
            let wu = u64::from(w);
            if needle < wu {
                return q as u32;
            }
            needle -= wu;
        }
        0
    }

    /// The `Reward.world_level_pool` table of the chests of a world.
    ///
    /// Source: `Reward` (game data) holds one table a world, with a row for each world level. Nothing in
    /// the data says which table belongs to which chest; the ids carry it: `10` + world + `2010`, as the
    /// opening test (`1502010`) has its own. The data has no table for world 6 and the other events, so
    /// they use `1522010`, which lists the most kinds of armor. The project owner decided on 02/01/2027
    /// that the chests follow these tables.
    fn world_chest_pool(&self, scene_id: u32, world_level_wire: u32) -> Option<&Value> {
        let table = match scene_id {
            1..=5 => 1_002_010 + scene_id * 10_000,
            1001 => 1_512_010,
            _ => 1_522_010,
        };
        let levels = self.row("Reward", "world_level_pool", table)?["world_level_pool_group"]
            .as_array()?
            .iter();
        let pool = levels
            .filter(|row| u32_field(row, "world_level").unwrap_or(0) <= world_level_wire)
            .max_by_key(|row| u32_field(row, "world_level").unwrap_or(0))?;
        self.row("Reward", "reward_pool", u32_field(pool, "pool_i_d")?)
    }

    /// What a common chest of the world holds.
    ///
    /// Source: the chest's table, see [`Self::world_chest_pool`]: one pool of gold, one of energy drinks,
    /// two of armor, one of weapons and three of materials. A weapon with `need_items` drops only for a
    /// player who has had one of them (`unlocked_ids`).
    ///
    /// The data has no odds. By the project owner's decision (02/01/2027) a chest holds one armor, two
    /// armors, one weapon, one of each, or all three, at random. Local rules: the five are equally likely,
    /// the world level picks the quality ([`Self::world_chest_quality_weights`]) and the size of the
    /// energy drink, and the three pools of materials fill as often as before.
    #[expect(clippy::too_many_arguments)]
    pub fn world_chest_loot(
        &self,
        scene_id: u32,
        box_index: u32,
        box_id: u32,
        player_level: u32,
        world_level_wire: u32,
        seed: u64,
        unlocked_ids: &std::collections::BTreeSet<u32>,
        mods: ChestLootModifiers,
    ) -> Vec<(u32, u32)> {
        /// Pieces of armor and weapons.
        const GEAR: [(usize, usize); 5] = [(1, 0), (2, 0), (0, 1), (1, 1), (2, 1)];

        let mix = reward_entropy(
            seed ^ (u64::from(scene_id) << 32) ^ (u64::from(box_index) << 16) ^ u64::from(box_id),
            0,
        );
        let mut rolls = (1..).map(|salt| reward_entropy(mix, salt));
        let mut roll = || rolls.next().unwrap_or_default();

        let Some(links) = self
            .world_chest_pool(scene_id, world_level_wire)
            .and_then(|pool| pool["reward_pool_group"].as_array())
        else {
            return Vec::new();
        };
        let (mut gold, mut drinks) = (Vec::new(), Vec::new());
        let (mut armor, mut weapons, mut materials) = (Vec::new(), Vec::new(), Vec::new());
        for link in links {
            let mut specs = Vec::new();
            if u32_field(link, "reward_pool_group_i_d")
                .and_then(|id| self.extend_reward_specs(id, player_level, &mut specs))
                .is_none()
            {
                return Vec::new();
            }
            specs.retain(|spec| {
                spec.need_items.is_empty()
                    || spec.need_items.iter().any(|id| unlocked_ids.contains(id))
            });
            match specs.first().and_then(|spec| self.item_tag(spec.item_id)) {
                Some(2) => {
                    specs.retain(|spec| self.is_valid_drop_weapon(spec.item_id));
                    weapons.push(specs);
                }
                Some(3) => {
                    specs.retain(|spec| self.is_valid_drop_armor(spec.item_id));
                    armor.push(specs);
                }
                Some(19) => drinks.push(specs),
                Some(_) if specs[0].item_id == 101 => gold.push(specs),
                Some(_) => materials.push(specs),
                None => {}
            }
        }

        let drink = match world_level_wire {
            0..=2 => 190,
            3..=4 => 191,
            _ => 192,
        };
        for pool in &mut drinks {
            if pool.iter().any(|spec| spec.item_id == drink) {
                pool.retain(|spec| spec.item_id == drink);
            }
        }
        let (armors, arms) = GEAR[(roll() % GEAR.len() as u64) as usize];
        armor.truncate(armors);
        weapons.truncate(arms);
        let weights = Self::world_chest_quality_weights(world_level_wire, mods);
        for pool in armor.iter_mut().chain(&mut weapons) {
            let quality = Self::pick_weighted_quality(weights, roll());
            let of = |spec: &RewardItemSpec| self.item_quality(spec.item_id).unwrap_or(0);
            if pool.iter().any(|spec| of(spec) == quality) {
                pool.retain(|spec| of(spec) == quality);
            }
        }
        // None 45%, one 35%, two 15%, three 5%.
        materials.truncate(match roll() % 100 {
            0..45 => 0,
            45..80 => 1,
            80..95 => 2,
            _ => 3,
        });

        let share = self.chest_yield(mods.daily_opens_so_far);
        let mut loot: Vec<(u32, u32)> = Vec::new();
        for pool in armor
            .iter()
            .chain(&weapons)
            .chain(&materials)
            .chain(&drinks)
        {
            let (pick, amount, kept) = (roll(), roll(), roll());
            if pool.is_empty() || (kept % 10_000) as f64 / 10_000.0 >= share {
                continue;
            }
            let spec = &pool[(pick % pool.len() as u64) as usize];
            let count = spec.amount(amount);
            // Two equal pieces of armor stay apart: each one rolls its own stats.
            let gear = matches!(self.item_tag(spec.item_id), Some(2 | 3));
            match loot.iter_mut().find(|(id, _)| !gear && *id == spec.item_id) {
                Some((_, sum)) => *sum += count,
                None => loot.push((spec.item_id, count)),
            }
        }
        for pool in gold.iter().filter(|pool| !pool.is_empty()) {
            let spec = &pool[(roll() % pool.len() as u64) as usize];
            let count = f64::from(spec.amount(roll())) * share;
            loot.push((spec.item_id, (count.round() as u32).max(1)));
        }
        loot
    }

    /// Result of an overworld monster beam drop (`1851`): `quality` (beam color) is strictly
    /// decoupled from `quantity` (always `1` per drop).
    pub fn roll_overworld_monster_drop_gear(
        &self,
        world_level_wire: u32,
        seed: u64,
        unlocked_ids: &std::collections::BTreeSet<u32>,
    ) -> Option<OverworldBeamDrop> {
        let mut mix = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix = (mix ^ (mix >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mix = (mix ^ (mix >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mix ^= mix >> 31;

        let weights =
            Self::world_chest_quality_weights(world_level_wire, ChestLootModifiers::default());
        let rolled_q = Self::pick_weighted_quality(weights, mix.rotate_right(11));
        if let Some(drop) =
            self.roll_overworld_monster_drop_gear_with_quality(rolled_q, seed, unlocked_ids)
        {
            return Some(drop);
        }
        let max_q = weights.iter().rposition(|&w| w > 0).unwrap_or(0) as u32;
        let pool: Vec<u32> = self
            .rows("Weapon", "weapon")
            .iter()
            .filter_map(|r| u32_field(r, "i_d"))
            .filter(|&id| {
                self.is_valid_drop_weapon(id) && self.item_quality(id).unwrap_or(0) <= max_q
            })
            .chain(
                self.rows("Armor", "armor")
                    .iter()
                    .filter_map(|r| u32_field(r, "i_d"))
                    .filter(|&id| {
                        self.is_valid_drop_armor(id) && self.item_quality(id).unwrap_or(0) <= max_q
                    }),
            )
            .collect();
        if pool.is_empty() {
            return None;
        }
        let item_id = pool[usize::try_from(mix % (pool.len() as u64)).unwrap_or(0)];
        Some(OverworldBeamDrop {
            item_id,
            quality: self.item_quality(item_id).unwrap_or(0),
            quantity: 1,
        })
    }

    /// Deterministically rolls 1 overworld monster drop gear item at `target_quality` (`0..=4`)
    /// with `quantity = 1`.
    pub fn roll_overworld_monster_drop_gear_with_quality(
        &self,
        target_quality: u32,
        seed: u64,
        unlocked_ids: &std::collections::BTreeSet<u32>,
    ) -> Option<OverworldBeamDrop> {
        let mut mix = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix = (mix ^ (mix >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mix = (mix ^ (mix >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mix ^= mix >> 31;

        let (unlocked_weapon_fams, unlocked_armor_fams) = self.unlocked_gear_families(unlocked_ids);

        let target_q = target_quality.clamp(0, 4);
        let mut pool: Vec<u32> = self
            .rows("Weapon", "weapon")
            .iter()
            .filter_map(|r| u32_field(r, "i_d"))
            .filter(|&id| {
                self.is_valid_drop_weapon(id)
                    && self.item_quality(id).unwrap_or(0) == target_q
                    && (unlocked_weapon_fams.is_empty()
                        || unlocked_weapon_fams.contains(&Self::weapon_family_key(id)))
            })
            .chain(
                self.rows("Armor", "armor")
                    .iter()
                    .filter_map(|r| u32_field(r, "i_d"))
                    .filter(|&id| {
                        self.is_valid_drop_armor(id)
                            && self.item_quality(id).unwrap_or(0) == target_q
                            && (unlocked_armor_fams.is_empty()
                                || unlocked_armor_fams.contains(&Self::armor_family_key(id)))
                    }),
            )
            .collect();
        if pool.is_empty() {
            pool = self
                .rows("Weapon", "weapon")
                .iter()
                .filter_map(|r| u32_field(r, "i_d"))
                .filter(|&id| {
                    self.is_valid_drop_weapon(id) && self.item_quality(id).unwrap_or(0) == target_q
                })
                .chain(
                    self.rows("Armor", "armor")
                        .iter()
                        .filter_map(|r| u32_field(r, "i_d"))
                        .filter(|&id| {
                            self.is_valid_drop_armor(id)
                                && self.item_quality(id).unwrap_or(0) == target_q
                        }),
                )
                .collect();
        }
        if pool.is_empty() {
            return None;
        }
        let item_id = pool[usize::try_from(mix % (pool.len() as u64)).unwrap_or(0)];
        Some(OverworldBeamDrop {
            item_id,
            quality: self.item_quality(item_id).unwrap_or(0),
            quantity: 1,
        })
    }

    pub fn manual_show_reward_items(&self, show_reward_id: u32) -> Option<Vec<(u32, u32)>> {
        let row = self.row("Manual", "manual_show_reward", show_reward_id)?;
        let entries = row.get("manual_reward_items")?.as_array()?;
        Some(
            entries
                .iter()
                .filter_map(|entry| {
                    let item_id = u32_field(entry, "item_i_d").filter(|&id| id != 0)?;
                    let has_need_items = entry
                        .get("need_items")
                        .and_then(Value::as_array)
                        .is_some_and(|arr| !arr.is_empty());
                    if has_need_items {
                        return None;
                    }
                    let count = u32_field(entry, "show_num").unwrap_or(1).max(1);
                    Some((item_id, count))
                })
                .collect(),
        )
    }

    /// `[LOCAL RULE — dungeon chest policy independent of L-01 world chests]`
    /// Rolls dungeon exploration / post-clear chest loot (one gear piece bounded by current WL
    /// plus dungeon Gold `101`) without touching `NormalChest` weights, modifiers,
    /// daily open counters, or entertainment toys (`0..=3`).
    pub fn dungeon_side_chest_loot_v1(
        &self,
        dungeon_id: u32,
        box_id: u32,
        reward_type: u32,
        world_level_wire: u32,
        seed: u64,
        unlocked_ids: &std::collections::BTreeSet<u32>,
    ) -> (Vec<(u32, u32)>, u32) {
        let monster_lv = self
            .dungeon_row(dungeon_id)
            .and_then(|r| u32_field(r, "monster_lv"))
            .unwrap_or_else(|| {
                let (min_lv, max_lv) = self.world_level_gear_range(world_level_wire);
                ((min_lv + max_lv) / 2).max(1)
            })
            .max(1);
        let mut mix = seed ^ (u64::from(dungeon_id) << 32) ^ u64::from(box_id);
        mix = mix.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix = (mix ^ (mix >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mix = (mix ^ (mix >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mix ^= mix >> 31;

        let weights: [u32; 5] = match world_level_wire {
            0..=1 => [5_500, 4_500, 0, 0, 0],
            2 => [3_500, 4_500, 2_000, 0, 0],
            3 => [2_000, 4_000, 3_000, 1_000, 0],
            4 => [1_000, 3_000, 3_800, 1_900, 300],
            _ => [500, 2_500, 4_000, 2_400, 600],
        };
        let rolled_q = Self::pick_weighted_quality(weights, mix.rotate_right(13));
        let max_q = weights.iter().rposition(|&w| w > 0).unwrap_or(0) as u32;

        let (unlocked_weapon_fams, unlocked_armor_fams) = self.unlocked_gear_families(unlocked_ids);

        let collect_gear = |target_q: Option<u32>, only_unlocked: bool| -> Vec<u32> {
            self.rows("Weapon", "weapon")
                .iter()
                .filter_map(|r| u32_field(r, "i_d"))
                .filter(|&id| {
                    self.is_valid_drop_weapon(id)
                        && (!only_unlocked
                            || unlocked_weapon_fams.contains(&Self::weapon_family_key(id)))
                        && match target_q {
                            Some(q) => self.item_quality(id).unwrap_or(0) == q,
                            None => self.item_quality(id).unwrap_or(0) <= max_q,
                        }
                })
                .chain(
                    self.rows("Armor", "armor")
                        .iter()
                        .filter_map(|r| u32_field(r, "i_d"))
                        .filter(|&id| {
                            self.is_valid_drop_armor(id)
                                && (!only_unlocked
                                    || unlocked_armor_fams.contains(&Self::armor_family_key(id)))
                                && match target_q {
                                    Some(q) => self.item_quality(id).unwrap_or(0) == q,
                                    None => self.item_quality(id).unwrap_or(0) <= max_q,
                                }
                        }),
                )
                .collect()
        };

        let mut gear_pool = if !unlocked_weapon_fams.is_empty() || !unlocked_armor_fams.is_empty() {
            let exact = collect_gear(Some(rolled_q), true);
            if !exact.is_empty() {
                exact
            } else {
                collect_gear(None, true)
            }
        } else {
            Vec::new()
        };
        if gear_pool.is_empty() {
            let exact = collect_gear(Some(rolled_q), false);
            gear_pool = if !exact.is_empty() {
                exact
            } else {
                collect_gear(None, false)
            };
        }

        let mut loot = Vec::new();
        if !gear_pool.is_empty() {
            let idx = usize::try_from(mix % (gear_pool.len() as u64)).unwrap_or(0);
            loot.push((gear_pool[idx], 1));
        }
        if self.item_row(101).is_some() {
            let base = if matches!(reward_type, 2 | 3) {
                150 + monster_lv.min(100) * 5
            } else {
                80 + monster_lv.min(100) * 3
            };
            let variance = u32::try_from((mix >> 20) % 51).unwrap_or(0);
            loot.push((101, base + variance));
        }
        (loot, monster_lv)
    }

    pub fn dungeon_clear_chest_loot(
        &self,
        dungeon_id: u32,
        box_id: u32,
        world_level_wire: u32,
        player_level: u32,
        seed: u64,
    ) -> (Vec<(u32, u32)>, u32) {
        self.dungeon_clear_chest_loot_for_unlocked(
            dungeon_id,
            box_id,
            world_level_wire,
            player_level,
            seed,
            &std::collections::BTreeSet::new(),
        )
    }

    pub fn dungeon_clear_chest_loot_for_unlocked(
        &self,
        dungeon_id: u32,
        box_id: u32,
        world_level_wire: u32,
        player_level: u32,
        seed: u64,
        unlocked_ids: &std::collections::BTreeSet<u32>,
    ) -> (Vec<(u32, u32)>, u32) {
        let monster_lv = self
            .dungeon_row(dungeon_id)
            .and_then(|r| u32_field(r, "monster_lv"))
            .unwrap_or(1)
            .max(1);
        let reward_type = self
            .treasure_box_row(box_id)
            .and_then(|r| u32_field(r, "new_treasure_box_reward_type"))
            .unwrap_or(0);
        if let Some(rid) = self.treasure_box_explicit_pool(box_id)
            && let Some(items) = self.reward_items(rid, player_level)
            && !items.is_empty()
        {
            return (items, monster_lv);
        }
        self.dungeon_side_chest_loot_v1(
            dungeon_id,
            box_id,
            reward_type,
            world_level_wire,
            seed,
            unlocked_ids,
        )
    }

    pub fn scenic_row(&self, scenic_id: u32) -> Option<&Value> {
        self.row("Scenic", "scenic", scenic_id)
    }

    pub fn exploration_scene_ids(&self) -> Vec<u32> {
        let mut ids = Vec::new();
        for row in self.rows("Scene", "scene") {
            let Some(scene_id) = u32_field(row, "i_d") else {
                continue;
            };
            let Some(progress_id) = u32_field(row, "progress_i_d") else {
                continue;
            };
            let Some(prog_row) = self.row("Scene", "scene_progress", progress_id) else {
                continue;
            };
            let total: u32 = array_field(prog_row, "scene_progress_info")
                .filter_map(|e| u32_field(e, "total"))
                .sum();
            if total > 0 && !ids.contains(&scene_id) {
                ids.push(scene_id);
            }
        }
        ids
    }

    pub fn scene_exploration_schema(&self, scene_id: u32) -> Option<SceneExplorationSchema> {
        let scene_row = self.row("Scene", "scene", scene_id)?;
        let progress_id = u32_field(scene_row, "progress_i_d")?;
        let prog_row = self.row("Scene", "scene_progress", progress_id)?;
        let catalog_total: u32 = array_field(prog_row, "scene_progress_info")
            .filter_map(|e| u32_field(e, "total"))
            .sum();
        if catalog_total == 0 {
            return None;
        }
        let mut areas = Vec::new();
        if let Some(area_row) = self.row("Area", "area_data", scene_id) {
            for entry in array_field(area_row, "area_data_group") {
                if let Some(aid) = u32_field(entry, "area_i_d")
                    && !areas.contains(&aid)
                {
                    areas.push(aid);
                }
            }
        }
        let mut scenics = std::collections::BTreeSet::new();
        let mut riddles = std::collections::BTreeSet::new();
        let mut challenges = std::collections::BTreeSet::new();
        for rel in self.scene_area_relations(scene_id) {
            if let Some(id) = u32_field(rel, "scenic_i_d") {
                scenics.insert(id);
            }
            if let Some(id) = u32_field(rel, "riddle_i_d") {
                riddles.insert(id);
            }
            if let Some(id) = u32_field(rel, "challenge_i_d") {
                challenges.insert(id);
            }
        }
        for row in self.rows("Challenge", "challenge") {
            if u32_field(row, "scene_i_d") == Some(scene_id)
                && let Some(id) = u32_field(row, "i_d")
            {
                challenges.insert(id);
            }
        }
        Some(SceneExplorationSchema {
            scene_id,
            areas,
            scenics: scenics.into_iter().collect(),
            challenges: challenges.into_iter().collect(),
            riddles: riddles.into_iter().collect(),
            collections: self.scene_collection_items(scene_id),
            catalog_total,
        })
    }
}

pub fn reward_entropy(seed: u64, index: usize) -> u64 {
    let mut x = seed.wrapping_add((index as u64).wrapping_mul(0x9E3779B97F4A7C15));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

fn parse_reward_pairs(value: Option<&Value>) -> Vec<(u32, u32)> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let id = u32_field(e, "item_i_d")?;
            let count = u32_field(e, "item_num")
                .or_else(|| u32_field(e, "item_count"))
                .unwrap_or(1)
                .max(1);
            Some((id, count))
        })
        .collect()
}

pub(crate) fn u32_field(value: &Value, key: &str) -> Option<u32> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let season_year = y - era * 400;
    let month_index = month + if month > 2 { -3 } else { 9 };
    era * 146_097 + season_year * 365 + season_year / 4 - season_year / 100
        + (153 * month_index + 2) / 5
        + day
        - 1
        - 719_468
}

fn cn_ymd_hms(unix_secs: i64) -> (i64, i64, i64, i64, i64, i64) {
    let cn_secs = unix_secs.saturating_add(28_800);
    let days = cn_secs.div_euclid(86_400);
    let rem = cn_secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    (y, m, d, hour, minute, second)
}

/// Returns the fixed CN (UTC+8) calendar-month window `[YYYY-MM-01 00:00:00, YYYY-MM-<last> 23:59:59]`
/// containing `client_seconds` for rolling BattlePass visibility after shipped seasons close.
pub fn rolling_cn_month_window(client_seconds: i64) -> (i64, i64) {
    let (year, month, _, _, _, _) = cn_ymd_hms(client_seconds);
    let last_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 30,
    };
    let open = days_from_civil(year, month, 1) * 86_400 - 28_800;
    let close = (days_from_civil(year, month, last_day) + 1) * 86_400 - 1 - 28_800;
    (open, close)
}

/// 2028-12-31 23:59:59 UTC+8, the same for everything the owner reopened.
const REOPENED_UNTIL: i64 = 1_861_891_199;

/// Activities the owner reopened (28/12/2026) after the game ended, with a new opening time if they need
/// one. They belong to the anniversary shop 20100 (`Shop.info`, closed 2026-04-12), the only place that
/// sells its two outfits:
/// - 260326022, the shop itself. The game checks the date of a shop on its own, so players also need the
///   mod that reopens it; the server only stops saying it is closed.
/// - 260326130, one named monster a day for 10 anniversary coins (item 134).
/// - 260326100, ten sign-in days with 50 coins in all. It counts login days since its opening, so the old
///   date would hand a long-time player all ten days at once.
const REOPENED: [(u32, Option<i64>); 3] = [
    (260_326_022, None),
    (260_326_130, None),
    (260_326_100, Some(1_798_405_200)), // 2026-12-28 05:00 UTC+8
];

/// Opening and closing time of an `Activity.activity` row.
fn activity_times(row: &Value) -> (Option<i64>, Option<i64>) {
    let time = |key: &str| row[key].as_str().and_then(parse_cn_datetime);
    let (start, end) = (time("opening_time"), time("closing_time"));
    match REOPENED
        .iter()
        .find(|(id, _)| u32_field(row, "i_d") == Some(*id))
    {
        Some(&(_, reopened)) => (reopened.or(start), Some(REOPENED_UNTIL)),
        None => (start, end),
    }
}

pub fn parse_cn_datetime(text: &str) -> Option<i64> {
    let (date, time) = text.split_once(' ')?;
    let date: Vec<i64> = date
        .split('-')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let time: Vec<i64> = time
        .split(':')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let ([year, month, day], [hour, minute, second]) = (date.as_slice(), time.as_slice()) else {
        return None;
    };
    if !(1970..=9999).contains(year)
        || !(1..=12).contains(month)
        || !(1..=31).contains(day)
        || !(0..=23).contains(hour)
        || !(0..=59).contains(minute)
        || !(0..=59).contains(second)
    {
        return None;
    }
    let days = days_from_civil(*year, *month, *day);
    let epoch = days * 86400 + hour * 3600 + minute * 60 + second - 28800;
    (format_cn_datetime(epoch) == text).then_some(epoch)
}

pub fn resolve_battle_pass_from_seasons(
    seasons: &[(u32, u32, u32, i64, i64)],
    client_seconds: i64,
    selected_bp_id: Option<u32>,
    rotation_mode: &str,
    anchor_ym: i32,
) -> Option<(u32, u32, u32, i64, i64)> {
    if seasons.is_empty() {
        return None;
    }
    let open_window = |start: i64, end: i64| -> (i64, i64) {
        if (start == 0 && end == 0)
            || (client_seconds >= start && (end == 0 || client_seconds <= end))
        {
            (start, end)
        } else {
            rolling_cn_month_window(client_seconds)
        }
    };
    if rotation_mode.eq_ignore_ascii_case("monthly") {
        let (cur_y, cur_m, _, _, _, _) = cn_ymd_hms(client_seconds);
        let cur_ym_idx = cur_y * 12 + (cur_m - 1);
        let (anchor_y, anchor_m) = if anchor_ym >= 197001 {
            (
                i64::from(anchor_ym / 100),
                i64::from((anchor_ym % 100).clamp(1, 12)),
            )
        } else {
            (2026, 12)
        };
        let anchor_idx = anchor_y * 12 + (anchor_m - 1);
        let base_offset = selected_bp_id
            .and_then(|bp| seasons.iter().position(|&(b, ..)| b == bp))
            .unwrap_or(0) as i64;
        let len = seasons.len() as i64;
        let idx = (cur_ym_idx - anchor_idx + base_offset).rem_euclid(len) as usize;
        let (bp_id, act_id, shop_id, _, _) = seasons[idx];
        let (open, close) = rolling_cn_month_window(client_seconds);
        return Some((act_id, bp_id, shop_id, open, close));
    }
    if let Some(target_bp) = selected_bp_id
        && let Some(&(bp_id, act_id, shop_id, start, end)) =
            seasons.iter().find(|&&(b, ..)| b == target_bp)
    {
        let (open, close) = open_window(start, end);
        return Some((act_id, bp_id, shop_id, open, close));
    }
    let active = seasons
        .iter()
        .filter(|&&(_, _, _, start, end)| {
            (start == 0 && end == 0)
                || (client_seconds >= start && (end == 0 || client_seconds <= end))
        })
        .max_by_key(|&&(bp_id, _, _, _, end)| (end, bp_id))
        .copied();
    let (bp_id, act_id, shop_id, start, end) = active.or_else(|| {
        seasons
            .iter()
            .max_by_key(|&&(bp_id, _, _, _, end)| (end, bp_id))
            .copied()
    })?;
    let (open, close) = open_window(start, end);
    Some((act_id, bp_id, shop_id, open, close))
}

pub fn abyss_active_season_from_rows(rows: &[(u32, String, String)], client_secs: i64) -> u32 {
    let now_cn = format_cn_datetime(client_secs);
    if let Some(active) = rows
        .iter()
        .filter_map(|(sid, start, end)| {
            if *sid == ABYSS_REGULAR_SEASON_ID || start.is_empty() || end.is_empty() {
                return None;
            }
            (start.as_str() <= now_cn.as_str() && now_cn.as_str() <= end.as_str()).then_some(*sid)
        })
        .max()
    {
        return active;
    }
    rows.iter()
        .filter_map(|(sid, _, _)| (*sid != ABYSS_REGULAR_SEASON_ID).then_some(*sid))
        .max()
        .unwrap_or(1)
}

pub fn format_cn_datetime(unix_secs: i64) -> String {
    let (y, m, d, hour, minute, second) = cn_ymd_hms(unix_secs);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}")
}

fn parse_need_items(value: Option<&Value>) -> Vec<(u32, u32)> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = u32_field(entry, "need_item_i_d")?;
            let count = u32_field(entry, "need_item_count")?;
            Some((id, count))
        })
        .collect()
}

fn parse_disassemble_entries(entries: &[Value]) -> Vec<DisassembleDrop> {
    entries
        .iter()
        .filter_map(|entry| {
            let min = u32_field(entry, "item_min_count")
                .or_else(|| u32_field(entry, "item_max_count"))
                .unwrap_or(1)
                .max(1);
            let rate_bps = entry
                .get("item_rate")
                .and_then(Value::as_f64)
                .map_or(10_000, |rate| {
                    (rate.clamp(0.0, 1.0) * 10_000.0).round() as u32
                });
            Some(DisassembleDrop {
                item_id: u32_field(entry, "item_i_d")?,
                min,
                max: u32_field(entry, "item_max_count").unwrap_or(min).max(min),
                rate_bps,
            })
        })
        .collect()
}

#[derive(Clone, Copy)]
enum GearUnits {
    CatalogRaw,
    RatioToPoints,
    RatioToBasisPoints,
}

impl GearUnits {
    fn encode(self, raw: f64) -> u32 {
        let scale = match self {
            Self::CatalogRaw => 1.0,
            Self::RatioToPoints => 100.0,
            Self::RatioToBasisPoints => 10_000.0,
        };
        (raw * scale).round().max(0.0) as u32
    }

    fn for_substat(property: u32) -> Option<Self> {
        match property {
            0 | 2 | 5 => Some(Self::CatalogRaw),
            1 | 3 | 6..=10 | 34..=38 => Some(Self::RatioToBasisPoints),
            4 => Some(Self::RatioToPoints),
            _ => None,
        }
    }
}

/// Main stat of a dropped module: `EPropertyType`, its column in `Armor.armor_property`, encoding.
///
/// The allowed stats follow the 273 modules of the captured original account. There, set modules
/// (`tail` 1-3, 6, 7) always have flat HP on L and never a critical stat on M, while the attack (4)
/// and survival (5) singles stay with their own kind of stat. Critical rate is the rarest one, so
/// it gets half the weight of the others.
fn pick_module_main_stat(armor_id: u32, entropy: u64) -> (i32, &'static str, GearUnits) {
    type Stat = (i32, &'static str, GearUnits, u64);
    const FLAT_HP: Stat = (41, "ext_hp", GearUnits::CatalogRaw, 2);
    const ATTACK: Stat = (3, "attack_percent", GearUnits::RatioToPoints, 2);
    const CRIT_DAMAGE: Stat = (8, "critical_damage_percent", GearUnits::RatioToPoints, 2);
    const CRIT_RATE: Stat = (7, "critical_ratio", GearUnits::RatioToPoints, 1);
    const HP: Stat = (1, "hp_percent", GearUnits::RatioToPoints, 2);
    const DEFENSE: Stat = (6, "defense_percent", GearUnits::RatioToPoints, 2);
    const RECOVER: Stat = (34, "recover_percent", GearUnits::RatioToPoints, 2);

    let slot = (armor_id / 10_000) % 10;
    let pool: &[Stat] = match (slot, armor_id % 1_000) {
        (1, 4) => &[FLAT_HP, ATTACK, CRIT_DAMAGE, CRIT_RATE],
        (1, 5) => &[FLAT_HP, HP, DEFENSE, RECOVER],
        (1, _) => &[FLAT_HP],
        (_, 4) => &[ATTACK, CRIT_DAMAGE, CRIT_RATE],
        (_, 5) => &[HP, DEFENSE, RECOVER],
        (2, _) => &[ATTACK, HP, DEFENSE, RECOVER],
        _ => &[ATTACK, CRIT_DAMAGE, CRIT_RATE, HP, DEFENSE, RECOVER],
    };
    let mut roll = entropy % pool.iter().map(|stat| stat.3).sum::<u64>();
    for &(kind, column, units, weight) in pool {
        if roll < weight {
            return (kind, column, units);
        }
        roll -= weight;
    }
    (FLAT_HP.0, FLAT_HP.1, FLAT_HP.2)
}

/// LocalRules::GearRollV1 (L). Catalog eligibility, tiers and encodings
/// constrain the roll; retail's selection and weighting are unavailable.
#[expect(clippy::too_many_arguments)]
fn roll_gear_substats(
    catalog: &Catalog,
    res_name: &str,
    rand_prop_sheet: &str,
    rand_prop_group_key: &str,
    rand_val_sheet: &str,
    rand_val_group_key: &str,
    tier: &Value,
    level: u32,
    seed: u64,
    profile: GearRollProfile,
) -> Vec<Value> {
    let mut out = Vec::new();
    for (slot_idx, key) in [
        (0_u64, "random_property1_i_d"),
        (1, "random_property2_i_d"),
        (2, "random_property3_i_d"),
    ] {
        let Some(prop_id) = u32_field(tier, key).filter(|&id| id != 0) else {
            continue;
        };
        let Some(prop_row) = catalog.row(res_name, rand_prop_sheet, prop_id) else {
            continue;
        };
        let mut candidates: Vec<(u32, u32)> = array_field(prop_row, rand_prop_group_key)
            .filter_map(|g| {
                let ptype = u32_field(g, "new_property_type").unwrap_or(0);
                let val_id = u32_field(g, "random_value_i_d")?;
                Some((ptype, val_id))
            })
            .collect();
        if candidates.is_empty() {
            continue;
        }
        if profile == GearRollProfile::NormalChest {
            for sheet_row in catalog.rows(res_name, rand_prop_sheet) {
                for g in array_field(sheet_row, rand_prop_group_key) {
                    if let (Some(ptype), Some(val_id)) = (
                        u32_field(g, "new_property_type"),
                        u32_field(g, "random_value_i_d"),
                    ) && !candidates.contains(&(ptype, val_id))
                    {
                        candidates.push((ptype, val_id));
                    }
                }
            }
        }
        let sub_seed = seed.wrapping_add(slot_idx.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (ptype, val_id) = match profile {
            GearRollProfile::StaminaFarm => {
                candidates[usize::try_from(sub_seed % (candidates.len() as u64)).unwrap_or(0)]
            }
            GearRollProfile::NormalChest => {
                // Weight defensive/flat junk substats (`0, 1, 2, 5, 6, 34`) ~2.2x over offensive (`3, 7, 8`).
                let weights: Vec<u64> = candidates
                    .iter()
                    .map(|&(p, _)| if matches!(p, 3 | 7 | 8) { 10 } else { 22 })
                    .collect();
                let sum: u64 = weights.iter().sum();
                let mut needle = sub_seed % sum.max(1);
                let mut chosen = candidates[0];
                for (pair, w) in candidates.iter().zip(weights) {
                    if needle < w {
                        chosen = *pair;
                        break;
                    }
                    needle -= w;
                }
                chosen
            }
        };
        let Some(val_row) = catalog.row(res_name, rand_val_sheet, val_id) else {
            continue;
        };
        let matched = array_field(val_row, rand_val_group_key)
            .find(|g| {
                let min_lv = g.get("min_level").and_then(Value::as_f64).unwrap_or(1.0);
                let max_lv = g.get("max_level").and_then(Value::as_f64).unwrap_or(999.0);
                let lv = f64::from(level);
                lv >= min_lv && lv <= max_lv
            })
            .or_else(|| array_field(val_row, rand_val_group_key).next());
        let Some(entry) = matched else {
            continue;
        };
        let min_v = entry.get("min").and_then(Value::as_f64).unwrap_or(0.0);
        let max_v = entry
            .get("max")
            .and_then(Value::as_f64)
            .unwrap_or(min_v)
            .max(min_v);
        let ratio = f64::from(((sub_seed >> 20) & 0xFFFF) as u32) / 65535.0;
        let raw_v = min_v + (max_v - min_v) * ratio;
        let Some(units) = GearUnits::for_substat(ptype) else {
            continue;
        };
        let val = units.encode(raw_v).max(1);
        out.push(serde_json::json!({
            "property_type": ptype,
            "value": val,
        }));
    }
    out
}

#[cfg(test)]
mod turntable_tests {
    use super::*;

    #[test]
    fn module_main_stats_follow_the_original_account() {
        let kinds = |armor_id: u32| {
            let mut seen = std::collections::BTreeMap::<i32, u32>::new();
            for seed in 0..12_000 {
                let (kind, _, _) = pick_module_main_stat(armor_id, reward_entropy(seed, 1));
                *seen.entry(kind).or_default() += 1;
            }
            seen
        };
        let types = |armor_id| kinds(armor_id).into_keys().collect::<Vec<_>>();
        for set in [2_115_001, 2_115_007] {
            assert_eq!(types(set), [41]);
            assert_eq!(types(set + 10_000), [1, 3, 6, 34]);
            assert_eq!(types(set + 20_000), [1, 3, 6, 7, 8, 34]);
        }
        assert_eq!(types(2_115_004), [3, 7, 8, 41]);
        assert_eq!(types(2_115_005), [1, 6, 34, 41]);
        for slot in [10_000, 20_000] {
            assert_eq!(types(2_115_004 + slot), [3, 7, 8]);
            assert_eq!(types(2_115_005 + slot), [1, 6, 34]);
        }
        let right = kinds(2_135_001);
        assert!(right[&7] * 10 < right[&3] * 6);
    }

    #[test]
    #[ignore = "requires pinned CN catalog"]
    fn pinned_turntable_latest_per_pool_until_2028() {
        let root = std::env::var_os("LH_TEST_CN_CATALOG").unwrap();
        let catalog = Catalog::load_cn_nov25(std::path::Path::new(&root)).unwrap();
        let close = parse_cn_datetime("2028-12-31 23:59:59").unwrap();
        for now in [parse_cn_datetime("2026-12-14 12:00:00").unwrap(), close] {
            let active = catalog.active_turntable_activities(now);
            assert_eq!(active.len(), 28);
            assert_eq!(
                active.iter().map(|x| x.1).collect::<Vec<_>>(),
                (7001..=7014).chain(7016..=7029).collect::<Vec<_>>()
            );
            assert_eq!(active[0].0, 260212013);
            for (id, cfg, start, end) in active {
                assert!(start <= now);
                assert_eq!(end, close);
                let rule = catalog.turntable_rule(id).unwrap();
                assert_eq!(rule.config_id, cfg);
                let special = rule.slots.iter().filter(|s| s.is_special).count();
                assert!(matches!(special, 3 | 5));
            }
        }
        assert!(catalog.active_turntable_activities(close + 1).is_empty());
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_life_level_costs_come_from_the_level_being_left() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        let gold = [
            1_000, 2_000, 3_000, 5_000, 8_000, 10_000, 15_000, 20_000, 30_000,
        ];
        for life_type in 1..=5 {
            for (level, gold) in (1..).zip(gold) {
                let proficiency = if (life_type, level) == (4, 2) {
                    8_000
                } else {
                    10_000
                };
                assert_eq!(
                    catalog.life_level_up_cost(life_type, level),
                    Some((proficiency, 101, gold)),
                    "type {life_type} level {level}"
                );
            }
            assert_eq!(catalog.life_level_up_cost(life_type, 10), None);
        }
        // Gathering has a single level.
        assert_eq!(catalog.life_level_up_cost(6, 1), None);
    }

    #[test]
    fn dismantle_rolls_follow_rate_and_range() {
        let entries = serde_json::json!([
            {"item_i_d": 1, "item_min_count": 1, "item_max_count": 4, "item_rate": 1.0},
            {"item_i_d": 2, "item_min_count": 1, "item_max_count": 1, "item_rate": 0.25},
            {"item_i_d": 3, "item_min_count": 3}
        ]);
        let drops = parse_disassemble_entries(entries.as_array().unwrap());
        let rolls = |drop: DisassembleDrop| -> Vec<u32> {
            (0..40_000)
                .filter_map(|i| drop.roll(reward_entropy(7, i)))
                .collect()
        };
        let ranged = rolls(drops[0]);
        assert_eq!(ranged.len(), 40_000);
        for count in 1..=4 {
            let share = ranged.iter().filter(|&&c| c == count).count();
            assert!((9_500..10_500).contains(&share), "{count}: {share}");
        }
        let rare = rolls(drops[1]);
        assert!((9_500..10_500).contains(&rare.len()), "{}", rare.len());
        // Without a rate or a maximum the entry is fixed.
        assert!(rolls(drops[2]).iter().all(|&c| c == 3));
        assert_eq!(rolls(drops[2]).len(), 40_000);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_life_level_quests_can_finish_every_level() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        let mut total = 0;
        for life_type in 1..=5_u32 {
            // Every signal the server can raise for this skill.
            let mut signals: std::collections::BTreeSet<(u32, Option<u32>)> = match life_type {
                1 => [(24, None), (75, None), (23, None)].into(),
                2 => [(29, None), (30, Some(1)), (30, Some(2))].into(),
                3 => [(53, None)].into(),
                4 => [(52, None)].into(),
                _ => [(54, None)].into(),
            };
            for (_, id, recipe) in catalog
                .all_life_recipes()
                .into_iter()
                .filter(|(lt, ..)| *lt == life_type)
            {
                signals.extend(catalog.life_craft_signals(life_type, id, recipe.output_item_id));
            }
            if life_type == 2 {
                for fish in catalog.fishing_all_infos() {
                    signals.extend(catalog.fish_signals(u32_field(fish, "i_d").unwrap()));
                }
            }
            for level in 1..=9 {
                let quests = catalog.life_level_quests(life_type, level);
                total += quests.len();
                let reachable: u32 = quests
                    .iter()
                    .filter(|quest| signals.contains(&(quest.kind, quest.param)))
                    .map(|quest| quest.proficiency * quest.limit)
                    .sum();
                let need = catalog.life_level_up_cost(life_type, level).unwrap().0;
                assert!(
                    reachable >= need,
                    "type {life_type} level {level}: {reachable} of {need}"
                );
                for quest in &quests {
                    // Fishing never fails here, so only that quest has no source.
                    assert!(
                        quest.kind == 27 || signals.contains(&(quest.kind, quest.param)),
                        "type {life_type} level {level}: {quest:?}"
                    );
                }
            }
            assert!(catalog.life_level_quests(life_type, 10).is_empty());
        }
        assert_eq!(total, 201);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_catchers_are_the_seven_with_a_chance() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        assert_eq!(catalog.rows("Expression", "catcher").len(), 7);
        for id in 200_100_001..=200_100_007 {
            assert_eq!(catalog.catcher_cost(id), Some(1));
        }
        assert_eq!(catalog.catcher_cost(101), None);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_gold_gear_dismantle_entries() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        let chips: Vec<_> = catalog
            .rows("Armor", "armor")
            .iter()
            .filter_map(|row| catalog.armor_disassemble_items(u32_field(row, "i_d")?, 1))
            .filter(|drops| drops.iter().any(|drop| drop.item_id == 260))
            .collect();
        assert!(!chips.is_empty());
        for drops in chips {
            let entry = |id| {
                let drop = drops.iter().find(|drop| drop.item_id == id).unwrap();
                (drop.min, drop.max, drop.rate_bps)
            };
            assert_eq!(entry(250), (1, 4, 10_000));
            assert_eq!(entry(251), (1, 3, 7_500));
            assert_eq!(entry(252), (1, 1, 2_500));
            assert_eq!(entry(260), (1, 1, 500));
        }
        let weapon_chips: Vec<_> = catalog
            .rows("Weapon", "weapon")
            .iter()
            .filter_map(|row| catalog.weapon_disassemble_items(u32_field(row, "i_d")?, 1))
            .flatten()
            .filter(|drop| drop.item_id == 280)
            .collect();
        assert!(!weapon_chips.is_empty());
        for chip in weapon_chips {
            assert_eq!((chip.min, chip.max, chip.rate_bps), (1, 1, 500));
            let hits = (0..100_000)
                .filter(|&i| chip.roll(reward_entropy(7, i)).is_some())
                .count();
            assert!((4_700..5_300).contains(&hits), "{hits}");
        }
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_all_turntable_rules_resolve() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        let rules: Vec<_> = catalog
            .rows("ActivityTurntable", "activity_turntable")
            .iter()
            .map(|row| {
                let id = u32_field(row, "i_d").unwrap();
                catalog
                    .turntable_rule(id)
                    .unwrap_or_else(|| panic!("invalid turntable {id}"))
            })
            .collect();
        assert_eq!(
            (
                rules.len(),
                rules.iter().map(|rule| rule.slots.len()).sum::<usize>()
            ),
            (28, 378)
        );
        let rule = catalog.turntable_rule(7001).unwrap();
        assert_eq!(
            (rule.cost_item_id, rule.first_cost, rule.next_cost),
            (126, 6, 1)
        );
        let slot = rule.slots.iter().find(|slot| slot.index == 1).unwrap();
        assert_eq!(
            (slot.item_id, slot.weight, slot.limit_num),
            (4200091, 30, 1)
        );
    }
}

#[cfg(test)]
mod w2a2_tests {
    use super::*;

    #[test]
    fn reward_bounds_and_native_gear_units() {
        let spec = RewardItemSpec {
            item_id: 1,
            min: 3,
            max: 5,
            need_items: vec![],
        };
        assert_eq!(
            [
                spec.amount(0),
                spec.amount(1),
                spec.amount(2),
                spec.amount(3)
            ],
            [3, 4, 5, 3]
        );
        assert_eq!(GearUnits::CatalogRaw.encode(3525.227), 3525);
        assert_eq!(GearUnits::RatioToPoints.encode(0.902), 90);
        assert_eq!(GearUnits::RatioToPoints.encode(0.0092), 1);
        assert_eq!(GearUnits::for_substat(7).unwrap().encode(0.0101), 101);
    }

    fn pinned() -> Catalog {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        Catalog::load_cn_nov25(&path).unwrap()
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_banner_weapons_drop_only_after_one_was_owned() {
        use std::collections::BTreeSet;
        let cat = pinned();
        let starter = BTreeSet::from([1_101_101_u32, 2_115_001, 2_125_001]);
        let kinds_dropped = |unlocked: &BTreeSet<u32>| {
            let mut from = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
            // A chest draws from every ordinary kind, so one kind takes more chests to turn up.
            for seed in 0..600_u64 {
                let chest =
                    cat.world_chest_loot(1, 0, 10101, 50, 5, seed, unlocked, Default::default());
                let (monster, side) = if seed < 60 {
                    (
                        cat.roll_overworld_monster_drop_gear(5, seed, unlocked),
                        cat.dungeon_side_chest_loot_v1(55001, 55101, 1, 5, seed, unlocked)
                            .0,
                    )
                } else {
                    Default::default()
                };
                let ids = [
                    chest.iter().map(|&(id, _)| id).collect::<Vec<u32>>(),
                    monster.iter().map(|drop| drop.item_id).collect(),
                    side.iter().map(|&(id, _)| id).collect(),
                ];
                for (kinds, ids) in from.iter_mut().zip(ids) {
                    kinds.extend(ids.into_iter().filter_map(|id| {
                        if cat.weapon_row(id).is_some() {
                            Some(Catalog::weapon_family_key(id))
                        } else {
                            cat.armor_row(id).map(|_| Catalog::armor_family_key(id))
                        }
                    }));
                }
            }
            from
        };
        let ordinary = BTreeSet::from([
            Catalog::weapon_family_key(1_101_101),
            Catalog::armor_family_key(2_115_001),
            Catalog::armor_family_key(2_125_001),
        ]);
        let [chest, monster, side] = kinds_dropped(&starter);
        assert_eq!(monster, ordinary);
        assert_eq!(side, ordinary);
        let banner = [1_103_406_u32, 1_401_406, 1_401_407, 1_403_409];
        for id in banner {
            assert!(!chest.contains(&Catalog::weapon_family_key(id)), "{id}");
        }
        // Octopus spear, electronic pet, pumpkin lantern and plush snake staff.
        for owned in banner {
            let mut unlocked = starter.clone();
            unlocked.insert(owned);
            let mut want = ordinary.clone();
            want.insert(Catalog::weapon_family_key(owned));
            let [chest, monster, side] = kinds_dropped(&unlocked);
            assert_eq!(monster, want, "{owned}");
            assert_eq!(side, want, "{owned}");
            for id in banner {
                let kind = Catalog::weapon_family_key(id);
                assert_eq!(chest.contains(&kind), id == owned, "{id} with {owned}");
            }
        }
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn w2a2_pinned_reward_sweep_and_shop_matrix() {
        let catalog = pinned();
        let quick = catalog.rows("QuickObtaining", "quick_obtaining");
        let mut tiers = 0;
        for group in quick {
            let id = u32_field(group, "i_d").unwrap();
            for row in array_field(group, "quick_obtaining_item") {
                let level = u32_field(row, "player_level").unwrap();
                let tier = catalog.quick_obtaining_tier(id, level).unwrap();
                assert_eq!(tier.item_count, u32_field(row, "num").unwrap());
                assert_eq!(
                    tier.special_currency,
                    u32_field(row, "need_specialcurrency").unwrap()
                );
                assert!(tier.vitality > 0 && tier.special_currency > 0);
                tiers += 1;
            }
        }
        assert_eq!((quick.len(), tiers), (24, 96));

        let mut discounts = 0;
        for shop in catalog.rows("Shop", "info") {
            let shop_id = u32_field(shop, "i_d").unwrap();
            for grid in catalog.shop_grid_rows(shop_id).unwrap_or_default() {
                let Some(pool_id) = u32_field(grid, "shop_pool_i_d") else {
                    continue;
                };
                let Some(pool) = catalog.row("Shop", "pool", pool_id) else {
                    continue;
                };
                for entry in array_field(pool, "items") {
                    let discount = entry["discount"].as_f64().unwrap_or(1.0);
                    if discount == 1.0 {
                        continue;
                    }
                    let offer = catalog
                        .shop_offer(
                            shop_id,
                            u32_field(grid, "grid_i_d").unwrap(),
                            50,
                            0,
                            Some((pool_id, u32_field(entry, "index").unwrap_or(1))),
                        )
                        .unwrap();
                    assert_eq!(
                        offer.price,
                        entry["shop_currency_item"][0]["price"].as_u64().unwrap()
                    );
                    assert_eq!(offer.discount, discount);
                    assert_eq!(
                        offer.show_discount,
                        entry["show_discount"].as_f64().unwrap_or(1.0)
                    );
                    discounts += 1;
                }
            }
        }
        assert_eq!(discounts, 21);
        let mut bounds = 0;
        let mut ownership = 0;
        for pool in catalog.rows("Reward", "reward_item_pool") {
            let pool_id = u32_field(pool, "i_d").unwrap();
            for row in array_field(pool, "reward_item_pool_group") {
                let min = u32_field(row, "item_min_count");
                let max = u32_field(row, "item_max_count");
                let has_ownership = array_field(row, "need_items").next().is_some();
                if min == max && !has_ownership {
                    continue;
                }
                bounds += usize::from(min != max);
                ownership += usize::from(has_ownership);
                let level = u32_field(row, "min_level_limit").unwrap_or(1);
                let id = u32_field(row, "item_i_d").unwrap();
                let specs = catalog
                    .reward_specs(RewardPoolRef::Items(pool_id), level)
                    .unwrap();
                let spec = specs
                    .iter()
                    .find(|spec| {
                        spec.item_id == id
                            && Some(spec.min) == min.or(max)
                            && Some(spec.max) == max.or(min)
                            && spec.need_items.is_empty() != has_ownership
                    })
                    .unwrap_or_else(|| panic!("unmapped reward {pool_id}/{id} at {level}"));
                assert_eq!(spec.amount(0), spec.min);
                assert_eq!(spec.amount(u64::from(spec.max - spec.min)), spec.max);
            }
        }
        assert_eq!((bounds, ownership), (226, 1277));
        assert!(
            catalog
                .reward_specs(RewardPoolRef::Items(6020221), 50)
                .is_none()
        );
        let owned = catalog
            .reward_specs(RewardPoolRef::Items(1010001), 50)
            .unwrap();
        assert_eq!(owned[0].need_items, vec![1101303]);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn w2a2_pinned_release_and_gear_scale() {
        let catalog = pinned();
        assert!(
            catalog.reward_items(5033290, 50).is_none(),
            "test medal escaped reward lookup"
        );
        for id in [4700012, 4700013, 4700022, 4700023] {
            assert!(catalog.life_recipe(5, id).is_none(), "test recipe {id}");
        }
        let stat = catalog.weapon_property_tier(1401501, 97).unwrap();
        assert_eq!(stat.min_critical_ratio, 1);
        assert_eq!(stat.min_damage_balance, 100);
        let scaled = catalog.scaled_weapon_template(1401501, 97, 0).unwrap();
        assert_eq!(scaled.level, 97);
        assert_eq!(scaled.main_stats["critical_ratio"], 1);
        assert_eq!(scaled.main_stats["damage_balance"], 90);
        assert_ne!(scaled.sub_stats, serde_json::json!([]));
        assert_ne!(
            catalog
                .scaled_armor_template(2125004, 97, 0)
                .unwrap()
                .sub_stats,
            serde_json::json!([])
        );
        for tool in [1007001, 1006001] {
            assert!(catalog.item_is_released(tool));
            assert!(catalog.scaled_weapon_template(tool, 1, 0).is_some());
        }
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn w3a_pinned_catalog_1542_recipes_and_280_skill_tiers() {
        let catalog = pinned();
        let raw_total = catalog.rows("Cooking", "cook_food").len()
            + catalog.rows("Make", "make_item").len()
            + catalog.rows("Handicraft", "handicraft_item").len()
            + catalog.rows("Spin", "spin_item").len();
        assert_eq!(raw_total, 1_542);

        let recipes = catalog.all_life_recipes();
        assert_eq!(recipes.len(), 1_538);
        assert_eq!(
            recipes
                .iter()
                .filter(|(_, _, tpl)| tpl.kind == LifeRecipeKind::Malformed)
                .count(),
            0
        );
        let formula_only: Vec<_> = recipes
            .iter()
            .filter(|(_, _, tpl)| tpl.kind == LifeRecipeKind::FormulaStaminaOnly)
            .map(|(_, id, _)| *id)
            .collect();
        assert!(formula_only.contains(&4_022_034));
        assert!(formula_only.contains(&4_042_014));
        for id in [4_700_012, 4_700_013, 4_700_022, 4_700_023] {
            assert!(!catalog.item_is_released(id));
        }

        let tiers = catalog.all_life_skill_tiers();
        assert_eq!(tiers.len(), 280);
        let fishing: Vec<_> = tiers.iter().filter(|(lt, _, _)| *lt == 2).collect();
        assert_eq!(fishing.len(), 60);
        assert_eq!(
            fishing
                .iter()
                .filter(|(_, _, s)| s.need_life_level > 1)
                .count(),
            54
        );
        let step_30100_lv2 = catalog.life_skill_step(2, 30_100, 2).unwrap();
        assert_eq!(
            (step_30100_lv2.need_life_level, step_30100_lv2.need_time),
            (2, 3600)
        );

        // F23: Shovel & Treasure domains.
        assert_eq!(catalog.shovels().len(), 3);
        assert_eq!(catalog.rows("Treasure", "treasure").len(), 2);

        // F30: RestaurantGame & InteractionActivity (Sandbag).
        for aid in [12000_u32, 12001, 12002, 12003] {
            assert!(catalog.restaurant_has_activity(aid));
        }
        assert_eq!(catalog.restaurant_dungeons(12000).len(), 31);
        assert_eq!(
            catalog
                .rows("RestaurantGame", "restaurant_random_pool")
                .len(),
            8
        );
        assert_eq!(catalog.restaurant_quests(12000).len(), 32);
        let quest_total: usize = [12000_u32, 12001, 12002, 12003]
            .into_iter()
            .map(|aid| catalog.restaurant_quests(aid).len())
            .sum();
        assert_eq!(quest_total, 128);
        let sb = catalog.sandbag_activity(10001).unwrap();
        assert_eq!(sb.pools.len(), 21);
        assert_eq!(sb.server_milestones.len(), 4);
        for pool in &sb.pools {
            assert!(
                catalog
                    .reward_specs(RewardPoolRef::Group(pool.reward_pool_group_id), 1)
                    .is_some(),
                "sandbag pool {} missing in Reward.reward_pool",
                pool.reward_pool_group_id
            );
        }

        // F42: BattlePass & active activity windows.
        assert_eq!(catalog.battle_pass_max_week_exp(10000), Some(15000));
        assert_eq!(catalog.rows("BattlePass", "battle_pass").len(), 20);
        assert!(!catalog.active_activity_ids(1_760_000_000).is_empty());
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn w3b_pinned_catalog_bless_explore_pet_character_chair_scene_objects() {
        let catalog = pinned();
        // F24: BlessingTree
        assert_eq!(catalog.rows("BlessingTree", "blessing_tree").len(), 63);
        assert_eq!(catalog.rows("BlessingTree", "blessing_tree_info").len(), 77);
        for def_id in [10012_u32, 20004, 50015] {
            assert_eq!(catalog.bless_tree_root_chain(def_id, 1), vec![11]);
            assert!(catalog.bless_tree_window_open(def_id, 1_795_640_400));
        }

        // F25: Explore areas, activities & intervals
        assert_eq!(catalog.explore_processing_max_count(), 1);
        for id in [10101_u32, 10102, 10201, 10202, 10301] {
            let area = catalog.explore_area_config(id).unwrap();
            assert!(area.need_time_ms >= 1_000);
        }
        assert!(!catalog.rows("Explore", "explore_activity").is_empty());
        for id in [101_u32, 102, 103] {
            let iv = catalog.explore_interval_config(id).unwrap();
            assert_eq!(iv.need_item_id, 10);
            assert!(iv.captain_count >= 20);
        }

        // F26: Pet natures, completeness, release tables, cap
        assert_eq!(catalog.pet_nature_ids().len(), 20);
        assert_eq!(catalog.pet_completeness_ids().len(), 6);
        assert_eq!(catalog.rows("Pet", "release_reward").len(), 4);
        assert_eq!(catalog.pet_bag_capacity(), 100);

        // F27: Character 301004 (寅) defaults + break lv
        let row_301004 = catalog.character_row(301_004).unwrap();
        assert_ne!(
            row_301004
                .get("asset_full_name")
                .and_then(Value::as_str)
                .unwrap_or(""),
            ""
        );
        assert_eq!(catalog.initial_character_max_level(301_004), 20);
        assert_eq!(catalog.character_break_level(301_004, 20), 0);
        assert_eq!(catalog.character_break_level(301_004, 40), 1);

        // F28 + F45: HomeItem chairs (100 rows type 1), MoonSpot TTL/radius, CampFire BonfireTime/radius
        let chair_count = catalog
            .rows("HomeItem", "home_item")
            .iter()
            .filter(|r| u32_field(r, "new_home_item_type") == Some(1))
            .count();
        assert_eq!(chair_count, 100);
        assert_eq!(catalog.home_item_type(5_042_306), Some(1));
        let (recycle_secs, range_radius) = catalog
            .rows("MoonSpot", "moon_spot")
            .iter()
            .filter_map(|r| u32_field(r, "i_d").and_then(|id| catalog.moon_spot_config(id)))
            .next()
            .unwrap();
        assert_eq!(recycle_secs, 1_209_600);
        assert!((range_radius - 10.0).abs() < 1e-6);
        assert_eq!(catalog.campfire_ttl_secs(1050), 180);
        assert_eq!(catalog.campfire_ttl_secs(1051), 300);
        assert_eq!(catalog.campfire_ttl_secs(1052), 480);
        assert!((catalog.campfire_detection_radius() - 6.0).abs() < 1e-6);
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires pinned CN catalog"]
fn hotfix_w3_catalog_master_abyss_and_chest_evidence() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = Catalog::load_cn_nov25(&root).unwrap();
    let at = parse_cn_datetime("2026-12-13 12:00:00").unwrap();
    assert_eq!(catalog.abyss_active_season_id(at), 30);
    assert_eq!(catalog.sign_schedule(260730105), Some((2027, 7)));
    assert_eq!(catalog.sign_schedule(1001), None);
    let row = catalog.abyss_season_row(29).unwrap();
    assert_eq!(row["end_time"], "2026-12-11 22:00:00");
    assert!(
        catalog
            .abyss_season_conditions(ABYSS_REGULAR_SEASON_ID)
            .contains(&17020005)
    );
    let mut n = 0;
    let mut missing_characters = Vec::new();
    for row in catalog
        .rows("Shop", "info")
        .iter()
        .filter(|r| r["new_shop_type"] == 7)
    {
        let id = u32_field(row, "i_d").unwrap();
        if catalog.character_row(id - 1_000_000).is_none() {
            missing_characters.push(id);
        }
        let offer = catalog.shop_offer(id, 1, 50, 0, None).unwrap();
        assert_eq!(
            (
                offer.item_id,
                offer.currency_id,
                offer.price,
                offer.buy_max_count
            ),
            (0, 108, 500, 1)
        );
        n += 1;
    }
    assert_eq!(n, 37);
    assert_eq!(missing_characters, [1_301_001]);
    for id in [30001, 30002] {
        assert!(catalog.treasure_box_needs_explicit_reward(id));
        assert_eq!(catalog.treasure_box_explicit_pool(id), None);
    }
    assert!(catalog.hidden_chest(101001));
    assert!(catalog.hidden_chest(21110102));
    assert!(!catalog.hidden_chest(10101));
    let hidden = catalog.hidden_chest_pool_v2();
    assert_eq!(hidden.len(), 53);
    assert!(hidden.contains(&4100121));
    assert!(hidden.contains(&1102303));
    assert!(hidden.contains(&4054));
    for (file, table, list) in [
        ("Gacha", "reward_pool", "items"),
        ("Shop", "pool", "items"),
        ("ActivityTurntable", "turntable_pool", "turntable_pool_item"),
    ] {
        let excluded: std::collections::BTreeSet<u32> = catalog
            .rows(file, table)
            .iter()
            .flat_map(|r| array_field(r, list))
            .flat_map(|it| {
                ["item_i_d", "add_item_i_d"]
                    .into_iter()
                    .filter_map(|k| u32_field(it, k))
            })
            .collect();
        assert!(hidden.iter().all(|id| !excluded.contains(id)));
    }
    let mut unlocked = std::collections::BTreeSet::from([1_101_401_u32, 2_115_001, 1_103_406]);
    let example = catalog.world_chest_loot(1, 0, 10101, 50, 5, 21, &unlocked, Default::default());
    assert!(!example.is_empty());
    assert!(example.iter().all(|&(id, _)| {
        id != 102 && catalog.item_tag(id) != Some(21) && catalog.item_tag(id) != Some(5)
    }));
    unlocked.clear();
}
