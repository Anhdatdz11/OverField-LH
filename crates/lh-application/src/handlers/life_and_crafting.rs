use crate::handlers::{
    exploration::{ExplorationRepository, PendingChestItem},
    item_ops::{ITEM_STARSTONE, resolve_reward},
};
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::item_ops::{
        BatchInventoryRepository, GrantOutcome, InventoryDebits, OK, grant_items, map_status,
        push_grant_notices, reply_bytes,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, record, recorded, replay, settle_in_tx},
};
use lh_catalog::{FishingEvent, LifeRecipeKind, LifeSkillEffects as Effect};
use lh_domain::progress_fact::ProgressEvent;
use lh_domain::world_clock::HostCivilTime;
use lh_domain::{
    DomainError,
    food::{FoodEffect, food_effect_seconds, start_food_effect},
    life::{
        CraftBonus, FishCandidate, FishingBonus, evaluate_craft_outcome_v1,
        evaluate_fishing_cast_v1, force_study_cost_v1, validate_life_level_up,
        validate_life_skill_upgrade, validate_life_type,
    },
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde_json::Value;
use std::{collections::BTreeMap, future::Future};

pub struct LifeAndCrafting;

#[derive(Clone, Debug)]
pub struct LifeProfessionRow {
    pub life_type: u32,
    pub level: u32,
    pub proficiency: u32,
}

#[derive(Clone, Debug)]
pub struct LifeSkillRow {
    pub life_type: u32,
    pub skill_id: u32,
    pub level: u32,
    pub start_study_time: i64,
    pub studying_level: u32,
    pub study_finish_time: i64,
}

#[derive(Clone, Debug)]
pub struct LifeAchieveRow {
    pub life_type: u32,
    pub achieve_id: u32,
    pub count: u32,
    pub rewarded: bool,
}

pub trait LifeReader: Sync {
    fn captured_life_book_counts(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<Vec<(u32, u64)>, StoreError>> + Send;

    fn list_life_professions(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<LifeProfessionRow>, StoreError>> + Send;

    fn list_life_skills(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<Vec<LifeSkillRow>, StoreError>> + Send;

    fn list_life_achieves(
        &self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<Vec<LifeAchieveRow>, StoreError>> + Send;
}

pub trait LifeRepository:
    crate::handlers::progression::ProgressionRepository + ExplorationRepository
{
    fn knows_life_recipe(
        &mut self,
        player: PlayerId,
        life_type: u32,
        recipe_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn load_life_profession(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<LifeProfessionRow, StoreError>> + Send;

    fn save_life_profession(
        &mut self,
        player: PlayerId,
        row: &LifeProfessionRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_food_effects(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<FoodEffect>, StoreError>> + Send;

    fn save_food_effects(
        &mut self,
        player: PlayerId,
        effects: &[FoodEffect],
        now: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Running effects of potions, kept apart from those of food.
    fn load_potion_effects(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<FoodEffect>, StoreError>> + Send;

    fn save_potion_effects(
        &mut self,
        player: PlayerId,
        effects: &[FoodEffect],
        now: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list_life_skills_tx(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<Vec<LifeSkillRow>, StoreError>> + Send;

    fn upsert_life_skill(
        &mut self,
        player: PlayerId,
        row: &LifeSkillRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list_all_studying_life_skills_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<LifeSkillRow>, StoreError>> + Send;

    fn list_life_achieves_tx(
        &mut self,
        player: PlayerId,
        life_type: u32,
    ) -> impl Future<Output = Result<Vec<LifeAchieveRow>, StoreError>> + Send;

    fn increment_life_achieve(
        &mut self,
        player: PlayerId,
        life_type: u32,
        achieve_id: u32,
        delta: u32,
    ) -> impl Future<Output = Result<LifeAchieveRow, StoreError>> + Send;

    fn mark_life_achieve_rewarded(
        &mut self,
        player: PlayerId,
        life_type: u32,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

// `EAchieveCondition` values that do not come from a recipe or a fish row.
pub(crate) const FOOD_EATEN: u32 = 75;
const COOKING_FAILED: u32 = 23;
const FISHING_TIME_OF_DAY: u32 = 30;

const FISHING_BASE_PROFICIENCY: u32 = 5;

/// `EAchieveCondition_Accumulative*Skill`, counted when a study is started and paid for.
const fn skill_studied_condition(life_type: u32) -> Option<u32> {
    Some(match life_type {
        1 => 24,
        2 => 29,
        3 => 53,
        4 => 52,
        5 => 54,
        _ => return None,
    })
}

impl<S> SubsystemHandler<S> for LifeAndCrafting
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_REQ,
        cmd::COOKING_FOOD_REQ,
        cmd::MAKE_PROP_REQ,
        cmd::HANDICRAFT_REQ,
        cmd::SEWING_REQ,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
        cmd::LIFE_LEVE_UP_REQ,
        cmd::GET_LIFE_ACHIEVE_REQ,
        cmd::LIFE_SKILL_LEVEL_UP_REQ,
        cmd::GET_LIFE_SKILL_REQ,
        cmd::FISHING_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_REQ => handle_book_count(ctx, frame).await,
            cmd::COOKING_FOOD_REQ => {
                let req = pb::CookingFoodReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let res = craft_recipe(ctx, 1, req.food_id, req.has_camp_fire).await;
                Ok(wrap_craft_reply(
                    ctx.catalog,
                    cmd::COOKING_FOOD_RSP,
                    res,
                    |status, cr| {
                        pb::CookingFoodRsp {
                            status,
                            life_common_result: cr,
                        }
                        .encode_to_vec()
                    },
                ))
            }
            cmd::MAKE_PROP_REQ => {
                let req = pb::MakePropReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let res = craft_recipe(ctx, 3, req.make_id, false).await;
                Ok(wrap_craft_reply(
                    ctx.catalog,
                    cmd::MAKE_PROP_RSP,
                    res,
                    |status, cr| {
                        pb::MakePropRsp {
                            status,
                            life_common_result: cr,
                        }
                        .encode_to_vec()
                    },
                ))
            }
            cmd::HANDICRAFT_REQ => {
                let req = pb::HandicraftReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let res = craft_recipe(ctx, 4, req.handicraft_id, false).await;
                Ok(wrap_craft_reply(
                    ctx.catalog,
                    cmd::HANDICRAFT_RSP,
                    res,
                    |status, cr| {
                        pb::HandicraftRsp {
                            status,
                            life_common_result: cr,
                        }
                        .encode_to_vec()
                    },
                ))
            }
            cmd::SEWING_REQ => {
                let req = pb::SewingReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let res = craft_recipe(ctx, 5, req.sewing_id, false).await;
                Ok(wrap_craft_reply(
                    ctx.catalog,
                    cmd::SEWING_RSP,
                    res,
                    |status, cr| {
                        pb::SewingRsp {
                            status,
                            life_common_result: cr,
                        }
                        .encode_to_vec()
                    },
                ))
            }
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ => handle_achieve_reward(ctx, frame).await,
            cmd::LIFE_LEVE_UP_REQ => handle_level_up(ctx, frame).await,
            cmd::GET_LIFE_ACHIEVE_REQ => handle_get_achieve(ctx, frame).await,
            cmd::LIFE_SKILL_LEVEL_UP_REQ => handle_skill_level_up(ctx, frame).await,
            cmd::GET_LIFE_SKILL_REQ => handle_get_skills(ctx, frame).await,
            cmd::FISHING_REQ => handle_fishing(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

pub fn life_base_to_pb(row: &LifeProfessionRow) -> pb::LifeBaseInfo {
    pb::LifeBaseInfo {
        life_type: i32::try_from(row.life_type).unwrap_or(1),
        proficiency_value: row.proficiency,
        level: row.level,
    }
}

pub fn life_achieve_to_pb(life_type: u32, rows: &[LifeAchieveRow]) -> pb::LifeAchieve {
    let mut achieves = Vec::new();
    let mut rewarded = Vec::new();
    for r in rows {
        achieves.push(pb::Achieve {
            achieve_id: r.achieve_id,
            count: u64::from(r.count),
        });
        if r.rewarded {
            rewarded.push(r.achieve_id);
        }
    }
    pb::LifeAchieve {
        life_type: i32::try_from(life_type).unwrap_or(1),
        life_achieve: achieves,
        rewarded_life_achieve_id_lst: rewarded,
    }
}

pub(crate) fn project_life_achieves(
    catalog: &lh_catalog::Catalog,
    life_type: u32,
    stored: &[LifeAchieveRow],
) -> Vec<LifeAchieveRow> {
    if !(1..=6).contains(&life_type) {
        return stored.to_vec();
    }
    let quests = catalog.life_level_quest_ids(life_type);
    // Schema v3 stores completed crafts by output ID. Publish progress under the catalog condition IDs.
    let mut projected = BTreeMap::<u32, LifeAchieveRow>::new();
    for row in stored {
        let mut ids = catalog.life_craft_achievement_ids(life_type, row.achieve_id);
        if ids.is_empty() && catalog.achieve_row(row.achieve_id).is_some() {
            ids.push(row.achieve_id);
        }
        for id in ids {
            // Level quests store how often they paid out. The client expects the state of the
            // condition itself, which the original server always sent as 1.
            let count = if quests.contains(&id) {
                row.count.min(1)
            } else {
                row.count
            };
            let entry = projected.entry(id).or_insert(LifeAchieveRow {
                life_type,
                achieve_id: id,
                count: 0,
                rewarded: false,
            });
            entry.count = entry.count.max(count);
            entry.rewarded |= id == row.achieve_id && row.rewarded;
        }
    }
    projected.into_values().collect()
}

async fn handle_book_count<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository,
{
    let req = pb::GetOneTypeLifePictorialBookCountReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Ok(lt) = validate_life_type(req.life_type) else {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_RSP,
            status,
            pb::GetOneTypeLifePictorialBookCountRsp {
                status,
                life_achieve_count_lst: Vec::new(),
            }
            .encode_to_vec(),
        ));
    };
    let mut counts: BTreeMap<_, _> = ctx
        .store
        .captured_life_book_counts(ctx.player, lt)
        .await?
        .into_iter()
        .collect();
    for row in ctx.store.list_life_achieves(ctx.player, lt).await? {
        let id = row.achieve_id;
        if ctx.catalog.life_book_item(lt, id) || counts.contains_key(&id) {
            *counts.entry(id).or_default() += u64::from(row.count);
        }
    }
    let rsp = pb::GetOneTypeLifePictorialBookCountRsp {
        status: OK,
        life_achieve_count_lst: counts
            .into_iter()
            .map(|(id, count)| pb::LifeAchieveCount { id, count })
            .collect(),
    };
    Ok(reply_bytes(
        cmd::GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_RSP,
        OK,
        rsp.encode_to_vec(),
    ))
}

/// Credits the level quests of `prof` that match `signals` (`EAchieveCondition`, parameter), each up
/// to its limit. Saves `prof` and returns the proficiency gained.
async fn credit_level_quests<R: LifeRepository>(
    tx: &mut R,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    prof: &mut LifeProfessionRow,
    signals: &[(u32, Option<u32>)],
    times: u32,
    // Paid when no quest matches or all are used up, so a level can always be finished.
    fallback: u32,
) -> Result<u32, StoreError> {
    let life_type = prof.life_type;
    let quests: Vec<_> = catalog
        .life_level_quests(life_type, prof.level)
        .into_iter()
        .filter(|quest| signals.contains(&(quest.kind, quest.param)))
        .collect();
    let mut gained = 0_u32;
    if !quests.is_empty() {
        let stored = tx.list_life_achieves_tx(player, life_type).await?;
        for quest in quests {
            let done = stored
                .iter()
                .find(|row| row.achieve_id == quest.condition_id)
                .map_or(0, |row| row.count);
            let paid = times.min(quest.limit.saturating_sub(done));
            if paid == 0 {
                continue;
            }
            tx.increment_life_achieve(player, life_type, quest.condition_id, paid)
                .await?;
            if done.saturating_add(paid) >= quest.limit {
                tx.mark_life_achieve_rewarded(player, life_type, quest.condition_id)
                    .await?;
            }
            gained = gained.saturating_add(quest.proficiency.saturating_mul(paid));
        }
    }
    if gained == 0 {
        gained = fallback;
    }
    if gained > 0 {
        prof.proficiency = prof.proficiency.saturating_add(gained);
        tx.save_life_profession(player, prof).await?;
    }
    Ok(gained)
}

/// Life-skill state to announce after an action.
pub(crate) struct LifeProgress {
    prof: LifeProfessionRow,
    achieves: Vec<LifeAchieveRow>,
}

impl LifeProgress {
    pub(crate) fn publish(&self, out: &mut HandlerOutput) {
        out.push_notice(
            cmd::LIFE_PROFICIENCY_NOTICE,
            pb::LifeProficiencyNotice {
                status: OK,
                life_proficiency: Some(pb::LifeProficiency {
                    life_type: i32::try_from(self.prof.life_type).unwrap_or(1),
                    proficiency_value: self.prof.proficiency,
                }),
            }
            .encode_to_vec(),
        );
        if !self.achieves.is_empty() {
            out.push_notice(
                cmd::LIFE_ACHIEVE_NOTICE,
                pb::LifeAchieveNotice {
                    status: OK,
                    life_achieves: vec![life_achieve_to_pb(self.prof.life_type, &self.achieves)],
                }
                .encode_to_vec(),
            );
        }
    }
}

/// Credits quests that are not tied to a craft or a catch (eating, studying a skill).
pub(crate) async fn credit_life_signal_tx<R: LifeRepository>(
    tx: &mut R,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    life_type: u32,
    kind: u32,
    times: u32,
) -> Result<Option<LifeProgress>, StoreError> {
    let mut prof = tx.load_life_profession(player, life_type).await?;
    if credit_level_quests(tx, catalog, player, &mut prof, &[(kind, None)], times, 0).await? == 0 {
        return Ok(None);
    }
    let stored = tx.list_life_achieves_tx(player, life_type).await?;
    Ok(Some(LifeProgress {
        achieves: project_life_achieves(catalog, life_type, &stored),
        prof,
    }))
}

struct CraftSuccess {
    progress: crate::progress_engine::Delta,
    common: pb::LifeCommonResult,
    debits: InventoryDebits,
    grant: GrantOutcome,
    life: LifeProgress,
    due_skills: Vec<LifeSkillRow>,
    replayed: bool,
}

pub async fn settle_due_life_skills_tx<R: LifeRepository>(
    tx: &mut R,
    player: PlayerId,
    life_type: Option<u32>,
    now: i64,
) -> Result<Vec<LifeSkillRow>, StoreError> {
    let rows = match life_type {
        Some(lt) => tx.list_life_skills_tx(player, lt).await?,
        None => tx.list_all_studying_life_skills_tx(player).await?,
    };
    let mut completed = Vec::new();
    for mut row in rows {
        if row.studying_level > 0 && row.study_finish_time > 0 && now >= row.study_finish_time {
            row.level = row.studying_level;
            row.studying_level = 0;
            row.start_study_time = 0;
            row.study_finish_time = 0;
            tx.upsert_life_skill(player, &row).await?;
            completed.push(row);
        }
    }
    Ok(completed)
}

pub fn build_life_skill_level_up_notice(
    rows: &[LifeSkillRow],
) -> Option<pb::LifeSkillLevelUpNotice> {
    if rows.is_empty() {
        return None;
    }
    let mut by_type: BTreeMap<u32, Vec<pb::SingleLifeSkillInfo>> = BTreeMap::new();
    for r in rows {
        by_type
            .entry(r.life_type)
            .or_default()
            .push(pb::SingleLifeSkillInfo {
                skill_id: r.skill_id,
                lv: r.level,
                start_study_time: r.start_study_time,
            });
    }
    Some(pb::LifeSkillLevelUpNotice {
        status: OK,
        life_skills: by_type
            .into_iter()
            .map(|(lt, life_skill_info)| pb::LifeSkill {
                life_type: i32::try_from(lt).unwrap_or(1),
                life_skill_info,
            })
            .collect(),
        items: Vec::new(),
    })
}

fn craft_entropy_seed(
    player: PlayerId,
    request_key: &str,
    life_type: u32,
    recipe_id: u32,
    prof: u32,
) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for byte in player
        .0
        .to_le_bytes()
        .into_iter()
        .chain(life_type.to_le_bytes())
        .chain(recipe_id.to_le_bytes())
        .chain(prof.to_le_bytes())
        .chain(request_key.bytes())
    {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    lh_catalog::reward_entropy(h, 0)
}

/// Reads the learned skills the way the client previews them. Food durations and the event buff on
/// success rates are not covered; `eat_food_tx` reads the durations.
fn craft_bonus(
    life_type: u32,
    is_processing: bool,
    has_camp_fire: bool,
    skills: &Effect,
) -> CraftBonus {
    let finished = |effect: u32| if is_processing { None } else { Some(effect) };
    let (success, cut, returned, energy) = match life_type {
        1 if is_processing => (Effect::FOOD_PROCESSING_SUCCESS, None, None, None),
        1 => (
            Effect::COOKING_SUCCESS,
            Some(Effect::COOK_MATERIAL_CUT),
            None,
            None,
        ),
        3 => (
            Effect::MAKE_SUCCESS,
            Some(Effect::MAKE_MATERIAL_CUT),
            None,
            Some(Effect::MAKE_ENERGY_RESTORE),
        ),
        4 => (
            if is_processing {
                Effect::HANDICRAFT_PROCESSING_SUCCESS
            } else {
                Effect::HANDICRAFT_SUCCESS
            },
            finished(Effect::HANDICRAFT_MATERIAL_CUT),
            finished(Effect::HANDICRAFT_MATERIAL_RETURN),
            Some(Effect::HANDICRAFT_ENERGY_RESTORE),
        ),
        5 => (
            if is_processing {
                Effect::SPIN_PROCESSING_SUCCESS
            } else {
                Effect::SPIN_SUCCESS
            },
            finished(Effect::SPIN_MATERIAL_CUT),
            Some(Effect::SPIN_MATERIAL_RETURN),
            Some(Effect::SPIN_ENERGY_RESTORE),
        ),
        _ => return CraftBonus::default(),
    };
    let dish = life_type == 1 && !is_processing;
    let mut success_bps = skills.bps(success);
    if dish && has_camp_fire {
        success_bps += skills.bps(Effect::BONFIRE_SUCCESS);
    }
    CraftBonus {
        success_bps,
        material_cut: cut.map_or(0.0, |effect| skills.value(effect)),
        extra_product_bps: if dish {
            skills.bps(Effect::EXTRA_DISH)
        } else {
            0
        },
        return_bps: returned.map_or(0, |effect| skills.bps(effect)),
        return_count: returned.map_or(0, |effect| skills.return_count(effect)),
        restore_energy: energy.map_or(0, |effect| skills.amount(effect)),
    }
}

/// Learned skills of one profession as (skill, level).
pub(crate) async fn learned_skills_tx<R: LifeRepository>(
    tx: &mut R,
    player: PlayerId,
    life_type: u32,
) -> Result<Vec<(u32, u32)>, StoreError> {
    Ok(tx
        .list_life_skills_tx(player, life_type)
        .await?
        .into_iter()
        .filter(|skill| skill.level > 0)
        .map(|skill| (skill.skill_id, skill.level))
        .collect())
}

/// Starts the effect of an eaten food. Returns what changed: the effect it replaces, already ended,
/// and the new one. Several at once start one effect, as nothing in the game's data adds times up.
pub(crate) async fn eat_food_tx<R: LifeRepository>(
    tx: &mut R,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    item_id: u32,
    now: i64,
) -> Result<Vec<FoodEffect>, StoreError> {
    const COOKING: u32 = 1;
    let Some(food) = catalog.food_effect(item_id) else {
        return Ok(Vec::new());
    };
    let skills = learned_skills_tx(tx, player, COOKING).await?;
    let bonus = catalog
        .life_skill_effects(COOKING, &skills)
        .bps(Effect::FOOD_TIME);
    let eaten = FoodEffect {
        buff_id: food.buff_id,
        group: food.group,
        ends_at: now.saturating_add(food_effect_seconds(food.seconds, bonus)),
    };
    let mut running = tx.load_food_effects(player).await?;
    let replaced = start_food_effect(&mut running, eaten, now);
    tx.save_food_effects(player, &running, now).await?;
    // The client removes an effect whose time is over; it keeps one that is merely left out.
    let ended = replaced.map(|effect| FoodEffect {
        ends_at: now,
        ..effect
    });
    Ok(ended.into_iter().chain([eaten]).collect())
}

/// Starts or lengthens the effect of a potion.
pub(crate) async fn drink_potion_tx<R: LifeRepository>(
    tx: &mut R,
    player: PlayerId,
    item_id: u32,
    count: u32,
    now: i64,
) -> Result<Vec<FoodEffect>, StoreError> {
    let mut running = tx.load_potion_effects(player).await?;
    let drunk = lh_domain::potion::drink_potion(&mut running, item_id, count, now)
        .ok_or(StoreError::MissingConfig)?;
    tx.save_potion_effects(player, &running, now).await?;
    Ok(vec![drunk])
}

/// Food effects as the client reads them, at login and after eating.
pub fn food_effects_wire(
    clock: &dyn crate::ports::Clock,
    effects: &[FoodEffect],
) -> Vec<pb::PlayerBuff> {
    effects_wire(clock, pb::player_buff::BuffSystemType::Life, effects)
}

/// Potion effects as the client reads them: `GlobalBuff` ids, `BuffSystemType_GLOBAL`.
pub fn potion_effects_wire(
    clock: &dyn crate::ports::Clock,
    effects: &[FoodEffect],
) -> Vec<pb::PlayerBuff> {
    effects_wire(clock, pb::player_buff::BuffSystemType::Global, effects)
}

fn effects_wire(
    clock: &dyn crate::ports::Clock,
    system: pb::player_buff::BuffSystemType,
    effects: &[FoodEffect],
) -> Vec<pb::PlayerBuff> {
    if effects.is_empty() {
        return Vec::new();
    }
    vec![pb::PlayerBuff {
        system_type: system as i32,
        buff_lst: effects
            .iter()
            .map(|effect| pb::Buff {
                buff_id: effect.buff_id,
                end_time: clock.client_deadline(effect.ends_at),
            })
            .collect(),
    }]
}

async fn craft_recipe<S>(
    ctx: &CommandContext<'_, S>,
    life_type: u32,
    recipe_id: u32,
    has_camp_fire: bool,
) -> Result<CraftSuccess, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    let tpl = ctx
        .catalog
        .life_recipe(life_type, recipe_id)
        .ok_or(DomainError::MissingConfig)?;
    if tpl.kind == LifeRecipeKind::Malformed {
        return Err(DomainError::MissingConfig.into());
    }
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<CraftSuccess, ServiceError> = async {
        let payload = [
            life_type.to_le_bytes().as_slice(),
            recipe_id.to_le_bytes().as_slice(),
            &[u8::from(has_camp_fire)],
        ]
        .concat();
        if tx
            .claim(ctx.player, ctx.request_key, "craft_recipe", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let common: pb::LifeCommonResult = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            let prof = tx.load_life_profession(ctx.player, life_type).await?;
            return Ok(CraftSuccess {
                progress: Default::default(),
                common,
                debits: InventoryDebits::default(),
                grant: GrantOutcome::default(),
                life: LifeProgress {
                    prof,
                    achieves: Vec::new(),
                },
                due_skills: Vec::new(),
                replayed: true,
            });
        }
        let due_skills =
            settle_due_life_skills_tx(&mut tx, ctx.player, Some(life_type), now).await?;
        let mut prof = tx.load_life_profession(ctx.player, life_type).await?;
        if prof.level < tpl.need_level {
            return Err(DomainError::NotEligible.into());
        }
        if let Some(formula) = tpl.formula_item_id
            && !tx.owns_reward_item(ctx.player, formula).await?
            && !tx
                .knows_life_recipe(ctx.player, life_type, recipe_id)
                .await?
        {
            return Err(DomainError::NotEligible.into());
        }
        if tpl.kind == LifeRecipeKind::FormulaStaminaOnly
            && (tpl.stamina_id == 0 || tpl.stamina_count == 0)
        {
            return Err(DomainError::MissingConfig.into());
        }

        let skills = learned_skills_tx(&mut tx, ctx.player, life_type).await?;
        let bonus = craft_bonus(
            life_type,
            tpl.is_processing,
            has_camp_fire,
            &ctx.catalog.life_skill_effects(life_type, &skills),
        );
        let materials: Vec<(u32, u32)> = tpl
            .ingredients
            .iter()
            .filter(|&&(item_id, count)| item_id != 0 && count > 0)
            .map(|&(item_id, count)| (item_id, bonus.material_need(count)))
            .collect();
        let seed = craft_entropy_seed(
            ctx.player,
            ctx.request_key,
            life_type,
            recipe_id,
            prof.proficiency,
        );
        let outcome = evaluate_craft_outcome_v1(tpl.success_prob_bps, &bonus, &materials, seed);

        // Restored energy is taken off the cost, so a craft can become free but never pays energy.
        let restored = if outcome.is_success {
            bonus.restore_energy
        } else {
            0
        };
        let stamina_count = tpl.stamina_count.saturating_sub(restored);
        let stamina_cost =
            (tpl.stamina_id != 0 && stamina_count > 0).then_some((tpl.stamina_id, stamina_count));
        let mut delivery_items = Vec::new();
        if outcome.is_success {
            delivery_items.push(PendingChestItem {
                item_id: tpl.output_item_id,
                count: outcome.product_count,
                gear: None,
            });
        }
        for &(ret_id, ret_cnt) in &outcome.skill_return_items {
            if ret_id != 0 && ret_cnt > 0 {
                delivery_items.push(PendingChestItem {
                    item_id: ret_id,
                    count: ret_cnt,
                    gear: None,
                });
            }
        }
        for &(item_id, count) in &materials {
            debits
                .spend(&mut tx, ctx.player, item_id, i64::from(count))
                .await?;
        }
        let mut grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::LifeCraft {
                    life_type,
                    recipe_id,
                },
                trigger: CostTrigger::LifeCraft,
                delivery: if delivery_items.is_empty() {
                    Delivery::None
                } else {
                    Delivery::Inventory
                },
                cost: stamina_cost,
            },
            &delivery_items,
            &mut debits,
        )
        .await?;
        // If a returned ingredient also appeared in debits, avoid duplicate item entries in PACK_NOTICE.
        for &(ret_id, _) in &outcome.skill_return_items {
            debits.omit(ret_id);
        }
        let result_items = if outcome.is_success {
            grant.details.iter().take(1).cloned().collect()
        } else {
            Vec::new()
        };
        if !outcome.is_success {
            grant.details.clear();
        }
        let skill_return_items = outcome
            .skill_return_items
            .iter()
            .map(|&(item_id, num)| pb::BaseItem {
                item_id,
                num: i64::from(num),
            })
            .collect();

        let signals = if outcome.is_success {
            ctx.catalog
                .life_craft_signals(life_type, recipe_id, tpl.output_item_id)
        } else if life_type == 1 {
            vec![(COOKING_FAILED, None)]
        } else {
            Vec::new()
        };
        credit_level_quests(
            &mut tx,
            ctx.catalog,
            ctx.player,
            &mut prof,
            &signals,
            1,
            outcome.base_proficiency,
        )
        .await?;

        let mut events = Vec::new();
        if outcome.is_success {
            tx.increment_life_achieve(ctx.player, life_type, tpl.output_item_id, 1)
                .await?;
            events.push(ProgressEvent::ItemCrafted {
                profession: life_type,
                recipe_id,
                item_id: tpl.output_item_id,
                quantity: 1,
            });
        } else if life_type == 1 {
            events.push(ProgressEvent::CookingFailed);
        }
        let stored = tx.list_life_achieves_tx(ctx.player, life_type).await?;
        let achieves = project_life_achieves(ctx.catalog, life_type, &stored);
        let common = pb::LifeCommonResult {
            result_items,
            is_success: outcome.is_success,
            life_type: i32::try_from(life_type).unwrap_or(1),
            skill_return_items,
            is_lucky_return: outcome.is_lucky_return,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, common.encode_to_vec())
            .await?;
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        Ok(CraftSuccess {
            progress,
            common,
            debits,
            grant,
            life: LifeProgress { prof, achieves },
            due_skills,
            replayed: false,
        })
    }
    .await;
    finish(tx, res).await
}

fn wrap_craft_reply(
    catalog: &lh_catalog::Catalog,
    rsp_id: MsgId,
    res: Result<CraftSuccess, ServiceError>,
    encode_rsp: impl FnOnce(i32, Option<pb::LifeCommonResult>) -> Vec<u8>,
) -> HandlerOutput {
    match res {
        Ok(ok) => {
            let mut out = reply_bytes(rsp_id, OK, encode_rsp(OK, Some(ok.common)));
            if ok.replayed {
                return out;
            }
            ok.debits.push_with_grants(&mut out, catalog, ok.grant);
            if let Some(skill_notice) = build_life_skill_level_up_notice(&ok.due_skills) {
                out.push_notice(
                    cmd::LIFE_SKILL_LEVEL_UP_NOTICE,
                    skill_notice.encode_to_vec(),
                );
            }
            ok.life.publish(&mut out);
            crate::progress_engine::publish(&mut out, ok.progress);
            out
        }
        Err(err) => {
            let status = map_status(&err);
            reply_bytes(rsp_id, status, encode_rsp(status, None))
        }
    }
}

async fn handle_achieve_reward<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository,
{
    let req = pb::GetLifeAchievementRewardReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let lt = match validate_life_type(req.life_type) {
        Ok(v) => v,
        Err(e) => {
            let status = map_status(&ServiceError::Domain(e));
            return Ok(reply_bytes(
                cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
                status,
                pb::GetLifeAchievementRewardRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ));
        }
    };
    let Some(reward_id) = ctx.catalog.life_achieve_reward(lt, req.achieve_id) else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
            status,
            pb::GetLifeAchievementRewardRsp {
                status,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::GetLifeAchievementRewardRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if let Some(threshold) = ctx
            .catalog
            .achieve_row(req.achieve_id)
            .and_then(|row| row.get("count_param").and_then(Value::as_u64))
            .filter(|&count| count > 0)
        {
            let stored = tx.list_life_achieves_tx(ctx.player, lt).await?;
            let progress = project_life_achieves(ctx.catalog, lt, &stored)
                .into_iter()
                .find(|row| row.achieve_id == req.achieve_id)
                .ok_or(DomainError::NotEligible)?;
            if progress.rewarded {
                return Err(DomainError::AlreadyClaimed.into());
            }
            if u64::from(progress.count) < threshold {
                return Err(DomainError::NotEligible.into());
            }
        } else {
            return Err(DomainError::MissingConfig.into());
        }
        if !tx
            .mark_life_achieve_rewarded(ctx.player, lt, req.achieve_id)
            .await?
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        // The mark above and the items are one transaction. A reward that cannot be paid ends it
        // here and takes the mark back, although no reward in the game's data is like that.
        let items = resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
            .await?
            .ok_or(StoreError::MissingConfig)?;
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rewarded_ids = tx
            .list_life_achieves_tx(ctx.player, lt)
            .await?
            .into_iter()
            .filter(|a| a.rewarded)
            .map(|a| a.achieve_id)
            .collect();
        let rsp = pb::GetLifeAchievementRewardRsp {
            status: OK,
            items: grant.details.clone(),
            rewarded_achieve_ids: rewarded_ids,
        };
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(
                cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
                status,
                pb::GetLifeAchievementRewardRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_level_up<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository,
{
    let req =
        pb::LifeLeveUpReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let lt = match validate_life_type(req.life_type) {
        Ok(v) => v,
        Err(e) => {
            let status = map_status(&ServiceError::Domain(e));
            return Ok(reply_bytes(
                cmd::LIFE_LEVE_UP_RSP,
                status,
                pb::LifeLeveUpRsp {
                    status,
                    life_base_info: None,
                }
                .encode_to_vec(),
            ));
        }
    };
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<(pb::LifeLeveUpRsp, _), ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "life_level_up",
            &payload,
        )
        .await?
        {
            return Ok((rsp, Default::default()));
        }
        let mut prof = tx.load_life_profession(ctx.player, lt).await?;
        let (need_prof, cost_id, cost_cnt) = ctx
            .catalog
            .life_level_up_cost(lt, prof.level)
            .ok_or(DomainError::MaxLevelReached)?;
        let (new_lv, new_prof) = validate_life_level_up(prof.level, prof.proficiency, need_prof)?;
        if cost_id != 0 && cost_cnt > 0 {
            debits
                .spend(&mut tx, ctx.player, cost_id, i64::from(cost_cnt))
                .await?;
        }
        prof.level = new_lv;
        prof.proficiency = new_prof;
        tx.save_life_profession(ctx.player, &prof).await?;
        let rsp = pb::LifeLeveUpRsp {
            status: OK,
            life_base_info: Some(life_base_to_pb(&prof)),
        };
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, Vec::new()).await?;
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, progress)) => {
            let mut out = reply_bytes(cmd::LIFE_LEVE_UP_RSP, OK, rsp.encode_to_vec());
            debits.push_notice(&mut out, ctx.catalog);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::LIFE_LEVE_UP_RSP,
                status,
                pb::LifeLeveUpRsp {
                    status,
                    life_base_info: None,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_get_achieve<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository,
{
    let req = pb::GetLifeAchieveReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Ok(lt) = validate_life_type(req.life_type) else {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::GET_LIFE_ACHIEVE_RSP,
            status,
            pb::GetLifeAchieveRsp {
                status,
                life_achieve: None,
            }
            .encode_to_vec(),
        ));
    };
    let rows = ctx.store.list_life_achieves(ctx.player, lt).await?;
    let rows = project_life_achieves(ctx.catalog, lt, &rows);
    Ok(reply_bytes(
        cmd::GET_LIFE_ACHIEVE_RSP,
        OK,
        pb::GetLifeAchieveRsp {
            status: OK,
            life_achieve: Some(life_achieve_to_pb(lt, &rows)),
        }
        .encode_to_vec(),
    ))
}

async fn handle_skill_level_up<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    let req = pb::LifeSkillLevelUpReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let lt = match validate_life_type(req.life_type) {
        Ok(v) => v,
        Err(e) => {
            let status = map_status(&ServiceError::Domain(e));
            return Ok(reply_bytes(
                cmd::LIFE_SKILL_LEVEL_UP_RSP,
                status,
                pb::LifeSkillLevelUpRsp {
                    status,
                    is_force_study: req.is_force_study,
                    ..Default::default()
                }
                .encode_to_vec(),
            ));
        }
    };
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let mut life = None;
    let res: Result<
        (
            pb::LifeSkillLevelUpRsp,
            Vec<LifeSkillRow>,
            Option<crate::progress_engine::Delta>,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "life_skill_level_up",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, Vec::new(), None));
        }
        let mut progress = crate::progress_engine::Delta::default();
        let mut completed_skills =
            settle_due_life_skills_tx(&mut tx, ctx.player, Some(lt), now).await?;
        let prof = tx.load_life_profession(ctx.player, lt).await?;
        let existing = tx.list_life_skills_tx(ctx.player, lt).await?;
        if let Some(in_progress) = existing.iter().find(|s| s.studying_level > 0) {
            if in_progress.skill_id != req.skill_id || !req.is_force_study {
                return Err(DomainError::NotEligible.into());
            }
            let remaining = in_progress.study_finish_time.saturating_sub(now);
            let accel_cost = force_study_cost_v1(remaining);
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::LifeSkillStudy {
                        life_type: lt,
                        skill_id: req.skill_id,
                        level: in_progress.studying_level,
                    },
                    trigger: CostTrigger::LifeSkillStudy,
                    delivery: Delivery::None,
                    cost: (accel_cost > 0).then_some((ITEM_STARSTONE, accel_cost)),
                },
                &[],
                &mut debits,
            )
            .await?;
            let promoted = LifeSkillRow {
                life_type: lt,
                skill_id: req.skill_id,
                level: in_progress.studying_level,
                start_study_time: 0,
                studying_level: 0,
                study_finish_time: 0,
            };
            tx.upsert_life_skill(ctx.player, &promoted).await?;
            completed_skills.push(promoted);
        } else {
            let cur_row = existing.iter().find(|s| s.skill_id == req.skill_id);
            let cur = cur_row.map_or(0, |s| s.level);
            let next_lv = cur.saturating_add(1);
            let step = match ctx.catalog.life_skill_step(lt, req.skill_id, next_lv) {
                Some(s) => s,
                None if cur == 0 => return Err(DomainError::MissingConfig.into()),
                None => return Err(DomainError::MaxLevelReached.into()),
            };
            let validated_lv = validate_life_skill_upgrade(cur, step.need_life_level, prof.level)?;
            let mut total_costs = step.costs.clone();
            if req.is_force_study && step.need_time > 0 {
                let accel_cost = force_study_cost_v1(step.need_time);
                if accel_cost > 0 {
                    total_costs.push((ITEM_STARSTONE, accel_cost));
                }
            }
            let primary_cost = total_costs.first().copied().filter(|&(_, c)| c > 0);
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::LifeSkillStudy {
                        life_type: lt,
                        skill_id: req.skill_id,
                        level: validated_lv,
                    },
                    trigger: CostTrigger::LifeSkillStudy,
                    delivery: Delivery::None,
                    cost: primary_cost,
                },
                &[],
                &mut debits,
            )
            .await?;
            for &(cid, cnt) in total_costs.iter().skip(usize::from(primary_cost.is_some())) {
                if cid != 0 && cnt > 0 {
                    debits
                        .spend(&mut tx, ctx.player, cid, i64::from(cnt))
                        .await?;
                }
            }
            if step.need_time <= 0 || req.is_force_study {
                let updated = LifeSkillRow {
                    life_type: lt,
                    skill_id: req.skill_id,
                    level: validated_lv,
                    start_study_time: 0,
                    studying_level: 0,
                    study_finish_time: 0,
                };
                tx.upsert_life_skill(ctx.player, &updated).await?;
                completed_skills.push(updated);
            } else {
                // Separate effective learned level (`cur`) from active study target (`validated_lv`).
                let updated = LifeSkillRow {
                    life_type: lt,
                    skill_id: req.skill_id,
                    level: cur,
                    start_study_time: now,
                    studying_level: validated_lv,
                    study_finish_time: now.saturating_add(step.need_time),
                };
                tx.upsert_life_skill(ctx.player, &updated).await?;
            }
            progress =
                crate::progress_engine::report(&mut tx, ctx, ProgressEvent::LifeSkillUpgraded)
                    .await?;
            if let Some(kind) = skill_studied_condition(lt) {
                life = credit_life_signal_tx(&mut tx, ctx.catalog, ctx.player, lt, kind, 1).await?;
            }
        }
        let skills = tx.list_life_skills_tx(ctx.player, lt).await?;
        let rsp = pb::LifeSkillLevelUpRsp {
            status: OK,
            life_skills: Some(pb::LifeSkill {
                life_type: i32::try_from(lt).unwrap_or(1),
                life_skill_info: skills
                    .into_iter()
                    .map(|s| pb::SingleLifeSkillInfo {
                        skill_id: s.skill_id,
                        lv: s.level,
                        start_study_time: s.start_study_time,
                    })
                    .collect(),
            }),
            items: debits.details(ctx.catalog),
            is_force_study: req.is_force_study,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, completed_skills, Some(progress)))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, completed_skills, progress)) => {
            let mut out = reply_bytes(cmd::LIFE_SKILL_LEVEL_UP_RSP, OK, rsp.encode_to_vec());
            if let Some(progress) = progress {
                debits.push_notice(&mut out, ctx.catalog);
                if let Some(notice) = build_life_skill_level_up_notice(&completed_skills) {
                    out.push_notice(cmd::LIFE_SKILL_LEVEL_UP_NOTICE, notice.encode_to_vec());
                }
                if let Some(life) = &life {
                    life.publish(&mut out);
                }
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::LIFE_SKILL_LEVEL_UP_RSP,
                status,
                pb::LifeSkillLevelUpRsp {
                    status,
                    is_force_study: req.is_force_study,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_get_skills<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository,
{
    let req =
        pb::GetLifeSkillReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let Ok(lt) = validate_life_type(req.life_type) else {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::GET_LIFE_SKILL_RSP,
            status,
            pb::GetLifeSkillRsp {
                status,
                life_type: req.life_type,
                skill_info: Vec::new(),
            }
            .encode_to_vec(),
        ));
    };
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let res: Result<(Vec<LifeSkillRow>, Vec<LifeSkillRow>), ServiceError> = async {
        let completed = settle_due_life_skills_tx(&mut tx, ctx.player, Some(lt), now).await?;
        let rows = tx.list_life_skills_tx(ctx.player, lt).await?;
        Ok((rows, completed))
    }
    .await;
    let (rows, completed) = finish(tx, res).await?;
    let mut out = reply_bytes(
        cmd::GET_LIFE_SKILL_RSP,
        OK,
        pb::GetLifeSkillRsp {
            status: OK,
            life_type: req.life_type,
            skill_info: rows
                .into_iter()
                .map(|s| pb::SingleLifeSkillInfo {
                    skill_id: s.skill_id,
                    lv: s.level,
                    start_study_time: s.start_study_time,
                })
                .collect(),
        }
        .encode_to_vec(),
    );
    if let Some(notice) = build_life_skill_level_up_notice(&completed) {
        out.push_notice(cmd::LIFE_SKILL_LEVEL_UP_NOTICE, notice.encode_to_vec());
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct PreparedFishingCast {
    pub request_key: String,
    pub rsp: pb::FishingRsp,
    pub cost_time_secs: u32,
    pub pond_id: u32,
    pub bait_id: u32,
    pub fish_id: u32,
    pub fish_count: u32,
    /// Item and amount charged when the cast completes.
    pub energy: Option<(u32, u32)>,
}

pub enum FishingStartOutcome {
    Immediate(HandlerOutput),
    Pending(PreparedFishingCast),
}

/// Daytime is 6:00 to 18:00 on the game clock.
fn is_fishing_day(unix_seconds: i64) -> bool {
    let time = HostCivilTime::from_unix_millis(
        unix_seconds.saturating_mul(1_000),
        HostCivilTime::CN_OFFSET_SECS,
    );
    (6..18).contains(&time.game_hour)
}

fn fish_candidate(
    catalog: &lh_catalog::Catalog,
    row: &Value,
    level: u32,
    is_day: bool,
) -> Option<FishCandidate> {
    let number = |key: &str| row.get(key).and_then(Value::as_u64);
    let item_id = u32::try_from(number("item_i_d").or_else(|| number("i_d"))?).ok()?;
    // `ELifeDayType`: day (left out of the data), night, all day.
    let bites_now = match number("new_day_type").unwrap_or(0) {
        0 => is_day,
        1 => !is_day,
        _ => true,
    };
    if !bites_now
        || number("need_level").unwrap_or(1) > u64::from(level)
        || !catalog.item_is_released(item_id)
    {
        return None;
    }
    let min_size = row["min_size"].as_f64().unwrap_or(25.0) as f32;
    Some(FishCandidate {
        item_id,
        size_type: number("new_size_type").unwrap_or(0) as u32,
        is_junk: number("new_fish_classify_type") == Some(3),
        min_size,
        max_size: row["max_size"]
            .as_f64()
            .map_or(min_size, |size| size as f32),
    })
}

/// Skill that raises the odds of a size (`30400` small, `30500` medium, `30600` large) once learned.
fn learned_size_skill(bonus: &FishingBonus, size_type: u32) -> Option<u32> {
    let index = size_type.checked_sub(1)?;
    (*bonus.size_bps.get(index as usize)? > 0).then_some(30_400 + index * 100)
}

/// One line per stage. Lines that report a skill or a second fish only appear when that happened.
fn pick_fishing_events(
    events: &[FishingEvent],
    size_skill: Option<u32>,
    extra_catch: bool,
    entropy: u64,
) -> Vec<pb::FishingEventMsg> {
    let mut picks = Vec::new();
    for stage in 0..=2_u32 {
        let fits: Vec<_> = events
            .iter()
            .filter(|event| event.stage == stage)
            .filter(|event| match event.kind {
                FishingEvent::KIND_EXTRA_CATCH => extra_catch,
                FishingEvent::KIND_SKILL => size_skill.map(f64::from) == Some(event.param),
                _ => !(extra_catch && stage == 2),
            })
            .collect();
        if !fits.is_empty() {
            let roll = lh_catalog::reward_entropy(entropy, stage as usize);
            let event = fits[(roll % fits.len() as u64) as usize];
            picks.push(pb::FishingEventMsg {
                id: event.id,
                index: event.index,
            });
        }
    }
    picks
}

pub async fn prepare_fishing_cast<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<FishingStartOutcome, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    let req = pb::FishingReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    if req.is_cancel {
        return Ok(FishingStartOutcome::Immediate(reply_bytes(
            cmd::FISHING_RSP,
            OK,
            pb::FishingRsp {
                status: OK,
                is_cancel: true,
                fishing_event_result: None,
            }
            .encode_to_vec(),
        )));
    }
    if req.fishing_pond_id != 0
        && !ctx.catalog.rows("FishPond", "fish_pond").is_empty()
        && ctx.catalog.fish_pond_row(req.fishing_pond_id).is_none()
    {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(FishingStartOutcome::Immediate(reply_bytes(
            cmd::FISHING_RSP,
            status,
            pb::FishingRsp {
                status,
                is_cancel: false,
                fishing_event_result: None,
            }
            .encode_to_vec(),
        )));
    }
    let bait_id = req.fishing_box_id;
    let mut tx = ctx.store.begin().await?;
    let res: Result<FishingStartOutcome, ServiceError> = async {
        if let Some(cached) = replay::<pb::FishingRsp>(&mut tx, ctx.player, ctx.request_key).await?
        {
            return Ok(FishingStartOutcome::Immediate(reply_bytes(
                cmd::FISHING_RSP,
                cached.status,
                cached.encode_to_vec(),
            )));
        }
        if bait_id != 0 {
            if !ctx.catalog.item_is_released(bait_id) {
                return Err(StoreError::MissingConfig.into());
            }
            if tx.stackable_balance(ctx.player, bait_id).await? < 1 {
                return Err(DomainError::InsufficientItems.into());
            }
        }
        let prof = tx.load_life_profession(ctx.player, 2).await?;
        let energy = ctx.catalog.fishing_cast_cost(prof.level);
        if let Some((item, count)) = energy
            && tx.stackable_balance(ctx.player, item).await? < i64::from(count)
        {
            return Err(DomainError::InsufficientItems.into());
        }
        let skills = learned_skills_tx(&mut tx, ctx.player, 2).await?;
        let skills = ctx.catalog.life_skill_effects(2, &skills);
        let bonus = FishingBonus {
            success_bps: skills.bps(Effect::FISHING_SUCCESS),
            extra_catch_bps: skills.bps(Effect::EXTRA_CATCH),
            time_cut: skills.value(Effect::FISHING_TIME_CUT),
            size_bps: [0, 1, 2].map(|size| skills.bps(Effect::SMALL_FISH + size)),
        };
        let templates = ctx.catalog.fishing_all_infos();
        let is_day = is_fishing_day(ctx.clock.unix_seconds());
        let mut candidates: Vec<FishCandidate> = templates
            .iter()
            .filter_map(|row| fish_candidate(ctx.catalog, row, prof.level, is_day))
            .collect();
        if templates.is_empty() {
            candidates.push(FishCandidate {
                item_id: 5_023_046,
                size_type: 0,
                is_junk: false,
                min_size: 25.0,
                max_size: 53.0,
            });
        }
        let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        let caught =
            evaluate_fishing_cast_v1(&candidates, &bonus, seed).ok_or(DomainError::NotEligible)?;
        let fish_id = caught.fish.item_id;
        let cost_time = caught.seconds;
        // The skill line names the size skill that applies to this fish.
        let size_skill = learned_size_skill(&bonus, caught.fish.size_type);
        let rsp = pb::FishingRsp {
            status: OK,
            is_cancel: false,
            fishing_event_result: Some(pb::FishingEventResult {
                cost_endurance: energy.map_or(0, |(_, count)| count),
                fishing_event_list: pick_fishing_events(
                    &ctx.catalog.fishing_events(),
                    size_skill,
                    caught.lengths.len() > 1,
                    lh_catalog::reward_entropy(seed, 100),
                ),
                cost_time,
                fish_infos: caught
                    .lengths
                    .iter()
                    .map(|&length| pb::FishData {
                        id: fish_id,
                        length,
                    })
                    .collect(),
            }),
        };
        Ok(FishingStartOutcome::Pending(PreparedFishingCast {
            request_key: ctx.request_key.to_owned(),
            rsp,
            cost_time_secs: cost_time,
            pond_id: req.fishing_pond_id,
            bait_id,
            fish_id,
            fish_count: caught.lengths.len() as u32,
            energy,
        }))
    }
    .await;
    match finish(tx, res).await {
        Ok(outcome) => Ok(outcome),
        Err(err) => {
            let status = map_status(&err);
            Ok(FishingStartOutcome::Immediate(reply_bytes(
                cmd::FISHING_RSP,
                status,
                pb::FishingRsp {
                    status,
                    is_cancel: false,
                    fishing_event_result: None,
                }
                .encode_to_vec(),
            )))
        }
    }
}

pub async fn complete_fishing_cast<S>(
    ctx: &CommandContext<'_, S>,
    cast: PreparedFishingCast,
) -> Result<Vec<crate::ports::OutboundCommand>, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<
        (
            GrantOutcome,
            crate::progress_engine::Delta,
            LifeProgress,
            Vec<LifeSkillRow>,
        ),
        ServiceError,
    > = async {
        if tx.claim(ctx.player, &cast.request_key, "fish", b"").await?
            == MutationEffect::AlreadyApplied
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let due_skills = settle_due_life_skills_tx(&mut tx, ctx.player, Some(2), now).await?;
        let mut prof = tx.load_life_profession(ctx.player, 2).await?;
        if let Some((item, count)) = cast.energy {
            debits
                .spend(&mut tx, ctx.player, item, i64::from(count))
                .await?;
        }
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::Fishing {
                    pond_id: cast.pond_id,
                    fish_id: cast.fish_id,
                },
                trigger: CostTrigger::Fishing,
                delivery: Delivery::Inventory,
                cost: (cast.bait_id != 0).then_some((cast.bait_id, 1)),
            },
            &[PendingChestItem {
                item_id: cast.fish_id,
                count: cast.fish_count,
                gear: None,
            }],
            &mut debits,
        )
        .await?;
        let mut signals = ctx.catalog.fish_signals(cast.fish_id);
        signals.push((
            FISHING_TIME_OF_DAY,
            Some(if is_fishing_day(now) { 1 } else { 2 }),
        ));
        credit_level_quests(
            &mut tx,
            ctx.catalog,
            ctx.player,
            &mut prof,
            &signals,
            1,
            FISHING_BASE_PROFICIENCY,
        )
        .await?;
        let _ = tx
            .increment_life_achieve(ctx.player, 2, cast.fish_id, cast.fish_count)
            .await?;
        let stored = tx.list_life_achieves_tx(ctx.player, 2).await?;
        let achieves = project_life_achieves(ctx.catalog, 2, &stored);
        let events = vec![ProgressEvent::FishCaught {
            item_id: cast.fish_id,
            quantity: cast.fish_count,
        }];
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, &cast.request_key, events).await?;
        tx.save_action_receipt(ctx.player, &cast.request_key, cast.rsp.encode_to_vec())
            .await?;
        Ok((grant, progress, LifeProgress { prof, achieves }, due_skills))
    }
    .await;
    let (grant, progress, life, due_skills) = finish(tx, res).await?;
    let mut out = HandlerOutput::reply(crate::ports::OutboundCommand::message(
        cmd::FISHING_RSP,
        OK,
        &cast.rsp,
    ));
    out.push_notice(
        cmd::FISHING_RESULT_NOTICE,
        pb::FishingResultNotice {
            status: OK,
            items: grant.details.clone(),
        }
        .encode_to_vec(),
    );
    debits.push_with_grants(&mut out, ctx.catalog, grant);
    if let Some(notice) = build_life_skill_level_up_notice(&due_skills) {
        out.push_notice(cmd::LIFE_SKILL_LEVEL_UP_NOTICE, notice.encode_to_vec());
    }
    life.publish(&mut out);
    crate::progress_engine::publish(&mut out, progress);
    Ok(out.notices)
}

async fn handle_fishing<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + LifeReader,
    for<'a> S::Transaction<'a>: LifeRepository + ExplorationRepository,
{
    match prepare_fishing_cast(ctx, frame).await? {
        FishingStartOutcome::Immediate(out) => Ok(out),
        FishingStartOutcome::Pending(cast) => {
            let mut out = reply_bytes(cmd::FISHING_RSP, OK, cast.rsp.clone().encode_to_vec());
            let delayed = complete_fishing_cast(ctx, cast).await?;
            out.notices.extend(delayed);
            Ok(out)
        }
    }
}
