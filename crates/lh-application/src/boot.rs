//! Schema v3 boot queries. JSON envelopes stop at this application boundary.
mod validation;

use crate::ports::StoreError;
use lh_catalog::Catalog;
use lh_proto::{pb, saved_wire};
use lh_types::PlayerId;
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, future::Future};

pub const SUPPLY_TOKEN: u32 = 100_000_022;
const OK: i32 = pb::StatusCode::Ok as i32;

#[derive(Clone, Copy, Debug)]
pub enum Query {
    Gacha,
    Wish(u32),
    Friends(i32),
    BossRush(u32),
    SelfInterval,
    FriendInterval,
    Posters,
    WorldAchievements,
    Supply,
    Badges(u32),
    Treasure,
    Ability,
    Life(i32),
    SceneProcess,
    Mail,
    Achievements(u32),
    Explore,
    Collections { selector: u32, empty_params: bool },
    Items,
    Manual,
}

impl Query {
    pub const fn ids(self) -> (u32, u32) {
        match self {
            Self::Gacha => (1443, 1444),
            Self::Wish(_) => (2685, 2686),
            Self::Friends(_) => (1739, 1740),
            Self::BossRush(_) => (2701, 2702),
            Self::SelfInterval => (1843, 1844),
            Self::FriendInterval => (1841, 1842),
            Self::Posters => (1423, 1424),
            Self::WorldAchievements => (1523, 1524),
            Self::Supply => (1891, 1892),
            Self::Badges(_) => (1631, 1632),
            Self::Treasure => (4523, 4524),
            Self::Ability => (1611, 1612),
            Self::Life(_) => (1369, 1370),
            Self::SceneProcess => (1871, 1872),
            Self::Mail => (1121, 1122),
            Self::Achievements(_) => (1761, 1762),
            Self::Explore => (1819, 1820),
            Self::Collections { .. } => (2303, 2304),
            Self::Items => (1997, 1998),
            Self::Manual => (1861, 1862),
        }
    }

    pub const fn section(self) -> &'static str {
        match self {
            Self::Gacha => "m1_boot_v1_1.gacha",
            Self::Wish(_) => "m1_boot_v1_1.wishlists",
            Self::Friends(_) => "m1_boot_v1_1.friends",
            Self::BossRush(_) => "m1_boot_v1_1.boss_rush",
            Self::SelfInterval => "m1_boot_v1_1.self_interval",
            Self::FriendInterval => "m1_boot_v1_1.friend_intervals",
            Self::Posters => "player_items_instanced",
            Self::WorldAchievements => "m1_boot_v1_1.world_level_achievements",
            Self::Supply => "m1_boot_v1_2.supply_box",
            Self::Badges(_) => "m1_boot_v1_2.ability_badges",
            Self::Treasure => "m1_boot_v1_2.treasure_illustration",
            Self::Ability => "m1_boot_v1_2.ability_nodes",
            Self::Life(_) => "m1_boot_v1_2.life_professions",
            Self::SceneProcess => "m1_boot_v1_2.scene_process",
            Self::Mail => "m1_boot_v1_2.mails",
            Self::Achievements(_) => "m1_boot_v1_2.achievement_groups",
            Self::Explore => "m1_boot_v1_2.explore_dispatch",
            Self::Collections { .. } => "m1_boot_v1_2.scene_collections",
            Self::Items => "m1_boot_v1_2.collected_items",
            Self::Manual => "m1_boot_v1_2.manual_flags",
        }
    }

    fn selector(self) -> Option<i64> {
        match self {
            Self::Wish(id)
            | Self::BossRush(id)
            | Self::Badges(id)
            | Self::Achievements(id)
            | Self::Collections { selector: id, .. } => Some(i64::from(id)),
            Self::Friends(id) | Self::Life(id) => Some(i64::from(id)),
            _ => None,
        }
    }

    fn gap(self, field: impl Into<String>, reason: Reason) -> BootProjectionGap {
        let (req_msg_id, rsp_msg_id) = self.ids();
        BootProjectionGap {
            req_msg_id,
            rsp_msg_id,
            selector: self.selector(),
            section: self.section(),
            field: field.into(),
            reason,
        }
    }

    fn check_selector(self) -> Result<(), BootProjectionGap> {
        match self {
            Self::Badges(1..)
            | Self::Life(..=0 | 7..)
            | Self::Friends(..=0 | 4..)
            | Self::Collections {
                selector: 0..=5 | 7..,
                ..
            } => Err(self.gap("selector", Reason::UnsupportedSelector)),
            Self::Collections {
                empty_params: false,
                ..
            } => Err(self.gap("params/param_map", Reason::UnsupportedSelector)),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Reason {
    Missing,
    Redacted,
    Invalid,
    UnsupportedSelector,
    Unrepresentable,
}

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missing => "missing",
            Self::Redacted => "redacted",
            Self::Invalid => "invalid",
            Self::UnsupportedSelector => "unsupported_selector",
            Self::Unrepresentable => "unrepresentable",
        })
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "BootProjectionGap {{ req_msg_id: {req_msg_id}, rsp_msg_id: {rsp_msg_id}, selector: {selector:?}, section: {section}, field: {field}, reason: {reason} }}"
)]
pub struct BootProjectionGap {
    pub req_msg_id: u32,
    pub rsp_msg_id: u32,
    pub selector: Option<i64>,
    pub section: &'static str,
    pub field: String,
    pub reason: Reason,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Gap(#[from] BootProjectionGap),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, Default)]
pub struct UnifiedExplorationSnapshot {
    pub collected_items: std::collections::BTreeMap<u32, bool>,
    pub areas: Vec<(u32, i32, u32)>,
    pub flags: Vec<(u32, i32, i32, u32, u32)>,
    pub manual_flags: std::collections::BTreeSet<u32>,
    pub active_quest_conditions: Vec<u32>,
    pub voice_regions: Vec<(u32, u32)>,
    pub riddles_and_challenges: Vec<(String, u32, i32, u32, u32, bool)>,
}

#[derive(Clone, Debug, Default)]
pub struct ProvableExplorationPlan {
    pub scenes: Vec<lh_catalog::SceneExplorationSchema>,
    pub one_time_achieves: std::collections::BTreeMap<u32, (u32, u32)>,
    pub scenic_voices: std::collections::BTreeMap<u32, u32>,
}

pub fn provable_exploration_plan(catalog: &Catalog) -> ProvableExplorationPlan {
    let mut scenes = Vec::new();
    let mut scenic_voices = std::collections::BTreeMap::new();
    for scene_id in catalog.exploration_scene_ids() {
        if let Some(schema) = catalog.scene_exploration_schema(scene_id) {
            for &sid in &schema.scenics {
                let voice_id = catalog
                    .scenic_row(sid)
                    .and_then(|r| r.get("guide_voice").and_then(Value::as_u64))
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                scenic_voices.insert(sid, voice_id);
            }
            scenes.push(schema);
        }
    }
    let mut one_time_achieves = std::collections::BTreeMap::new();
    for row in catalog.rows("Achieve", "achieve") {
        let Some(aid) = row
            .get("i_d")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
        else {
            continue;
        };
        let Some(cond) = row
            .get("new_achieve_condition")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
        else {
            continue;
        };
        if !matches!(cond, 96 | 99) {
            continue;
        }
        let Some(sid) = row
            .get("param")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
        else {
            continue;
        };
        one_time_achieves.insert(aid, (sid, cond));
    }
    ProvableExplorationPlan {
        scenes,
        one_time_achieves,
        scenic_voices,
    }
}

pub fn compute_scene_process(
    catalog: &Catalog,
    snap: &UnifiedExplorationSnapshot,
    scene_id: u32,
) -> u32 {
    let Some(schema) = catalog.scene_exploration_schema(scene_id) else {
        return 0;
    };
    let finished_flag_state = lh_domain::combat::BATTLE_STATE_FINISH;
    let cols = schema
        .collections
        .keys()
        .filter(|id| snap.collected_items.contains_key(id))
        .count();
    let area_set: BTreeSet<u32> = schema.areas.iter().copied().collect();
    let areas = snap
        .areas
        .iter()
        .filter(|&&(id, state, _)| state == 1 && area_set.contains(&id))
        .count();
    let scenic_set: BTreeSet<u32> = schema.scenics.iter().copied().collect();
    let scenics = snap
        .flags
        .iter()
        .filter(|&&(id, state, mission_type, _, _)| {
            mission_type == 1 && state == finished_flag_state && scenic_set.contains(&id)
        })
        .count();
    let chall_set: BTreeSet<u32> = schema.challenges.iter().copied().collect();
    let riddle_set: BTreeSet<u32> = schema.riddles.iter().copied().collect();
    let mut challenges = 0_usize;
    let mut riddles = 0_usize;
    for (kind, entry_id, state, _, _, is_win) in &snap.riddles_and_challenges {
        if kind == "challenge" && *state == finished_flag_state && chall_set.contains(entry_id) {
            challenges += 1;
        } else if kind == "riddle"
            && (*state == finished_flag_state || *is_win)
            && riddle_set.contains(entry_id)
        {
            riddles += 1;
        }
    }
    u32::try_from(cols + areas + scenics + challenges + riddles).unwrap_or(u32::MAX)
}

#[derive(Default)]
pub struct SavedBoot {
    pub badge_progress: Vec<(u32, u64)>,
    pub body: Option<String>,
    pub ability_nodes: Vec<(u32, u32)>,
    pub poster_configs: Vec<u32>,
    pub world_max: Option<u32>,
    pub supply_unlocked: bool,
    pub historical_exploration: bool,
    pub gacha_banners: Vec<crate::handlers::gacha::BannerState>,
    pub gacha_pity: Vec<crate::handlers::gacha::GachaPityRow>,
    pub life_achieves: Vec<crate::handlers::life_and_crafting::LifeAchieveRow>,
    pub exploration: Option<UnifiedExplorationSnapshot>,
    pub archaeology: crate::archaeology::Evidence,
    pub finished_achieves: BTreeSet<u32>,
    pub group_achieves: Vec<(u32, u64, bool, i64, bool)>,
    pub rewarded_achieves: BTreeSet<u32>,
}

pub trait BootReader: Sync {
    fn boot_state(
        &self,
        player: PlayerId,
        query: Query,
    ) -> impl Future<Output = Result<SavedBoot, StoreError>> + Send;
}

macro_rules! replies {
    ($( $name:ident ),+ $(,)?) => {
        pub enum Reply { $( $name(pb::$name), )+ }
        impl Reply {
            pub fn encode(self) -> Vec<u8> {
                use prost::Message;
                match self { $( Self::$name(value) => value.encode_to_vec(), )+ }
            }
        }
    }
}

replies!(
    GachaListRsp,
    WishListByFriendIdRsp,
    FriendRsp,
    BossRushInfoRsp,
    SelfIntervalInitRsp,
    FriendIntervalInitRsp,
    PosterIllustrationListRsp,
    WorldLevelAchieveListRsp,
    SupplyBoxInfoRsp,
    AbilityBadgeListRsp,
    TreasureIllustrationInfoRsp,
    PlayerAbilityListRsp,
    GetLifeInfoRsp,
    SceneProcessListRsp,
    GetMailsRsp,
    GetAchieveOneGroupRsp,
    ExploreInitRsp,
    GenericGameBRsp,
    GetCollectItemIdsRsp,
    ManualListRsp
);

pub async fn read(
    store: &impl BootReader,
    catalog: &Catalog,
    player: PlayerId,
    query: Query,
) -> Result<Reply, ReadError> {
    query.check_selector()?;
    Ok(project(
        catalog,
        query,
        store.boot_state(player, query).await?,
    )?)
}

type Object = Map<String, Value>;

fn known(query: Query, raw: Option<&str>) -> Result<Object, BootProjectionGap> {
    let raw = raw.ok_or_else(|| query.gap("state", Reason::Missing))?;
    let value = crate::json_strict::parse(raw.as_bytes())
        .map_err(|_| query.gap("state", Reason::Invalid))?;
    let Value::Object(mut object) = value else {
        return Err(query.gap("state", Reason::Invalid));
    };
    match object.remove("state").as_ref().and_then(Value::as_str) {
        Some("known") => Ok(object),
        Some("missing") if object.is_empty() => Err(query.gap("state", Reason::Missing)),
        Some("redacted") if object.is_empty() => Err(query.gap("state", Reason::Redacted)),
        _ => Err(query.gap("state", Reason::Invalid)),
    }
}

fn only(query: Query, map: &Object, required: &[&str]) -> Result<(), BootProjectionGap> {
    for &name in required {
        if !map.contains_key(name) {
            return Err(query.gap(name, Reason::Missing));
        }
    }
    if map.len() != required.len() {
        return Err(query.gap("<unknown-key>", Reason::Invalid));
    }
    Ok(())
}

fn optional_selected(
    query: Query,
    mut object: Object,
    field: &str,
    selector: i64,
    valid: impl Fn(i64) -> bool,
) -> Result<Option<Object>, BootProjectionGap> {
    only(query, &object, &[field])?;
    let Some(Value::Object(mut entries)) = object.remove(field) else {
        return Err(query.gap(field, Reason::Invalid));
    };
    if entries.keys().any(|key| {
        key.parse::<i64>()
            .ok()
            .is_none_or(|id| !valid(id) || id.to_string() != *key)
    }) {
        return Err(query.gap(field, Reason::Invalid));
    }
    match entries.remove(&selector.to_string()) {
        Some(Value::Object(value)) => Ok(Some(value)),
        Some(_) => Err(query.gap(field, Reason::Invalid)),
        None => Ok(None),
    }
}

fn selected(
    query: Query,
    object: Object,
    field: &str,
    selector: i64,
    valid: impl Fn(i64) -> bool,
) -> Result<Object, BootProjectionGap> {
    optional_selected(query, object, field, selector, valid)?
        .ok_or_else(|| query.gap(field, Reason::Missing))
}

fn wire<M: prost::Message + Default>(
    query: Query,
    name: &str,
    mut body: Object,
) -> Result<M, BootProjectionGap> {
    if body.insert("status".to_owned(), json!(OK)).is_some() {
        return Err(query.gap("status", Reason::Invalid));
    }
    saved_wire::decode(name, &Value::Object(body)).map_err(|error| match error {
        saved_wire::SavedField::Missing(path) => query.gap(path, Reason::Missing),
        saved_wire::SavedField::Invalid(path) => query.gap(path, Reason::Invalid),
    })
}

fn project(catalog: &Catalog, q: Query, saved: SavedBoot) -> Result<Reply, BootProjectionGap> {
    use Query::*;
    let gap = |field| q.gap(field, Reason::Invalid);
    let row = || known(q, saved.body.as_deref());
    macro_rules! wire {
        ($name:ident, $body:expr) => {
            wire::<pb::$name>(q, stringify!($name), $body)?
        };
    }
    let result = match q {
        Supply => {
            let value = row()?;
            let deadline = match value.get("box_state").and_then(Value::as_str) {
                Some("disabled") => {
                    only(q, &value, &["box_state"])?;
                    let catalog_lock = catalog.is_unlock_token(SUPPLY_TOKEN)
                        && catalog.player_unlocks().iter().any(|unlock| {
                            unlock.id == SUPPLY_TOKEN && unlock.new_unlock_function_type == 23
                        });
                    if !catalog_lock {
                        return Err(q.gap("SupplyBox entitlement", Reason::Unrepresentable));
                    }
                    if saved.supply_unlocked {
                        return Err(q.gap("nextRewardTime", Reason::Unrepresentable));
                    }
                    0
                }
                Some("scheduled") => {
                    only(q, &value, &["box_state", "nextRewardTime"])?;
                    let time = value["nextRewardTime"]
                        .as_i64()
                        .ok_or_else(|| gap("nextRewardTime"))?;
                    if !(1..=253_402_271_999).contains(&time) {
                        return Err(q.gap("nextRewardTime", Reason::Unrepresentable));
                    }
                    time
                }
                _ => return Err(gap("box_state")),
            };
            Reply::SupplyBoxInfoRsp(pb::SupplyBoxInfoRsp {
                status: OK,
                next_reward_time: deadline,
            })
        }
        Ability => {
            only(q, &row()?, &[])?;
            let mut ability_list = Vec::new();
            for (ability_id, level) in saved.ability_nodes {
                let definition = catalog
                    .row("Ability", "ability", ability_id)
                    .ok_or_else(|| gap("abilityList.abilityId"))?;
                if level != 0 && !validation::nested_has(definition, "level_info", "level", level) {
                    return Err(gap("abilityList.level"));
                }
                ability_list.push(pb::PlayerAbility { ability_id, level });
            }
            Reply::PlayerAbilityListRsp(pb::PlayerAbilityListRsp {
                status: OK,
                ability_list,
            })
        }
        Posters => {
            let ids = saved
                .poster_configs
                .into_iter()
                .map(|id| {
                    catalog.poster_illustration(id).ok_or_else(|| {
                        q.gap(
                            "posterIllustrations.posterIllustrationId",
                            Reason::Unrepresentable,
                        )
                    })
                })
                .collect::<Result<BTreeSet<_>, _>>()?;
            Reply::PosterIllustrationListRsp(pb::PosterIllustrationListRsp {
                status: OK,
                poster_illustrations: ids
                    .into_iter()
                    .map(|poster_illustration_id| pb::PosterIllustration {
                        poster_illustration_id,
                        status: pb::RewardStatus::Reward as i32,
                    })
                    .collect(),
            })
        }
        WorldAchievements => {
            let max = saved
                .world_max
                .filter(|&max| max <= 5)
                .ok_or_else(|| gap("unlockWorldLevels"))?;
            let mut achieves = if saved.body.is_some() {
                let mut value = row()?;
                only(q, &value, &["achieves"])?;
                value.insert("unlockWorldLevels".into(), json!([]));
                let r = wire!(WorldLevelAchieveListRsp, value);
                validation::ids(
                    q,
                    "achieves",
                    r.achieves.iter().map(|a| a.achieve_id),
                    |id| {
                        catalog
                            .world_levels()
                            .iter()
                            .any(|l| l.requirements.iter().any(|r| r.achieve_i_d == id))
                    },
                )?;
                r.achieves
            } else {
                Vec::new()
            };
            achieves.retain(|a| !saved.rewarded_achieves.contains(&a.achieve_id));
            Reply::WorldLevelAchieveListRsp(pb::WorldLevelAchieveListRsp {
                status: OK,
                achieves,
                unlock_world_levels: (0..=max).collect(),
            })
        }
        Badges(_) => {
            let mut r = wire!(AbilityBadgeListRsp, row()?);
            for (achieve_id, count) in saved.badge_progress {
                if catalog.moonstone_unlock_condition(achieve_id)
                    || catalog.moonstone_achieve_exists(achieve_id)
                {
                    if let Some(row) = r
                        .ability_badge_achieves
                        .iter_mut()
                        .find(|row| row.achieve_id == achieve_id)
                    {
                        row.count = row.count.max(count);
                    } else {
                        r.ability_badge_achieves
                            .push(pb::Achieve { achieve_id, count });
                    }
                }
            }
            validation::moonstone(catalog, q, &r)?;
            Reply::AbilityBadgeListRsp(r)
        }
        Treasure => {
            let mut r = wire!(TreasureIllustrationInfoRsp, row()?);
            for arch_row in catalog.rows("ArchaeologyAchieve", "archaeology_achieve") {
                let achieve_type = arch_row
                    .get("new_archaeology_type")
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
                    .unwrap_or(0);
                let entry = if let Some(existing) = r
                    .achieves
                    .iter_mut()
                    .find(|entry| entry.achieve_type == achieve_type)
                {
                    existing
                } else {
                    r.achieves.push(pb::TreasureAchieve {
                        achieve_type,
                        treasure_achieve: Vec::new(),
                        rewarded_treasure_achieve_id_lst: Vec::new(),
                    });
                    r.achieves.last_mut().expect("pushed entry")
                };
                if let Some(items) = arch_row.get("items").and_then(Value::as_array) {
                    for item in items {
                        let Some(achieve_id) = item
                            .get("achieve_i_d")
                            .and_then(Value::as_u64)
                            .and_then(|v| u32::try_from(v).ok())
                        else {
                            continue;
                        };
                        let count = saved
                            .archaeology
                            .progress(catalog, achieve_type, achieve_id);
                        if let Some(a) = entry
                            .treasure_achieve
                            .iter_mut()
                            .find(|a| a.achieve_id == achieve_id)
                        {
                            a.count = a.count.max(count);
                        } else {
                            entry
                                .treasure_achieve
                                .push(pb::Achieve { achieve_id, count });
                        }
                    }
                }
            }
            validation::treasure(catalog, q, &r)?;
            Reply::TreasureIllustrationInfoRsp(r)
        }
        Life(kind) => {
            let mut r = wire!(
                GetLifeInfoRsp,
                selected(q, row()?, "professions", i64::from(kind), |id| (1..=6)
                    .contains(&id))?
            );
            if let Some(achieve) = &mut r.life_achieve {
                for row in crate::handlers::life_and_crafting::project_life_achieves(
                    catalog,
                    u32::try_from(kind).unwrap_or(0),
                    &saved.life_achieves,
                ) {
                    if let Some(entry) = achieve
                        .life_achieve
                        .iter_mut()
                        .find(|a| a.achieve_id == row.achieve_id)
                    {
                        entry.count = entry.count.max(u64::from(row.count));
                    } else {
                        achieve.life_achieve.push(pb::Achieve {
                            achieve_id: row.achieve_id,
                            count: u64::from(row.count),
                        });
                    }
                    if row.rewarded
                        && !achieve
                            .rewarded_life_achieve_id_lst
                            .contains(&row.achieve_id)
                    {
                        achieve.rewarded_life_achieve_id_lst.push(row.achieve_id);
                    }
                }
            }
            validation::life(catalog, q, kind, &r)?;
            Reply::GetLifeInfoRsp(r)
        }
        SceneProcess => {
            if !catalog.exploration_scene_ids().is_empty()
                && let Some(snap) = &saved.exploration
            {
                let scene_process_list = catalog
                    .exploration_scene_ids()
                    .into_iter()
                    .map(|scene_id| pb::SceneProcess {
                        scene_id,
                        process: compute_scene_process(catalog, snap, scene_id),
                    })
                    .collect();
                Reply::SceneProcessListRsp(pb::SceneProcessListRsp {
                    status: OK,
                    scene_process_list,
                })
            } else {
                let r = wire!(SceneProcessListRsp, row()?);
                validation::ids(
                    q,
                    "sceneProcessList.sceneId",
                    r.scene_process_list.iter().map(|row| row.scene_id),
                    |id| catalog.row("Scene", "scene", id).is_some(),
                )?;
                Reply::SceneProcessListRsp(r)
            }
        }
        Mail => {
            let r = wire!(GetMailsRsp, row()?);
            validation::mail(catalog, q, &r)?;
            Reply::GetMailsRsp(r)
        }
        Achievements(group) => {
            let selector = |id: i64| {
                u32::try_from(id)
                    .is_ok_and(|id| validation::achievement_group(catalog, id).is_some())
            };
            if !selector(i64::from(group)) {
                return Err(q.gap("groupId", Reason::UnsupportedSelector));
            }
            let mut r = wire!(
                GetAchieveOneGroupRsp,
                selected(q, row()?, "groups", i64::from(group), selector)?
            );
            let group_ids: BTreeSet<u32> = catalog
                .achieve_group_entries(group)
                .into_iter()
                .flatten()
                .filter_map(|e| e.get("achieve_condition_i_d").and_then(Value::as_u64))
                .filter_map(|v| u32::try_from(v).ok())
                .collect();
            if let Some(info) = r.current_group_achieve_info.as_mut() {
                for &(aid, count, finished, finish_time, rewarded) in &saved.group_achieves {
                    if !group_ids.contains(&aid) {
                        continue;
                    }
                    if let Some(entry) = info.achieve_lst.iter_mut().find(|a| a.achieve_id == aid) {
                        entry.count = entry.count.max(count);
                    } else {
                        info.achieve_lst.push(pb::Achieve {
                            achieve_id: aid,
                            count,
                        });
                    }
                    if finished && !info.finish_achieve_lst.iter().any(|f| f.achieve_id == aid) {
                        info.finish_achieve_lst.push(pb::FinishAchieveInfo {
                            achieve_id: aid,
                            finish_time,
                        });
                    }
                    if rewarded && !info.rewarded_achieve_id_lst.contains(&aid) {
                        info.rewarded_achieve_id_lst.push(aid);
                    }
                }
                info.rewarded_achieve_id_lst.sort_unstable();
                info.rewarded_achieve_id_lst.dedup();
            }
            validation::group(catalog, q, group, &r)?;
            Reply::GetAchieveOneGroupRsp(r)
        }
        Explore => {
            let r = wire!(ExploreInitRsp, row()?);
            validation::explore(catalog, q, &r)?;
            Reply::ExploreInitRsp(r)
        }
        Collections { .. } => {
            let value = row()?;
            only(q, &value, &["collection_ids"])?;
            let mut seen = BTreeSet::new();
            let params = value["collection_ids"]
                .as_array()
                .ok_or_else(|| gap("collection_ids"))?
                .iter()
                .map(|v| {
                    let id = v
                        .as_i64()
                        .filter(|&id| id > 0 && seen.insert(id))
                        .ok_or_else(|| gap("collection_ids"))?;
                    Ok(pb::CommonParam {
                        param_type: 1,
                        int_value: id,
                        ..Default::default()
                    })
                })
                .collect::<Result<_, BootProjectionGap>>()?;
            Reply::GenericGameBRsp(pb::GenericGameBRsp {
                status: OK,
                generic_msg_id: 6,
                params,
                param_map: Default::default(),
            })
        }
        Items => {
            let r = wire!(GetCollectItemIdsRsp, row()?);
            validation::ids(q, "itemIds", r.item_ids.iter().copied(), |id| {
                catalog.item_tag(id).is_some()
            })?;
            Reply::GetCollectItemIdsRsp(r)
        }
        Manual => {
            let mut r = wire!(ManualListRsp, row()?);
            validation::ids(q, "flags.flagId", r.flags.iter().map(|f| f.flag_id), |id| {
                [
                    ("manual", "manual_items"),
                    ("manual_dungeon", "manual_dungeon_items"),
                ]
                .iter()
                .any(|&(table, items)| {
                    catalog
                        .rows("Manual", table)
                        .iter()
                        .any(|row| validation::nested_has(row, items, "flag_i_d", id))
                })
            })?;
            for flag in &mut r.flags {
                if let Some(entry) = catalog.manual_flag_entry_detail(flag.flag_id)
                    && entry.is_dungeon
                {
                    let derived = entry.dungeon_id.map_or(0, |did| {
                        catalog
                            .dungeon_quest_achieves(did)
                            .into_iter()
                            .filter(|aid| saved.finished_achieves.contains(aid))
                            .count() as u32
                    });
                    flag.dungeon_task_finish_num =
                        Some(flag.dungeon_task_finish_num.unwrap_or(0).max(derived));
                }
            }
            Reply::ManualListRsp(r)
        }
        Gacha => Reply::GachaListRsp(crate::handlers::gacha::project_list(
            catalog,
            &saved.gacha_pity,
            &saved.gacha_banners,
        )),
        Wish(id) => Reply::WishListByFriendIdRsp(if saved.body.is_some() {
            let r = wire!(
                WishListByFriendIdRsp,
                selected(q, row()?, "players", i64::from(id), |id| (0..=i64::from(
                    u32::MAX
                ))
                    .contains(&id))?
            );
            if r.player_id != id {
                return Err(gap("playerId"));
            }
            r
        } else {
            pb::WishListByFriendIdRsp {
                status: OK,
                player_id: id,
                ..Default::default()
            }
        }),
        Friends(kind) => Reply::FriendRsp(if saved.body.is_some() {
            match optional_selected(q, row()?, "lists", i64::from(kind), |id| {
                (1..=3).contains(&id)
            })? {
                Some(entry) => wire!(FriendRsp, entry),
                None => pb::FriendRsp {
                    status: OK,
                    ..Default::default()
                },
            }
        } else {
            pb::FriendRsp {
                status: OK,
                ..Default::default()
            }
        }),
        BossRush(season) => {
            // A save from another server may know older seasons only.
            let known = if saved.body.is_some() {
                optional_selected(q, row()?, "seasons", i64::from(season), |id| {
                    (0..=i64::from(u32::MAX)).contains(&id)
                })?
            } else {
                None
            };
            let mut rsp = match known {
                Some(entry) => wire!(BossRushInfoRsp, entry),
                None => pb::BossRushInfoRsp {
                    status: OK,
                    info: None,
                },
            };
            if let Some(window) = catalog.boss_rush_window(season) {
                let info = rsp.info.get_or_insert_with(|| pb::BossRushInfo {
                    season_id: season,
                    current_stage_index: -1,
                    ..Default::default()
                });
                // The client reads these three as milliseconds and `challenge_end_time` as seconds:
                // `BossRushModel.UpdateInfo`.
                for (field, value) in [
                    (&mut info.start_time, window.start),
                    (&mut info.end_time, window.end),
                    (&mut info.show_rank_time, window.show_rank),
                ] {
                    if *field == 0 {
                        *field = value.saturating_mul(1_000);
                    }
                }
            }
            Reply::BossRushInfoRsp(rsp)
        }
        SelfInterval => Reply::SelfIntervalInitRsp(if saved.body.is_some() {
            let r = wire!(SelfIntervalInitRsp, row()?);
            if r.is_start && (r.interval_id == 0 || r.end_time <= 0 || r.interval.is_none()) {
                return Err(gap("interval"));
            }
            r
        } else {
            if saved.historical_exploration {
                return Err(q.gap("interval", Reason::Missing));
            }
            pb::SelfIntervalInitRsp {
                status: OK,
                ..Default::default()
            }
        }),
        FriendInterval => Reply::FriendIntervalInitRsp(if saved.body.is_some() {
            wire!(FriendIntervalInitRsp, row()?)
        } else {
            pb::FriendIntervalInitRsp {
                status: OK,
                ..Default::default()
            }
        }),
    };
    Ok(result)
}

pub fn readiness_queries(catalog: &Catalog, player: PlayerId) -> Vec<Query> {
    use Query::*;
    let mut routes = vec![
        Gacha,
        Wish(player.0),
        Friends(1),
        Friends(2),
        Friends(3),
        BossRush(0),
        SelfInterval,
        FriendInterval,
        Posters,
        WorldAchievements,
        Supply,
        Badges(0),
        Treasure,
        Ability,
        SceneProcess,
        Mail,
        Explore,
        Collections {
            selector: 6,
            empty_params: true,
        },
        Items,
        Manual,
    ];
    routes.extend((1..=6).map(Life));
    routes.extend(
        catalog
            .rows("AchieveQuest", "achieve_quest")
            .iter()
            .filter_map(|row| u32::try_from(row["achieve_group_i_d"].as_u64()?).ok())
            .map(Achievements),
    );
    routes
}

pub fn projection_section(key: &str) -> Option<&'static str> {
    use Query::*;
    [
        Gacha,
        Wish(0),
        Friends(1),
        BossRush(0),
        SelfInterval,
        FriendInterval,
        WorldAchievements,
        Supply,
        Badges(0),
        Treasure,
        Ability,
        Life(1),
        SceneProcess,
        Mail,
        Achievements(0),
        Explore,
        Collections {
            selector: 6,
            empty_params: true,
        },
        Items,
        Manual,
    ]
    .into_iter()
    .map(Query::section)
    .find(|&known| known == key)
}

pub(crate) fn fresh_coverage(
    catalog: &Catalog,
    player: PlayerId,
) -> crate::state::RetainedSections {
    use Query::*;
    let mut professions = serde_json::Map::new();
    let mut groups = serde_json::Map::new();
    for route in readiness_queries(catalog, player) {
        match route {
            Life(kind) => {
                professions.insert(kind.to_string(), json!({
                    "lifeBaseInfo": {"lifeType": kind, "proficiencyValue": 0, "level": 1},
                    "lifeSkill": {"lifeType": kind, "lifeSkillInfo": []},
                    "lifeAchieve": {"lifeType": kind, "lifeAchieve": [], "rewardedLifeAchieveIdLst": []}
                }));
            }
            Achievements(id) => {
                let conditions: std::collections::BTreeSet<_> = catalog
                    .achieve_group_entries(id)
                    .into_iter()
                    .flatten()
                    .filter_map(|row| row["achieve_condition_i_d"].as_u64())
                    .collect();
                let progress: Vec<_> = conditions
                    .into_iter()
                    .map(|id| json!({"achieveId": id, "count": 0}))
                    .collect();
                groups.insert(
                    id.to_string(),
                    json!({
                        "isReward": false,
                        "currentGroupAchieveInfo": {
                            "groupId": id, "achieveLst": progress,
                            "finishAchieveLst": [], "rewardedAchieveIdLst": []
                        }
                    }),
                );
            }
            _ => {}
        }
    }
    [
        (Ability,json!({"state":"known"})),
        (Supply,json!({"state":"known","box_state":"disabled"})),
        (Badges(0),json!({"state":"known","abilityBadgePages":[],"abilityBadgeAchieves":[],"abilityBadgeRewardAchieveIds":[]})),
        (Treasure,json!({"state":"known","utensil_reward":[],"book_reward":[],"achieves":[],"treasure_reward":[],"shovel_reward":[]})),
        (SceneProcess,json!({"state":"known","sceneProcessList":[]})),
        (Mail,json!({"state":"known","mails":[]})),
        (Explore,json!({"state":"known","explore":[],"activityExplore":[]})),
        (Collections{selector:6,empty_params:true},json!({"state":"known","collection_ids":[]})),
        (Items,json!({"state":"known","itemIds":[]})),
        (Manual,json!({"state":"known","flags":[]})),
        (Life(1),json!({"state":"known","professions":professions})),
        (Achievements(0),json!({"state":"known","groups":groups})),
    ].into_iter().map(|(query,body)|(query.section(),body)).collect()
}
