use crate::handlers::item_ops::resolve_reward;
use crate::{
    MutationEffect, ServiceError,
    equipment::armor_slots,
    finish,
    handlers::item_ops::{
        BAD_REQ, BatchInventoryRepository, GrantOutcome, ITEM_GOLD, InventoryDebits, OK,
        gear_to_armor, gear_to_item_detail, gear_to_poster, gear_to_weapon, grant_items,
        map_status, push_grant_notices, push_pack_notice, spend_stackable,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, OutboundCommand, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    progress_engine::report,
    settlement::{SettlementReceiptRepository, record, recorded},
    state::{Character, Equipment, EquipmentItem, Gear},
};
use lh_domain::{
    DomainError,
    character::{apply_character_exp, validate_disassemble_batch, validate_team},
    economy::parse_currency_pair,
    progress_fact::ProgressEvent,
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

pub struct CharacterAndEquipment;

#[derive(Clone, Debug)]
pub struct CharacterAchieveClaimState {
    pub is_unlocked_payment: bool,
    pub rewarded_indices: Vec<u32>,
    pub rewarded_badges: Vec<u32>,
    pub achieves: Vec<(u32, u64, bool)>,
}

pub trait CharacterEquipmentReader: Sync {
    fn list_gear_by_category(
        &self,
        player: PlayerId,
        category: &str,
    ) -> impl Future<Output = Result<Vec<Gear>, StoreError>> + Send;

    fn list_equipped_gear(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<Gear>, StoreError>> + Send;

    fn character_achieve_state(
        &self,
        player: PlayerId,
        character_id: u32,
        achieve_ids: &[u32],
    ) -> impl Future<Output = Result<CharacterAchieveClaimState, StoreError>> + Send;
}

pub trait CharacterEquipmentRepository:
    BatchInventoryRepository
    + crate::handlers::progression::ProgressionRepository
    + SettlementReceiptRepository
{
    fn load_character(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> impl Future<Output = Result<Option<Character>, StoreError>> + Send;

    fn list_owned_character_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;

    fn update_character_level(
        &mut self,
        player: PlayerId,
        character_id: u32,
        level: u32,
        exp: u32,
        max_level: u32,
        star: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn upsert_character_skill(
        &mut self,
        player: PlayerId,
        character_id: u32,
        skill_id: u32,
        level: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn set_character_gather_weapon(
        &mut self,
        player: PlayerId,
        character_id: u32,
        weapon_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_all_gear_map(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeMap<u32, Gear>, StoreError>> + Send;

    fn save_equipment_preset(
        &mut self,
        player: PlayerId,
        character_id: u32,
        preset: &Equipment,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn set_active_equipment_preset(
        &mut self,
        player: PlayerId,
        character_id: u32,
        preset_index: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn set_gear_wearer(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        wearer: Option<u32>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn clear_preset_item_references(
        &mut self,
        player: PlayerId,
        exclude_char: u32,
        instance_ids: &[u32],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn update_gear_stats_and_rank(
        &mut self,
        player: PlayerId,
        instance_id: u32,
        rank: u32,
        locked: bool,
        main_stats: &Value,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn delete_gear_instances(
        &mut self,
        player: PlayerId,
        instance_ids: &[u32],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn has_poster_illustration_claim(
        &mut self,
        player: PlayerId,
        illustration_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn insert_poster_illustration_claim(
        &mut self,
        player: PlayerId,
        illustration_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The first member of the team in use.
    fn active_captain(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn save_active_team(
        &mut self,
        player: PlayerId,
        character_ids: &[u32],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Level and weapon of an inscription the player owns.
    fn load_weapon_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
    ) -> impl Future<Output = Result<Option<(u32, Option<u32>)>, StoreError>> + Send;

    fn upsert_weapon_inscription(
        &mut self,
        player: PlayerId,
        inscription_id: u32,
        level: u32,
        weapon_instance_id: Option<u32>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn clear_weapon_inscription(
        &mut self,
        player: PlayerId,
        weapon_instance_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn insert_character_achieve_claim(
        &mut self,
        player: PlayerId,
        character_id: u32,
        kind: &str,
        claim_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn is_achieve_finished_tx(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn character_achieve_claims_tx(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> impl Future<Output = Result<(Vec<u32>, Vec<u32>), StoreError>> + Send;

    fn set_day0_profile_defaults(
        &mut self,
        player: PlayerId,
        head_id: u32,
        phone_background_id: u32,
        phone_case_id: u32,
        create_time_epoch: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for CharacterAndEquipment
where
    S: UnitOfWork + CharacterEquipmentReader,
    for<'a> S::Transaction<'a>: CharacterEquipmentRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::CHARACTER_SKILL_LEVEL_UP_REQ,
        cmd::CHARACTER_STAR_UP_REQ,
        cmd::CHARACTER_LEVEL_UP_REQ,
        cmd::CHARACTER_LEVEL_BREAK_REQ,
        cmd::GET_WEAPON_REQ,
        cmd::GET_ARMOR_REQ,
        cmd::GET_POSTER_REQ,
        cmd::GET_ALL_CHARACTER_EQUIP_REQ,
        cmd::CHARACTER_EQUIP_UPDATE_REQ,
        cmd::CHARACTER_EQUIP_PRESET_SWITCH_REQ,
        cmd::POSTER_STAR_UP_REQ,
        cmd::POSTER_ILLUSTRATION_REWARD_REQ,
        cmd::LOCK_EQUIP_REQ,
        cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ,
        cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_REQ,
        cmd::GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_REQ,
        cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_REQ,
        cmd::UPDATE_TEAM_REQ,
        cmd::WEAPON_INSCRIPTION_INLAID_REQ,
        cmd::WEAPON_INSCRIPTION_REMOVE_REQ,
        cmd::CHARACTER_GATHER_WEAPON_UPDATE_REQ,
        cmd::EQUIP_DISASSEMBLE_REQ,
        cmd::WEAPON_STRENGTH_REQ,
        cmd::ARMOR_STRENGTH_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::CHARACTER_SKILL_LEVEL_UP_REQ => {
                let req: pb::CharacterSkillLevelUpReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_skill_up", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let ch = tx
                            .load_character(ctx.player, req.char_id)
                            .await?
                            .ok_or(DomainError::CharacterNotFound)?;
                        let lv = ch
                            .skills
                            .iter()
                            .find(|s| s.skill_id == req.skill_id)
                            .map_or(1, |s| s.level);
                        return Ok((
                            pb::CharacterSkill {
                                skill_id: req.skill_id,
                                skill_level: lv,
                            },
                            Vec::new(),
                            Default::default(),
                        ));
                    }
                    let ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let cur_lv = ch
                        .skills
                        .iter()
                        .find(|s| s.skill_id == req.skill_id)
                        .map(|s| s.level)
                        .ok_or(StoreError::MissingConfig)?;
                    let costs = ctx
                        .catalog
                        .spell_level_cost(req.skill_id, cur_lv)
                        .ok_or(DomainError::MaxLevelReached)?;
                    let mut updated_items = Vec::new();
                    for (item_id, cost) in costs {
                        let rem =
                            spend_stackable(&mut tx, ctx.player, item_id, i64::from(cost)).await?;
                        updated_items.push(crate::handlers::item_ops::stack_detail(
                            ctx.catalog,
                            item_id,
                            rem,
                        ));
                    }
                    let new_lv = cur_lv.saturating_add(1);
                    tx.upsert_character_skill(ctx.player, req.char_id, req.skill_id, new_lv)
                        .await?;
                    let progress = report(
                        &mut tx,
                        ctx,
                        ProgressEvent::SkillUpgraded {
                            ultimate: ctx.catalog.skill_is_ultimate(req.skill_id) == Some(true),
                        },
                    )
                    .await?;
                    Ok((
                        pb::CharacterSkill {
                            skill_id: req.skill_id,
                            skill_level: new_lv,
                        },
                        updated_items,
                        progress,
                    ))
                }
                .await;
                match finish(tx, res).await {
                    Ok((skill, items, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_SKILL_LEVEL_UP_RSP,
                            OK,
                            &pb::CharacterSkillLevelUpRsp {
                                status: OK,
                                char_id: req.char_id,
                                items: Vec::new(),
                                skill: Some(skill),
                            },
                        ));
                        push_pack_notice(&mut out, items, false);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code =
                            if matches!(e, ServiceError::Domain(DomainError::MaxLevelReached)) {
                                pb::StatusCode::CharacterSkillLvIsMax as i32
                            } else {
                                map_status(&e)
                            };
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_SKILL_LEVEL_UP_RSP,
                            code,
                            &pb::CharacterSkillLevelUpRsp {
                                status: code,
                                char_id: req.char_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::CHARACTER_STAR_UP_REQ => {
                let req: pb::CharacterStarUpReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_star_up", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let ch = tx
                            .load_character(ctx.player, req.char_id)
                            .await?
                            .ok_or(DomainError::CharacterNotFound)?;
                        return Ok((
                            ch.star,
                            Vec::new(),
                            crate::progress_engine::Delta::default(),
                        ));
                    }
                    let ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let next_star = ch.star.saturating_add(1);
                    let (frag_id, frag_num) = ctx
                        .catalog
                        .character_star_cost(req.char_id, next_star)
                        .ok_or(DomainError::MaxLevelReached)?;
                    let rem_frag =
                        spend_stackable(&mut tx, ctx.player, frag_id, i64::from(frag_num)).await?;
                    let mut items = vec![crate::handlers::item_ops::stack_detail(
                        ctx.catalog,
                        frag_id,
                        rem_frag,
                    )];
                    if let Some((cur_id, cur_cost)) = ctx
                        .catalog
                        .global_config_str("UpgradeStarNeedItem")
                        .and_then(parse_currency_pair)
                    {
                        let rem = spend_stackable(&mut tx, ctx.player, cur_id, cur_cost).await?;
                        items.push(crate::handlers::item_ops::stack_detail(
                            ctx.catalog,
                            cur_id,
                            rem,
                        ));
                    }
                    tx.update_character_level(
                        ctx.player,
                        req.char_id,
                        ch.level,
                        ch.exp,
                        ch.max_level,
                        next_star,
                    )
                    .await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![ProgressEvent::CharacterGrowthUpdated {
                            character_id: req.char_id,
                        }],
                    )
                    .await?;
                    Ok((next_star, items, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((star, items, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_STAR_UP_RSP,
                            OK,
                            &pb::CharacterStarUpRsp {
                                status: OK,
                                char_id: req.char_id,
                                star,
                                items: Vec::new(),
                            },
                        ));
                        push_pack_notice(&mut out, items, false);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_STAR_UP_RSP,
                            code,
                            &pb::CharacterStarUpRsp {
                                status: code,
                                char_id: req.char_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::CHARACTER_LEVEL_UP_REQ => {
                let req: pb::CharacterLevelUpReq = decode(frame.payload)?;
                let book_ids = ctx
                    .catalog
                    .global_config_str_list("CharacterLevelUpNeedItem");
                if req.nums.is_empty()
                    || req.nums.len() > book_ids.len().max(3)
                    || req.nums.iter().any(|&n| n < 0)
                    || req.nums.iter().all(|&n| n == 0)
                {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHARACTER_LEVEL_UP_RSP,
                        BAD_REQ,
                        &pb::CharacterLevelUpRsp {
                            status: BAD_REQ,
                            char_id: req.char_id,
                            ..Default::default()
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_level_up", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let ch = tx
                            .load_character(ctx.player, req.char_id)
                            .await?
                            .ok_or(DomainError::CharacterNotFound)?;
                        return Ok((ch.level, ch.exp, crate::progress_engine::Delta::default()));
                    }
                    let ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                    let mut total_exp = 0_u64;
                    let mut book_spends = Vec::new();
                    for (idx, &count) in req.nums.iter().enumerate() {
                        if count == 0 {
                            continue;
                        }
                        let item_id = book_ids
                            .get(idx)
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(190 + idx as u32);
                        let per_book = ctx
                            .catalog
                            .item_relate_id(item_id)
                            .ok_or(StoreError::MissingConfig)?;
                        total_exp = total_exp.saturating_add(u64::from(per_book) * count as u64);
                        book_spends.push((item_id, count));
                    }
                    let (new_lv, new_exp, gold_cost) = apply_character_exp(
                        ch.level,
                        ch.exp,
                        ch.max_level,
                        player_lv,
                        total_exp,
                        |lv| ctx.catalog.character_level_tier(req.char_id, lv),
                    )?;
                    for (item_id, count) in book_spends {
                        debits.spend(&mut tx, ctx.player, item_id, count).await?;
                    }
                    debits
                        .spend(&mut tx, ctx.player, ITEM_GOLD, gold_cost)
                        .await?;
                    tx.update_character_level(
                        ctx.player,
                        req.char_id,
                        new_lv,
                        new_exp,
                        ch.max_level,
                        ch.star,
                    )
                    .await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![ProgressEvent::CharacterGrowthUpdated {
                            character_id: req.char_id,
                        }],
                    )
                    .await?;
                    Ok((new_lv, new_exp, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((level, exp, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_LEVEL_UP_RSP,
                            OK,
                            &pb::CharacterLevelUpRsp {
                                status: OK,
                                char_id: req.char_id,
                                level,
                                exp,
                            },
                        ));
                        debits.push_notice(&mut out, ctx.catalog);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_LEVEL_UP_RSP,
                            code,
                            &pb::CharacterLevelUpRsp {
                                status: code,
                                char_id: req.char_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::CHARACTER_LEVEL_BREAK_REQ => {
                let req: pb::CharacterLevelBreakReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_level_break", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let ch = tx
                            .load_character(ctx.player, req.char_id)
                            .await?
                            .ok_or(DomainError::CharacterNotFound)?;
                        return Ok((ch.level, ch.exp, ch.max_level, Default::default()));
                    }
                    let ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    if ch.level < ch.max_level {
                        return Err(DomainError::NotEligible.into());
                    }
                    let (next_max, costs) = ctx
                        .catalog
                        .character_level_break_tier(req.char_id, ch.max_level)
                        .ok_or(DomainError::MaxLevelReached)?;
                    for (item_id, cost) in costs {
                        debits
                            .spend(&mut tx, ctx.player, item_id, i64::from(cost))
                            .await?;
                    }
                    tx.update_character_level(
                        ctx.player,
                        req.char_id,
                        ch.level,
                        ch.exp,
                        next_max,
                        ch.star,
                    )
                    .await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![
                            ProgressEvent::CharacterBroke,
                            ProgressEvent::CharacterGrowthUpdated {
                                character_id: req.char_id,
                            },
                        ],
                    )
                    .await?;
                    Ok((ch.level, ch.exp, next_max, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((level, exp, max_level, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_LEVEL_BREAK_RSP,
                            OK,
                            &pb::CharacterLevelBreakRsp {
                                status: OK,
                                char_id: req.char_id,
                                level,
                                exp,
                                max_level,
                            },
                        ));
                        debits.push_notice(&mut out, ctx.catalog);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_LEVEL_BREAK_RSP,
                            code,
                            &pb::CharacterLevelBreakRsp {
                                status: code,
                                char_id: req.char_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::GET_WEAPON_REQ => {
                let req: pb::GetWeaponReq = decode(frame.payload)?;
                let all = ctx
                    .store
                    .list_gear_by_category(ctx.player, "weapon")
                    .await?;
                let filtered: Vec<_> = all
                    .into_iter()
                    .filter(|g| {
                        req.weapon_system_type == 0
                            || ctx.catalog.weapon_system_type(g.config_id)
                                == Some(req.weapon_system_type as u32)
                    })
                    .collect();
                let (slice, total_num, end_index) =
                    paginate(&filtered, req.start_index, req.end_index);
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_WEAPON_RSP,
                    OK,
                    &pb::GetWeaponRsp {
                        status: OK,
                        weapons: slice.iter().map(gear_to_weapon).collect(),
                        total_num,
                        end_index,
                    },
                )))
            }
            cmd::GET_ARMOR_REQ => {
                let req: pb::GetArmorReq = decode(frame.payload)?;
                let all = ctx.store.list_gear_by_category(ctx.player, "armor").await?;
                let filtered: Vec<_> = all
                    .into_iter()
                    .filter(|g| {
                        req.weapon_system_type == 0
                            || ctx.catalog.armor_row(g.config_id).and_then(|r| {
                                r.get("new_weapon_system_type").and_then(Value::as_i64)
                            }) == Some(i64::from(req.weapon_system_type))
                    })
                    .collect();
                let (slice, total_num, end_index) =
                    paginate(&filtered, req.start_index, req.end_index);
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_ARMOR_RSP,
                    OK,
                    &pb::GetArmorRsp {
                        status: OK,
                        armors: slice.iter().map(gear_to_armor).collect(),
                        total_num,
                        end_index,
                    },
                )))
            }
            cmd::GET_POSTER_REQ => {
                let req: pb::GetPosterReq = decode(frame.payload)?;
                let all = ctx
                    .store
                    .list_gear_by_category(ctx.player, "poster")
                    .await?;
                let (slice, total_num, end_index) = paginate(&all, req.start_index, req.end_index);
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_POSTER_RSP,
                    OK,
                    &pb::GetPosterRsp {
                        status: OK,
                        posters: slice.iter().map(gear_to_poster).collect(),
                        total_num,
                        end_index,
                    },
                )))
            }
            cmd::GET_ALL_CHARACTER_EQUIP_REQ => {
                let _: pb::GetAllCharacterEquipReq = decode(frame.payload)?;
                let equipped = ctx.store.list_equipped_gear(ctx.player).await?;
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_ALL_CHARACTER_EQUIP_RSP,
                    OK,
                    &pb::GetAllCharacterEquipRsp {
                        status: OK,
                        items: equipped.iter().map(gear_to_item_detail).collect(),
                    },
                )))
            }
            cmd::CHARACTER_EQUIP_UPDATE_REQ => {
                let req: pb::CharacterEquipUpdateReq = decode(frame.payload)?;
                let max_presets = ctx
                    .catalog
                    .global_config_u32("Player_Equip_Max_Count")
                    .unwrap_or(3);
                let Some(wire_preset) = req.equipment_preset.clone() else {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHARACTER_EQUIP_UPDATE_RSP,
                        BAD_REQ,
                        &pb::CharacterEquipUpdateRsp {
                            status: BAD_REQ,
                            ..Default::default()
                        },
                    )));
                };
                if wire_preset.preset_index >= max_presets {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHARACTER_EQUIP_UPDATE_RSP,
                        BAD_REQ,
                        &pb::CharacterEquipUpdateRsp {
                            status: BAD_REQ,
                            ..Default::default()
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "char_equip_update",
                        &payload,
                    )
                    .await?
                    {
                        return Ok((rsp, Default::default()));
                    }
                    let mut ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let gear_map = tx.load_all_gear_map(ctx.player).await?;
                    let gear_refs: BTreeMap<u32, &Gear> =
                        gear_map.iter().map(|(&id, g)| (id, g)).collect();
                    let char_wep_sys = ctx
                        .catalog
                        .character_row(req.char_id)
                        .and_then(|r| r.get("new_weapon_system_type").and_then(Value::as_u64))
                        .and_then(|v| u32::try_from(v).ok());
                    let weapon_id = (wire_preset.weapon != 0).then_some(wire_preset.weapon);
                    if let Some(wid) = weapon_id {
                        let w = gear_map
                            .get(&wid)
                            .filter(|g| g.gear_category.eq_ignore_ascii_case("weapon"))
                            .ok_or(DomainError::InvalidInput)?;
                        if let Some(cs) = char_wep_sys
                            && ctx.catalog.weapon_system_type(w.config_id) != Some(cs)
                        {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    let armor_refs: Vec<EquipmentItem> = wire_preset
                        .armors
                        .iter()
                        .filter(|a| a.armor_id != 0)
                        .map(|a| EquipmentItem::Slotted {
                            slot: a.equip_type,
                            instance_id: a.armor_id,
                        })
                        .collect();
                    let validated_armors = armor_slots(ctx.catalog, &gear_refs, armor_refs)
                        .map_err(|_| DomainError::InvalidInput)?;
                    let mut seen_poster_slots = BTreeSet::new();
                    let mut seen_poster_ids = BTreeSet::new();
                    let mut poster_items = Vec::new();
                    for p in &wire_preset.posters {
                        if p.poster_id == 0 {
                            continue;
                        }
                        if !(0..=2).contains(&p.poster_index)
                            || !seen_poster_slots.insert(p.poster_index)
                            || !seen_poster_ids.insert(p.poster_id)
                        {
                            return Err(DomainError::InvalidInput.into());
                        }
                        let _ = gear_map
                            .get(&p.poster_id)
                            .filter(|g| g.gear_category.eq_ignore_ascii_case("poster"))
                            .ok_or(DomainError::InvalidInput)?;
                        poster_items.push(EquipmentItem::Slotted {
                            slot: p.poster_index,
                            instance_id: p.poster_id,
                        });
                    }
                    let new_preset = Equipment {
                        preset_index: wire_preset.preset_index,
                        weapon_instance_id: weapon_id,
                        armor_instance_ids: validated_armors
                            .into_iter()
                            .map(|(slot, instance_id)| EquipmentItem::Slotted { slot, instance_id })
                            .collect(),
                        poster_instance_ids: poster_items,
                    };
                    let worn = newly_worn(
                        ch.equipment
                            .iter()
                            .find(|p| p.preset_index == new_preset.preset_index),
                        &new_preset,
                    );
                    let old_ids = ch
                        .equipment
                        .iter()
                        .find(|p| p.preset_index == ch.in_use_equipment_preset_idx)
                        .map(preset_instance_ids)
                        .unwrap_or_default();
                    let new_ids = preset_instance_ids(&new_preset);
                    tx.save_equipment_preset(ctx.player, req.char_id, &new_preset)
                        .await?;
                    let mut touched = Vec::new();
                    if wire_preset.preset_index == ch.in_use_equipment_preset_idx {
                        tx.clear_preset_item_references(ctx.player, req.char_id, &new_ids)
                            .await?;
                        for id in old_ids {
                            if !new_ids.contains(&id) {
                                tx.set_gear_wearer(ctx.player, id, None).await?;
                                touched.push(id);
                            }
                        }
                        for id in new_ids {
                            tx.set_gear_wearer(ctx.player, id, Some(req.char_id))
                                .await?;
                            touched.push(id);
                        }
                    }
                    ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let updated_gear = tx.load_all_gear_map(ctx.player).await?;
                    let details = touched
                        .into_iter()
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .filter_map(|id| updated_gear.get(&id).map(gear_to_item_detail))
                        .collect::<Vec<_>>();
                    let gear_refs: BTreeMap<u32, &Gear> =
                        updated_gear.iter().map(|(&id, g)| (id, g)).collect();
                    let achieve_claims = tx
                        .character_achieve_claims_tx(ctx.player, req.char_id)
                        .await?;
                    let mut wire_char = crate::character_projection::project_character(
                        ctx.catalog,
                        ch,
                        &gear_refs,
                        Some(&achieve_claims),
                    )
                    .map_err(|_| StoreError::MissingConfig)?;
                    // UpdateCharacterEquip reads equipmentPresets[0] and only
                    // overwrites the slot IDs it receives (0x1930B16, 0x1930D34).
                    project_equipment_delta(&mut wire_char, wire_preset.preset_index)?;
                    let rsp = pb::CharacterEquipUpdateRsp {
                        status: OK,
                        character: vec![wire_char],
                        items: details,
                    };
                    let progress = report(&mut tx, ctx, worn).await?;
                    let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
                    Ok((rsp, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_EQUIP_UPDATE_RSP,
                            OK,
                            &rsp,
                        ));
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_EQUIP_UPDATE_RSP,
                            code,
                            &pb::CharacterEquipUpdateRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::CHARACTER_EQUIP_PRESET_SWITCH_REQ => {
                let req: pb::CharacterEquipPresetSwitchReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "char_equip_switch",
                        &payload,
                    )
                    .await?
                    {
                        return Ok(rsp);
                    }
                    let ch = tx
                        .load_character(ctx.player, req.char_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let target = ch
                        .equipment
                        .iter()
                        .find(|p| p.preset_index == req.preset_index)
                        .ok_or(StoreError::MissingConfig)?;
                    let old_ids = ch
                        .equipment
                        .iter()
                        .find(|p| p.preset_index == ch.in_use_equipment_preset_idx)
                        .map(preset_instance_ids)
                        .unwrap_or_default();
                    let new_ids = preset_instance_ids(target);
                    tx.set_active_equipment_preset(ctx.player, req.char_id, req.preset_index)
                        .await?;
                    tx.clear_preset_item_references(ctx.player, req.char_id, &new_ids)
                        .await?;
                    let mut touched = Vec::new();
                    for id in old_ids {
                        if !new_ids.contains(&id) {
                            tx.set_gear_wearer(ctx.player, id, None).await?;
                            touched.push(id);
                        }
                    }
                    for id in new_ids {
                        tx.set_gear_wearer(ctx.player, id, Some(req.char_id))
                            .await?;
                        touched.push(id);
                    }
                    let gear = tx.load_all_gear_map(ctx.player).await?;
                    let items = touched
                        .into_iter()
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .filter_map(|id| gear.get(&id).map(gear_to_item_detail))
                        .collect();
                    let rsp = pb::CharacterEquipPresetSwitchRsp {
                        status: OK,
                        preset_index: req.preset_index,
                        items,
                    };
                    record(&mut tx, ctx.player, ctx.request_key, rsp).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHARACTER_EQUIP_PRESET_SWITCH_RSP,
                        OK,
                        &rsp,
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_EQUIP_PRESET_SWITCH_RSP,
                            code,
                            &pb::CharacterEquipPresetSwitchRsp {
                                status: code,
                                preset_index: 0,
                                items: Vec::new(),
                            },
                        )))
                    }
                }
            }
            cmd::POSTER_STAR_UP_REQ => {
                let req: pb::PosterStarUpReq = decode(frame.payload)?;
                if req.poster_instance_id == 0 || req.cost_poster_instance_id.is_empty() {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::POSTER_STAR_UP_RSP,
                        BAD_REQ,
                        &pb::PosterStarUpRsp {
                            status: BAD_REQ,
                            ..Default::default()
                        },
                    )));
                }
                let mut seen = BTreeSet::new();
                for &cid in &req.cost_poster_instance_id {
                    if cid == 0 || cid == req.poster_instance_id || !seen.insert(cid) {
                        return Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::POSTER_STAR_UP_RSP,
                            BAD_REQ,
                            &pb::PosterStarUpRsp {
                                status: BAD_REQ,
                                ..Default::default()
                            },
                        )));
                    }
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "poster_star_up", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let gear = tx.load_all_gear_map(ctx.player).await?;
                        let star = gear.get(&req.poster_instance_id).map_or(1, |g| g.rank);
                        return Ok((star, Default::default()));
                    }
                    let gear = tx.load_all_gear_map(ctx.player).await?;
                    let target = gear
                        .get(&req.poster_instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case("poster"))
                        .ok_or(StoreError::MissingConfig)?;
                    let max_star = ctx
                        .catalog
                        .poster_max_star(target.config_id)
                        .ok_or(StoreError::MissingConfig)?;
                    if target.rank >= max_star {
                        return Err(DomainError::MaxLevelReached.into());
                    }
                    let mut total_gain = 0_u32;
                    for &cid in &req.cost_poster_instance_id {
                        let cost = gear
                            .get(&cid)
                            .filter(|g| g.gear_category.eq_ignore_ascii_case("poster"))
                            .ok_or(DomainError::InvalidInput)?;
                        if cost.config_id != target.config_id {
                            return Err(DomainError::InvalidInput.into());
                        }
                        if cost.locked {
                            return Err(DomainError::EquipLocked.into());
                        }
                        if cost.equipped_character_id.is_some() {
                            return Err(DomainError::EquipInUse.into());
                        }
                        total_gain = total_gain.saturating_add(cost.rank.max(1));
                    }
                    let new_star = target.rank.saturating_add(total_gain).min(max_star);
                    tx.delete_gear_instances(ctx.player, &req.cost_poster_instance_id)
                        .await?;
                    tx.update_gear_stats_and_rank(
                        ctx.player,
                        req.poster_instance_id,
                        new_star,
                        target.locked,
                        &target.main_stats,
                    )
                    .await?;
                    let progress = report(&mut tx, ctx, ProgressEvent::PosterStarRaised).await?;
                    Ok((new_star, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((star, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::POSTER_STAR_UP_RSP,
                            OK,
                            &pb::PosterStarUpRsp {
                                status: OK,
                                poster_instance_id: req.poster_instance_id,
                                cost_poster_instance_id: req.cost_poster_instance_id,
                                star,
                                character: Vec::new(),
                            },
                        ));
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code =
                            if matches!(e, ServiceError::Domain(DomainError::MaxLevelReached)) {
                                pb::StatusCode::PosterMaxStar as i32
                            } else {
                                map_status(&e)
                            };
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::POSTER_STAR_UP_RSP,
                            code,
                            &pb::PosterStarUpRsp {
                                status: code,
                                poster_instance_id: req.poster_instance_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::POSTER_ILLUSTRATION_REWARD_REQ => {
                let req: pb::PosterIllustrationRewardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "poster_illus_reward", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((GrantOutcome::default(), Default::default()));
                    }
                    let illus_row = ctx
                        .catalog
                        .row("Poster", "poster_illustration", req.poster_illustration_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let gear = tx.load_all_gear_map(ctx.player).await?;
                    let active = gear.values().any(|g| {
                        g.gear_category.eq_ignore_ascii_case("poster")
                            && ctx.catalog.poster_illustration(g.config_id)
                                == Some(req.poster_illustration_id)
                    });
                    if !active {
                        return Err(DomainError::NotEligible.into());
                    }
                    if tx
                        .has_poster_illustration_claim(ctx.player, req.poster_illustration_id)
                        .await?
                    {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    tx.insert_poster_illustration_claim(ctx.player, req.poster_illustration_id)
                        .await?;
                    let reward_id = illus_row
                        .get("reward_i_d")
                        .or_else(|| illus_row.get("reward"))
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok());
                    let mut events = vec![ProgressEvent::PosterRewardClaimed];
                    let grant = if let Some(rid) = reward_id {
                        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                        let items =
                            resolve_reward(&mut tx, ctx.catalog, ctx.player, rid, player_lv)
                                .await?
                                .ok_or(StoreError::MissingConfig)?;
                        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
                        events.extend(crate::handlers::item_ops::item_received_events(&grant));
                        grant
                    } else {
                        GrantOutcome::default()
                    };
                    let progress =
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?;
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::POSTER_ILLUSTRATION_REWARD_RSP,
                            OK,
                            &pb::PosterIllustrationRewardRsp {
                                status: OK,
                                poster_illustration: Some(pb::PosterIllustration {
                                    poster_illustration_id: req.poster_illustration_id,
                                    status: pb::RewardStatus::Reward as i32,
                                }),
                                items: grant.details.clone(),
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = match e {
                            ServiceError::Domain(DomainError::NotEligible) => {
                                pb::StatusCode::PosterIllustrationNotActive as i32
                            }
                            ServiceError::Domain(DomainError::AlreadyClaimed) => {
                                pb::StatusCode::PosterIllustrationRewarded as i32
                            }
                            _ => map_status(&e),
                        };
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::POSTER_ILLUSTRATION_REWARD_RSP,
                            code,
                            &pb::PosterIllustrationRewardRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::LOCK_EQUIP_REQ => {
                let req: pb::LockEquipReq = decode(frame.payload)?;
                let expected_cat = match req.equip_type {
                    0 => "weapon",
                    1 => "armor",
                    _ => {
                        return Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::LOCK_EQUIP_RSP,
                            BAD_REQ,
                            &pb::LockEquipRsp { status: BAD_REQ },
                        )));
                    }
                };
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "lock_equip", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(None);
                    }
                    let mut gear = tx.load_all_gear_map(ctx.player).await?;
                    let item = gear
                        .get_mut(&req.instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case(expected_cat))
                        .ok_or(StoreError::MissingConfig)?;
                    item.locked = !item.locked;
                    tx.update_gear_stats_and_rank(
                        ctx.player,
                        item.instance_id,
                        item.rank,
                        item.locked,
                        &item.main_stats,
                    )
                    .await?;
                    Ok(Some(gear_to_item_detail(item)))
                }
                .await;
                match finish(tx, res).await {
                    Ok(gear) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::LOCK_EQUIP_RSP,
                            OK,
                            &pb::LockEquipRsp { status: OK },
                        ));
                        push_pack_notice(&mut out, gear.into_iter().collect(), false);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::LOCK_EQUIP_RSP,
                            code,
                            &pb::LockEquipRsp { status: code },
                        )))
                    }
                }
            }
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ => {
                let req: pb::GetCharacterAchievementListReq = decode(frame.payload)?;
                let entries = ctx.catalog.character_achieves(req.character_id);
                let achieve_ids: Vec<u32> = entries.iter().map(|e| e.achieve_id).collect();
                let mut st = ctx
                    .store
                    .character_achieve_state(ctx.player, req.character_id, &achieve_ids)
                    .await?;
                crate::character_projection::restore_completed_badges(
                    ctx.catalog,
                    req.character_id,
                    &st.rewarded_indices,
                    &mut st.rewarded_badges,
                );
                let mut achieves: Vec<pb::Achieve> = st
                    .achieves
                    .into_iter()
                    .map(|(achieve_id, mut count, _)| {
                        // The original server never sent more than the goal.
                        let goal = u64::from(ctx.catalog.achieve_count_param(achieve_id));
                        if count > goal || st.rewarded_badges.contains(&achieve_id) {
                            count = goal;
                        }
                        pb::Achieve { achieve_id, count }
                    })
                    .collect();
                for &badge_id in &st.rewarded_badges {
                    if !achieves.iter().any(|a| a.achieve_id == badge_id) {
                        let count = u64::from(ctx.catalog.achieve_count_param(badge_id).max(1));
                        achieves.push(pb::Achieve {
                            achieve_id: badge_id,
                            count,
                        });
                    }
                }
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_CHARACTER_ACHIEVEMENT_LIST_RSP,
                    OK,
                    &pb::GetCharacterAchievementListRsp {
                        status: OK,
                        character_achievement_lst: achieves,
                        has_rewarded_ids: st.rewarded_indices,
                        is_unlocked_payment: st.is_unlocked_payment,
                        character_id: req.character_id,
                        rewarded_id_lst: st.rewarded_badges,
                    },
                )))
            }
            cmd::GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_REQ => {
                let req: pb::GetCharacterAchievementUnlockPaymentReq = decode(frame.payload)?;
                let mut tx = ctx.store.begin().await?;
                let result = async {
                    let character = tx
                        .load_character(ctx.player, req.character_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    if character.is_unlock_payment {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    // The catalog describes reward thresholds, not a checkout price.
                    Err::<(), ServiceError>(StoreError::MissingConfig.into())
                }
                .await;
                let code = finish(tx, result)
                    .await
                    .as_ref()
                    .map_or_else(map_status, |_| OK);
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_RSP,
                    code,
                    &pb::GetCharacterAchievementUnlockPaymentRsp {
                        status: code,
                        character_id: req.character_id,
                        ..Default::default()
                    },
                )))
            }
            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_REQ => {
                let req: pb::GetCharacterAchievementAwardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_ach_award", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((GrantOutcome::default(), Default::default()));
                    }
                    let ch = tx
                        .load_character(ctx.player, req.character_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let rewards = ctx.catalog.character_achieve_rewards(req.character_id);
                    let entry = rewards
                        .into_iter()
                        .find(|r| r.num == req.reward_index)
                        .ok_or(StoreError::MissingConfig)?;
                    if entry.is_payment && !ch.is_unlock_payment {
                        return Err(DomainError::NotEligible.into());
                    }
                    if entry.unlock_item_id != 0 && entry.unlock_item_count != 0 {
                        let owned = tx
                            .stackable_balance(ctx.player, entry.unlock_item_id)
                            .await?;
                        if owned < i64::from(entry.unlock_item_count) {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    if !tx
                        .insert_character_achieve_claim(
                            ctx.player,
                            req.character_id,
                            "reward_index",
                            req.reward_index,
                        )
                        .await?
                    {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    let grant = grant_items(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &[(entry.reward_item_id, entry.reward_item_count)],
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_RSP,
                            OK,
                            &pb::GetCharacterAchievementAwardRsp {
                                status: OK,
                                items: grant.details.clone(),
                                rewarded_index_lst: vec![req.reward_index],
                                character_id: req.character_id,
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_RSP,
                            code,
                            &pb::GetCharacterAchievementAwardRsp {
                                status: code,
                                character_id: req.character_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_REQ => {
                let req: pb::GetCharacterAchievementBadgeAwardReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_ach_badge", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((GrantOutcome::default(), Default::default()));
                    }
                    let _ = tx
                        .load_character(ctx.player, req.character_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    let entry = ctx
                        .catalog
                        .character_achieves(req.character_id)
                        .into_iter()
                        .find(|e| e.achieve_id == req.achievement_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let (indices, mut badges) = tx
                        .character_achieve_claims_tx(ctx.player, req.character_id)
                        .await?;
                    crate::character_projection::restore_completed_badges(
                        ctx.catalog,
                        req.character_id,
                        &indices,
                        &mut badges,
                    );
                    if badges.contains(&req.achievement_id) {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    if !tx
                        .is_achieve_finished_tx(ctx.player, req.achievement_id)
                        .await?
                    {
                        return Err(DomainError::NotEligible.into());
                    }
                    if !tx
                        .insert_character_achieve_claim(
                            ctx.player,
                            req.character_id,
                            "badge",
                            req.achievement_id,
                        )
                        .await?
                    {
                        return Err(DomainError::AlreadyClaimed.into());
                    }
                    let grant = grant_items(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        &[(entry.item_id, entry.item_count)],
                    )
                    .await?;
                    let events = crate::handlers::item_ops::item_received_events(&grant);
                    let progress = if events.is_empty() {
                        Default::default()
                    } else {
                        crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events)
                            .await?
                    };
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_RSP,
                            OK,
                            &pb::GetCharacterAchievementBadgeAwardRsp {
                                status: OK,
                                update_items: grant.details.clone(),
                                achieves: vec![pb::Achieve {
                                    achieve_id: req.achievement_id,
                                    count: u64::from(
                                        ctx.catalog.achieve_count_param(req.achievement_id).max(1),
                                    ),
                                }],
                                rewarded_achievement_id_lst: vec![req.achievement_id],
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_RSP,
                            code,
                            &pb::GetCharacterAchievementBadgeAwardRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::UPDATE_TEAM_REQ => {
                let req: pb::UpdateTeamReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "update_team", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(Default::default());
                    }
                    let owned = tx.list_owned_character_ids(ctx.player).await?;
                    let ids = validate_team([req.char1, req.char2, req.char3], &owned)?;
                    let captain = tx.active_captain(ctx.player).await?;
                    tx.save_active_team(ctx.player, &ids).await?;
                    report(
                        &mut tx,
                        ctx,
                        ProgressEvent::TeamSaved {
                            members: u32::try_from(ids.len()).unwrap_or(u32::MAX),
                            captain_changed: captain.is_some() && captain != ids.first().copied(),
                        },
                    )
                    .await
                }
                .await;
                match finish(tx, res).await {
                    Ok(progress) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::UPDATE_TEAM_RSP,
                            OK,
                            &pb::UpdateTeamRsp { status: OK },
                        ));
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::UPDATE_TEAM_RSP,
                            code,
                            &pb::UpdateTeamRsp { status: code },
                        )))
                    }
                }
            }
            cmd::WEAPON_INSCRIPTION_INLAID_REQ => {
                let req: pb::WeaponInscriptionInlaidReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "weapon_inlaid",
                        &payload,
                    )
                    .await?
                    {
                        return Ok((rsp, Vec::new()));
                    }
                    let mut gear = tx.load_all_gear_map(ctx.player).await?;
                    let mut w = gear
                        .remove(&req.weapon_instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case("weapon"))
                        .ok_or(StoreError::MissingConfig)?;
                    let min_star = ctx
                        .catalog
                        .global_config_u32("InlayUnLockNeedStar")
                        .unwrap_or(3);
                    // The client shows a weapon's strengthening level as its stars.
                    let stars = w
                        .main_stats
                        .get("strength_level")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if stars < u64::from(min_star) {
                        return Err(DomainError::NotEligible.into());
                    }
                    ctx.catalog
                        .inscription_row(req.inscription_id)
                        .ok_or(StoreError::MissingConfig)?;
                    let prior_insc = w
                        .main_stats
                        .get("inscription1")
                        .and_then(Value::as_u64)
                        .and_then(|id| u32::try_from(id).ok())
                        .unwrap_or(0);
                    if prior_insc == req.inscription_id {
                        return Err(DomainError::NotEligible.into());
                    }
                    let owned = tx
                        .load_weapon_inscription(ctx.player, req.inscription_id)
                        .await?;
                    let (level, holder) = if let Some(owned) = owned {
                        owned
                    } else {
                        // Saves from before inscriptions were granted as single
                        // pieces still hold them as a stack.
                        spend_stackable(&mut tx, ctx.player, req.inscription_id, 1).await?;
                        (1, None)
                    };
                    let mut items = Vec::new();
                    let mut inscriptions = vec![pb::Inscription {
                        inscription_id: req.inscription_id,
                        level,
                        weapon_instance_id: w.instance_id,
                    }];
                    if prior_insc != 0 {
                        if let Some((cur_id, cur_cost)) = ctx
                            .catalog
                            .global_config_str("InscriptionChangeItem")
                            .and_then(parse_currency_pair)
                        {
                            let rem =
                                spend_stackable(&mut tx, ctx.player, cur_id, cur_cost).await?;
                            items.push(crate::handlers::item_ops::stack_detail(
                                ctx.catalog,
                                cur_id,
                                rem,
                            ));
                        }
                        if let Some((level, _)) =
                            tx.load_weapon_inscription(ctx.player, prior_insc).await?
                        {
                            inscriptions.push(pb::Inscription {
                                inscription_id: prior_insc,
                                level,
                                weapon_instance_id: 0,
                            });
                        }
                        tx.clear_weapon_inscription(ctx.player, w.instance_id)
                            .await?;
                    }
                    w.main_stats["inscription1"] = serde_json::json!(req.inscription_id);
                    let mut changed = vec![w];
                    // The client lets the player pick one that another weapon carries.
                    if let Some(mut other) = holder.and_then(|id| gear.remove(&id)) {
                        other.main_stats["inscription1"] = serde_json::json!(0);
                        changed.push(other);
                    }
                    for weapon in &changed {
                        tx.update_gear_stats_and_rank(
                            ctx.player,
                            weapon.instance_id,
                            weapon.rank,
                            weapon.locked,
                            &weapon.main_stats,
                        )
                        .await?;
                    }
                    tx.upsert_weapon_inscription(
                        ctx.player,
                        req.inscription_id,
                        level,
                        Some(req.weapon_instance_id),
                    )
                    .await?;
                    let rsp = pb::WeaponInscriptionInlaidRsp {
                        status: OK,
                        weapon_instances: changed.iter().map(gear_to_weapon).collect(),
                        inscriptions,
                        items: Vec::new(),
                    };
                    let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
                    Ok((rsp, items))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, items)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_INSCRIPTION_INLAID_RSP,
                            OK,
                            &rsp,
                        ));
                        push_pack_notice(&mut out, items, false);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_INSCRIPTION_INLAID_RSP,
                            code,
                            &pb::WeaponInscriptionInlaidRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::WEAPON_INSCRIPTION_REMOVE_REQ => {
                let req: pb::WeaponInscriptionRemoveReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "weapon_insc_remove", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(None);
                    }
                    let mut gear = tx.load_all_gear_map(ctx.player).await?;
                    let w = gear
                        .get_mut(&req.weapon_instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case("weapon"))
                        .ok_or(StoreError::MissingConfig)?;
                    let prior = w
                        .main_stats
                        .get("inscription1")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if prior == 0 {
                        return Err(DomainError::NotEligible.into());
                    }
                    w.main_stats["inscription1"] = serde_json::json!(0);
                    tx.update_gear_stats_and_rank(
                        ctx.player,
                        w.instance_id,
                        w.rank,
                        w.locked,
                        &w.main_stats,
                    )
                    .await?;
                    tx.clear_weapon_inscription(ctx.player, req.weapon_instance_id)
                        .await?;
                    Ok(Some(gear_to_item_detail(w)))
                }
                .await;
                match finish(tx, res).await {
                    Ok(gear) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_INSCRIPTION_REMOVE_RSP,
                            OK,
                            &pb::WeaponInscriptionRemoveRsp {
                                status: OK,
                                weapon_instance_id: req.weapon_instance_id,
                            },
                        ));
                        push_pack_notice(&mut out, gear.into_iter().collect(), false);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_INSCRIPTION_REMOVE_RSP,
                            code,
                            &pb::WeaponInscriptionRemoveRsp {
                                status: code,
                                weapon_instance_id: req.weapon_instance_id,
                            },
                        )))
                    }
                }
            }
            cmd::CHARACTER_GATHER_WEAPON_UPDATE_REQ => {
                let req: pb::CharacterGatherWeaponUpdateReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "char_gather_wep", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok(());
                    }
                    let _ = tx
                        .load_character(ctx.player, req.character_id)
                        .await?
                        .ok_or(DomainError::CharacterNotFound)?;
                    if req.weapon_id != 0 {
                        let gear = tx.load_all_gear_map(ctx.player).await?;
                        let owned = gear.values().any(|g| {
                            g.gear_category.eq_ignore_ascii_case("weapon")
                                && (g.instance_id == req.weapon_id || g.config_id == req.weapon_id)
                        });
                        if !owned {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    tx.set_character_gather_weapon(ctx.player, req.character_id, req.weapon_id)
                        .await
                        .map_err(Into::into)
                }
                .await;
                match finish(tx, res).await {
                    Ok(()) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHARACTER_GATHER_WEAPON_UPDATE_RSP,
                        OK,
                        &pb::CharacterGatherWeaponUpdateRsp { status: OK },
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHARACTER_GATHER_WEAPON_UPDATE_RSP,
                            code,
                            &pb::CharacterGatherWeaponUpdateRsp { status: code },
                        )))
                    }
                }
            }
            cmd::EQUIP_DISASSEMBLE_REQ => {
                let req: pb::EquipDisassembleReq = decode(frame.payload)?;
                let max_count = ctx
                    .catalog
                    .global_config_u32("Equip_Disassemble_MaxCount")
                    .unwrap_or(100) as usize;
                if let Err(err) =
                    validate_disassemble_batch(&req.weapon_ids, &req.armor_ids, max_count)
                {
                    let code = map_status(&ServiceError::Domain(err));
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::EQUIP_DISASSEMBLE_RSP,
                        code,
                        &pb::EquipDisassembleRsp {
                            status: code,
                            ..Default::default()
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "equip_disassemble", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((
                            GrantOutcome::default(),
                            crate::progress_engine::Delta::default(),
                        ));
                    }
                    let gear = tx.load_all_gear_map(ctx.player).await?;
                    let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
                    let mut rolls = 0_usize;
                    let mut reward_map: BTreeMap<u32, u32> = BTreeMap::new();
                    let mut to_delete = Vec::new();
                    for &wid in &req.weapon_ids {
                        let g = gear
                            .get(&wid)
                            .filter(|g| g.gear_category.eq_ignore_ascii_case("weapon"))
                            .ok_or(StoreError::MissingConfig)?;
                        if g.locked {
                            return Err(DomainError::EquipLocked.into());
                        }
                        if g.equipped_character_id.is_some() {
                            return Err(DomainError::EquipInUse.into());
                        }
                        let mats = ctx
                            .catalog
                            .weapon_disassemble_items(g.config_id, g.level)
                            .ok_or(StoreError::MissingConfig)?;
                        for drop in mats {
                            let entropy = lh_catalog::reward_entropy(seed, rolls);
                            rolls += 1;
                            if let Some(count) =
                                crate::dismantle::disassemble_drop(drop).roll(entropy)
                            {
                                *reward_map.entry(drop.item_id).or_default() += count;
                            }
                        }
                        to_delete.push(wid);
                    }
                    for &aid in &req.armor_ids {
                        let g = gear
                            .get(&aid)
                            .filter(|g| g.gear_category.eq_ignore_ascii_case("armor"))
                            .ok_or(StoreError::MissingConfig)?;
                        if g.locked {
                            return Err(DomainError::EquipLocked.into());
                        }
                        if g.equipped_character_id.is_some() {
                            return Err(DomainError::EquipInUse.into());
                        }
                        let mats = ctx
                            .catalog
                            .armor_disassemble_items(g.config_id, g.level)
                            .ok_or(StoreError::MissingConfig)?;
                        for drop in mats {
                            let entropy = lh_catalog::reward_entropy(seed, rolls);
                            rolls += 1;
                            if let Some(count) =
                                crate::dismantle::disassemble_drop(drop).roll(entropy)
                            {
                                *reward_map.entry(drop.item_id).or_default() += count;
                            }
                        }
                        to_delete.push(aid);
                    }
                    let weapon_count = u32::try_from(req.weapon_ids.len()).unwrap_or(0);
                    let armor_count = u32::try_from(req.armor_ids.len()).unwrap_or(0);
                    tx.delete_gear_instances(ctx.player, &to_delete).await?;
                    let items: Vec<(u32, u32)> = reward_map.into_iter().collect();
                    let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![lh_domain::progress_fact::ProgressEvent::EquipDisassembled {
                            weapon_count,
                            armor_count,
                        }],
                    )
                    .await?;
                    Ok((grant, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((grant, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::EQUIP_DISASSEMBLE_RSP,
                            OK,
                            &pb::EquipDisassembleRsp {
                                status: OK,
                                items: grant.details.clone(),
                                character: Vec::new(),
                                weapon_ids: req.weapon_ids,
                                armor_ids: req.armor_ids,
                            },
                        ));
                        push_grant_notices(&mut out, &grant);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::EQUIP_DISASSEMBLE_RSP,
                            code,
                            &pb::EquipDisassembleRsp {
                                status: code,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::WEAPON_STRENGTH_REQ => {
                let req: pb::WeaponStrengthReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "weapon_strength", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let gear = tx.load_all_gear_map(ctx.player).await?;
                        let w = gear
                            .get(&req.weapon_instance_id)
                            .ok_or(StoreError::MissingConfig)?;
                        let lv = w
                            .main_stats
                            .get("strength_level")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as u32;
                        return Ok((lv, None, Default::default()));
                    }
                    let mut gear = tx.load_all_gear_map(ctx.player).await?;
                    let w = gear
                        .get_mut(&req.weapon_instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case("weapon"))
                        .ok_or(StoreError::MissingConfig)?;
                    let cur = w
                        .main_stats
                        .get("strength_level")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32;
                    let next = cur.saturating_add(1);
                    let costs = ctx
                        .catalog
                        .weapon_strengthen_step(w.config_id, w.level, next)
                        .ok_or(DomainError::MaxLevelReached)?;
                    for (item_id, cost) in costs {
                        debits
                            .spend(&mut tx, ctx.player, item_id, i64::from(cost))
                            .await?;
                    }
                    // `attack` stays the base value. Sources: the client adds `add_attack` of the
                    // strength level by itself (`WeaponItemModel.get_Attack`), and all 28
                    // strengthened weapons of the owner's original account keep their base.
                    w.main_stats["strength_level"] = serde_json::json!(next);
                    tx.update_gear_stats_and_rank(
                        ctx.player,
                        w.instance_id,
                        w.rank,
                        w.locked,
                        &w.main_stats,
                    )
                    .await?;
                    let detail = gear_to_item_detail(w);
                    let progress = report(
                        &mut tx,
                        ctx,
                        ProgressEvent::GearStrengthened { armor: false },
                    )
                    .await?;
                    Ok((next, Some(detail), progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((strength_level, gear, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_STRENGTH_RSP,
                            OK,
                            &pb::WeaponStrengthRsp {
                                status: OK,
                                weapon_instance_id: req.weapon_instance_id,
                                strength_level,
                            },
                        ));
                        let mut items = debits.details(ctx.catalog);
                        items.extend(gear);
                        push_pack_notice(&mut out, items, false);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::WEAPON_STRENGTH_RSP,
                            code,
                            &pb::WeaponStrengthRsp {
                                status: code,
                                weapon_instance_id: req.weapon_instance_id,
                                strength_level: 0,
                            },
                        )))
                    }
                }
            }
            cmd::ARMOR_STRENGTH_REQ => {
                let req: pb::ArmorStrengthReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "armor_strength", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let gear = tx.load_all_gear_map(ctx.player).await?;
                        let a = gear
                            .get(&req.armor_instance_id)
                            .ok_or(StoreError::MissingConfig)?;
                        let lv = a
                            .main_stats
                            .get("strength_level")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as u32;
                        return Ok((lv, None, Default::default()));
                    }
                    let mut gear = tx.load_all_gear_map(ctx.player).await?;
                    let a = gear
                        .get_mut(&req.armor_instance_id)
                        .filter(|g| g.gear_category.eq_ignore_ascii_case("armor"))
                        .ok_or(StoreError::MissingConfig)?;
                    let cur = a
                        .main_stats
                        .get("strength_level")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32;
                    let next = cur.saturating_add(1);
                    let costs = ctx
                        .catalog
                        .armor_strengthen_step(a.config_id, a.level, next)
                        .ok_or(DomainError::MaxLevelReached)?;
                    for (item_id, cost) in costs {
                        debits
                            .spend(&mut tx, ctx.player, item_id, i64::from(cost))
                            .await?;
                    }
                    // The main stat stays the base value, as for weapons: all 47 strengthened
                    // modules of the owner's original account keep theirs.
                    a.main_stats["strength_level"] = serde_json::json!(next);
                    tx.update_gear_stats_and_rank(
                        ctx.player,
                        a.instance_id,
                        a.rank,
                        a.locked,
                        &a.main_stats,
                    )
                    .await?;
                    let detail = gear_to_item_detail(a);
                    let progress = report(
                        &mut tx,
                        ctx,
                        ProgressEvent::GearStrengthened { armor: true },
                    )
                    .await?;
                    Ok((next, Some(detail), progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((strength_level, gear, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::ARMOR_STRENGTH_RSP,
                            OK,
                            &pb::ArmorStrengthRsp {
                                status: OK,
                                armor_instance_id: req.armor_instance_id,
                                strength_level,
                            },
                        ));
                        let mut items = debits.details(ctx.catalog);
                        items.extend(gear);
                        push_pack_notice(&mut out, items, false);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::ARMOR_STRENGTH_RSP,
                            code,
                            &pb::ArmorStrengthRsp {
                                status: code,
                                armor_instance_id: req.armor_instance_id,
                                strength_level: 0,
                            },
                        )))
                    }
                }
            }
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

/// What a saved preset wears that it did not wear before.
fn newly_worn(old: Option<&Equipment>, new: &Equipment) -> ProgressEvent {
    let added = |now: &[EquipmentItem], before: Option<&Vec<EquipmentItem>>| {
        let before: BTreeSet<u32> = before
            .into_iter()
            .flatten()
            .map(EquipmentItem::instance_id)
            .collect();
        let count = now
            .iter()
            .filter(|item| !before.contains(&item.instance_id()))
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    };
    ProgressEvent::GearWorn {
        weapon: new.weapon_instance_id.is_some()
            && new.weapon_instance_id != old.and_then(|p| p.weapon_instance_id),
        armors: added(&new.armor_instance_ids, old.map(|p| &p.armor_instance_ids)),
        posters: added(
            &new.poster_instance_ids,
            old.map(|p| &p.poster_instance_ids),
        ),
    }
}

fn paginate(items: &[Gear], start: u32, end: u32) -> (&[Gear], u32, u32) {
    let total = u32::try_from(items.len()).unwrap_or(u32::MAX);
    let s = (start as usize).min(items.len());
    let e = if end == 0 {
        items.len()
    } else {
        (end as usize).min(items.len())
    };
    if s >= e {
        (&[], total, s as u32)
    } else {
        (&items[s..e], total, e as u32)
    }
}

fn preset_instance_ids(preset: &Equipment) -> Vec<u32> {
    let mut ids = Vec::new();
    if let Some(w) = preset.weapon_instance_id {
        ids.push(w);
    }
    for item in preset
        .armor_instance_ids
        .iter()
        .chain(preset.poster_instance_ids.iter())
    {
        let id = item.instance_id();
        if id != 0 {
            ids.push(id);
        }
    }
    ids
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}

fn project_equipment_delta(character: &mut pb::Character, index: u32) -> Result<(), StoreError> {
    let presets = &mut character.equipment_presets;
    let position = presets
        .iter()
        .position(|p| p.preset_index == index)
        .ok_or(StoreError::MissingConfig)?;
    presets.swap(0, position);
    let changed = &mut presets[0];
    for equip_type in 0..4 {
        if !changed.armors.iter().any(|a| a.equip_type == equip_type) {
            changed.armors.push(pb::ArmorInfo {
                equip_type,
                armor_id: 0,
            });
        }
    }
    for poster_index in 0..3 {
        if !changed
            .posters
            .iter()
            .any(|p| p.poster_index == poster_index)
        {
            changed.posters.push(pb::PosterInfo {
                poster_index,
                poster_id: 0,
            });
        }
    }
    changed.armors.sort_by_key(|a| a.equip_type);
    changed.posters.sort_by_key(|p| p.poster_index);
    Ok(())
}

#[test]
fn equipment_delta_clears_absent_slots_on_the_changed_preset() {
    let mut actor = pb::Character {
        equipment_presets: vec![
            pb::EquipmentPreset::default(),
            pb::EquipmentPreset {
                preset_index: 1,
                armors: vec![pb::ArmorInfo {
                    equip_type: 0,
                    armor_id: 2533,
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    project_equipment_delta(&mut actor, 1).unwrap();
    let preset = &actor.equipment_presets[0];
    assert_eq!(preset.preset_index, 1);
    assert_eq!(
        preset.armors.iter().map(|a| a.armor_id).collect::<Vec<_>>(),
        [2533, 0, 0, 0]
    );
    assert_eq!(preset.posters.len(), 3);
    assert!(preset.posters.iter().all(|p| p.poster_id == 0));
}
