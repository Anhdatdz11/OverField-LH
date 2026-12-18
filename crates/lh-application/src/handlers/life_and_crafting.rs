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
    settlement::{SettlementReceiptRepository, replay, settle_in_tx},
};
use lh_catalog::LifeRecipeKind;
use lh_domain::progress_fact::ProgressEvent;
use lh_domain::{
    DomainError,
    life::{
        evaluate_craft_outcome_v1, force_study_cost_v1, validate_life_level_up,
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
    // Schema v3 stores completed crafts by output ID. Publish progress under the catalog condition IDs.
    let mut projected = BTreeMap::<u32, LifeAchieveRow>::new();
    for row in stored {
        let mut ids = catalog.life_craft_achievement_ids(life_type, row.achieve_id);
        if ids.is_empty() && catalog.achieve_row(row.achieve_id).is_some() {
            ids.push(row.achieve_id);
        }
        for id in ids {
            let entry = projected.entry(id).or_insert(LifeAchieveRow {
                life_type,
                achieve_id: id,
                count: 0,
                rewarded: false,
            });
            entry.count = entry.count.max(row.count);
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

struct CraftSuccess {
    progress: crate::progress_engine::Delta,
    life_type: u32,
    common: pb::LifeCommonResult,
    debits: InventoryDebits,
    grant: GrantOutcome,
    prof: LifeProfessionRow,
    achieves: Vec<LifeAchieveRow>,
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
                life_type,
                common,
                debits: InventoryDebits::default(),
                grant: GrantOutcome::default(),
                prof,
                achieves: Vec::new(),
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

        let effective_skills: Vec<(u32, u32)> = tx
            .list_life_skills_tx(ctx.player, life_type)
            .await?
            .into_iter()
            .filter(|s| s.level > 0)
            .map(|s| (s.skill_id, s.level))
            .collect();
        let seed = craft_entropy_seed(
            ctx.player,
            ctx.request_key,
            life_type,
            recipe_id,
            prof.proficiency,
        );
        let outcome = evaluate_craft_outcome_v1(
            life_type,
            tpl.success_prob_bps,
            has_camp_fire,
            &effective_skills,
            &tpl.ingredients,
            seed,
        );

        let stamina_cost = (tpl.stamina_id != 0 && tpl.stamina_count > 0)
            .then_some((tpl.stamina_id, tpl.stamina_count));
        let mut delivery_items = Vec::new();
        if outcome.is_success {
            delivery_items.push(PendingChestItem {
                item_id: tpl.output_item_id,
                count: 1,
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
        for &(item_id, count) in &tpl.ingredients {
            if item_id != 0 && count > 0 {
                debits
                    .spend(&mut tx, ctx.player, item_id, i64::from(count))
                    .await?;
            }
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

        prof.proficiency = prof.proficiency.saturating_add(outcome.proficiency_gain);
        tx.save_life_profession(ctx.player, &prof).await?;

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
        }
        events.extend(
            tpl.ingredients
                .iter()
                .chain(std::iter::once(&(tpl.stamina_id, tpl.stamina_count)))
                .filter(|&&(item_id, quantity)| item_id != 0 && quantity > 0)
                .map(|&(item_id, quantity)| ProgressEvent::ItemSpent { item_id, quantity }),
        );
        let stored = tx.list_life_achieves_tx(ctx.player, life_type).await?;
        let achieves = if outcome.is_success {
            project_life_achieves(ctx.catalog, life_type, &stored)
        } else {
            Vec::new()
        };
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
            life_type,
            common,
            debits,
            grant,
            prof,
            achieves,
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
            out.push_notice(
                cmd::LIFE_PROFICIENCY_NOTICE,
                pb::LifeProficiencyNotice {
                    status: OK,
                    life_proficiency: Some(pb::LifeProficiency {
                        life_type: i32::try_from(ok.life_type).unwrap_or(1),
                        proficiency_value: ok.prof.proficiency,
                    }),
                }
                .encode_to_vec(),
            );
            if !ok.achieves.is_empty() {
                out.push_notice(
                    cmd::LIFE_ACHIEVE_NOTICE,
                    pb::LifeAchieveNotice {
                        status: OK,
                        life_achieves: vec![life_achieve_to_pb(ok.life_type, &ok.achieves)],
                    }
                    .encode_to_vec(),
                );
            }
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
    let res: Result<(pb::GetLifeAchievementRewardRsp, GrantOutcome), ServiceError> = async {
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
        let pairs = resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
            .await?
            .unwrap_or_default();
        let grant = if pairs.is_empty() {
            GrantOutcome::default()
        } else {
            grant_items(&mut tx, ctx.catalog, ctx.player, &pairs).await?
        };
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
        Ok((rsp, grant))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant)) => {
            let mut out = reply_bytes(
                cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
                OK,
                rsp.encode_to_vec(),
            );
            push_grant_notices(&mut out, &grant);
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
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<pb::LifeBaseInfo, ServiceError> = async {
        let mut prof = tx.load_life_profession(ctx.player, lt).await?;
        let next_lv = prof.level.saturating_add(1);
        let (need_prof, cost_id, cost_cnt) = ctx
            .catalog
            .life_level_info(lt, next_lv)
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
        Ok(life_base_to_pb(&prof))
    }
    .await;
    match finish(tx, res).await {
        Ok(info) => {
            let mut out = reply_bytes(
                cmd::LIFE_LEVE_UP_RSP,
                OK,
                pb::LifeLeveUpRsp {
                    status: OK,
                    life_base_info: Some(info),
                }
                .encode_to_vec(),
            );
            debits.push_notice(&mut out, ctx.catalog);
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
    let res: Result<(pb::LifeSkillLevelUpRsp, Vec<LifeSkillRow>, bool), ServiceError> = async {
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
            return Ok((rsp, Vec::new(), true));
        }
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
        Ok((rsp, completed_skills, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, completed_skills, replayed)) => {
            let mut out = reply_bytes(cmd::LIFE_SKILL_LEVEL_UP_RSP, OK, rsp.encode_to_vec());
            if !replayed {
                debits.push_notice(&mut out, ctx.catalog);
                if let Some(notice) = build_life_skill_level_up_notice(&completed_skills) {
                    out.push_notice(cmd::LIFE_SKILL_LEVEL_UP_NOTICE, notice.encode_to_vec());
                }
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
}

pub enum FishingStartOutcome {
    Immediate(HandlerOutput),
    Pending(PreparedFishingCast),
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
        let templates = ctx.catalog.fishing_all_infos();
        let candidates: Vec<(u32, f32)> = templates
            .iter()
            .filter_map(|row| {
                let item = u32::try_from(row.get("item_i_d").or_else(|| row.get("i_d"))?.as_u64()?)
                    .ok()?;
                let need = row["need_level"].as_u64().unwrap_or(1);
                let min_sz = row["min_size"].as_f64().unwrap_or(25.0) as f32;
                (need <= u64::from(prof.level) && ctx.catalog.item_is_released(item))
                    .then_some((item, min_sz))
            })
            .collect();
        // LocalRules FishingResultV1 (L): weighted pool inside level-eligible pond fish.
        let roll = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        let (fish_id, fish_length) = if templates.is_empty() {
            (5_023_046, 25.0_f32)
        } else {
            let slots = candidates.len();
            if slots == 0 {
                return Err(DomainError::NotEligible.into());
            }
            candidates[(roll % slots as u64) as usize]
        };
        let cost_time = 5_u32 + u32::try_from((roll >> 16) % 8).unwrap_or(0);
        let events = ctx.catalog.fishing_event_entries();
        let fishing_event_list = if events.is_empty() {
            Vec::new()
        } else {
            let mid_start = 1.min(events.len().saturating_sub(1));
            let mid_end = events.len().saturating_sub(1).max(mid_start);
            let mid_idx = mid_start
                + usize::try_from(
                    (roll >> 24) % u64::try_from((mid_end - mid_start).max(1)).unwrap_or(1),
                )
                .unwrap_or(0);
            let mut picks = Vec::new();
            for (slot_i, &(id, max_idx, _)) in
                [events[0], events[mid_idx], events[events.len() - 1]]
                    .iter()
                    .enumerate()
            {
                let max_i = max_idx.max(1);
                let idx =
                    1 + u32::try_from((roll >> (32 + slot_i * 4)) % u64::from(max_i)).unwrap_or(0);
                picks.push(pb::FishingEventMsg { id, index: idx });
            }
            picks.dedup_by_key(|m| m.id);
            picks
        };
        let rsp = pb::FishingRsp {
            status: OK,
            is_cancel: false,
            fishing_event_result: Some(pb::FishingEventResult {
                cost_endurance: 1,
                fishing_event_list,
                cost_time,
                fish_infos: vec![pb::FishData {
                    id: fish_id,
                    length: fish_length,
                }],
            }),
        };
        Ok(FishingStartOutcome::Pending(PreparedFishingCast {
            request_key: ctx.request_key.to_owned(),
            rsp,
            cost_time_secs: cost_time,
            pond_id: req.fishing_pond_id,
            bait_id,
            fish_id,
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
    #[expect(clippy::type_complexity)]
    let res: Result<
        (
            GrantOutcome,
            crate::progress_engine::Delta,
            LifeProfessionRow,
            Vec<LifeAchieveRow>,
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
                count: 1,
                gear: None,
            }],
            &mut debits,
        )
        .await?;
        prof.proficiency = prof.proficiency.saturating_add(5);
        tx.save_life_profession(ctx.player, &prof).await?;
        let _ = tx
            .increment_life_achieve(ctx.player, 2, cast.fish_id, 1)
            .await?;
        let stored = tx.list_life_achieves_tx(ctx.player, 2).await?;
        let achieves = project_life_achieves(ctx.catalog, 2, &stored);
        let progress = crate::progress_engine::consume(
            &mut tx,
            ctx,
            &cast.request_key,
            vec![ProgressEvent::FishCaught {
                item_id: cast.fish_id,
                quantity: 1,
            }],
        )
        .await?;
        tx.save_action_receipt(ctx.player, &cast.request_key, cast.rsp.encode_to_vec())
            .await?;
        Ok((grant, progress, prof, achieves, due_skills))
    }
    .await;
    let (grant, progress, prof, achieves, due_skills) = finish(tx, res).await?;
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
    out.push_notice(
        cmd::LIFE_PROFICIENCY_NOTICE,
        pb::LifeProficiencyNotice {
            status: OK,
            life_proficiency: Some(pb::LifeProficiency {
                life_type: 2,
                proficiency_value: prof.proficiency,
            }),
        }
        .encode_to_vec(),
    );
    if !achieves.is_empty() {
        out.push_notice(
            cmd::LIFE_ACHIEVE_NOTICE,
            pb::LifeAchieveNotice {
                status: OK,
                life_achieves: vec![life_achieve_to_pb(2, &achieves)],
            }
            .encode_to_vec(),
        );
    }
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
