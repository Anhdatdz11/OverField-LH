use crate::handlers::exploration::ExplorationRepository;
use crate::settlement::{SettlementReceiptRepository, record, recorded, replay, settle_in_tx};
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::item_ops::{
        BAD_REQ, BatchInventoryRepository, FAIL, ITEM_DYE_STUFF, InventoryDebits, OK, map_status,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, OutboundCommand, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    progress_engine::report,
};
use lh_domain::settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan};
use lh_domain::{
    DomainError,
    economy::parse_currency_pair,
    fashion::{DyeColor, advance_dye_pity},
    progress_fact::ProgressEvent,
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use std::future::Future;

pub struct FashionAndAppearance;

#[derive(Clone, Debug, Default)]
pub struct FashionDyeSchemeRow {
    pub scheme_index: u32,
    pub is_unlocked: bool,
    pub colors: Vec<DyeColor>,
}

#[derive(Clone, Debug, Default)]
pub struct UnsavedDyeState {
    pub has_unsaved: bool,
    pub outfit_id: u32,
    pub scheme_index: u32,
    pub color: DyeColor,
    pub dye_item_id: u32,
    pub selected_colorant_id: u32,
    pub selected_outfit_id: u32,
    pub total_guarantee_dye_num: u32,
}

pub trait FashionAppearanceReader: Sync {
    fn unlocked_heads(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;

    fn dye_pattern(
        &self,
        player: PlayerId,
        outfit_id: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}

pub trait FashionAppearanceRepository: BatchInventoryRepository {
    fn set_player_sex(
        &mut self,
        player: PlayerId,
        sex: u8,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_dye_schemes(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
    ) -> impl Future<Output = Result<Vec<FashionDyeSchemeRow>, StoreError>> + Send;

    fn save_dye_scheme(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
        scheme: &FashionDyeSchemeRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_unsaved_dye(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<UnsavedDyeState, StoreError>> + Send;

    fn save_unsaved_dye(
        &mut self,
        player: PlayerId,
        state: &UnsavedDyeState,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// How many times the player asked for another dye pattern on this outfit.
    fn dye_pattern(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn save_dye_pattern(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
        reroll: u32,
        now_ms: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn update_player_appearance(
        &mut self,
        player: PlayerId,
        avatar_frame: u32,
        pendant: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_shared_photo_metadata(
        &mut self,
        code: i64,
    ) -> impl Future<Output = Result<Option<(u32, Vec<u8>)>, StoreError>> + Send;
}

async fn dye_cost(
    tx: &mut impl ExplorationRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    outfit_id: u32,
    price: (u32, i64),
    debits: &mut InventoryDebits,
) -> Result<(), ServiceError> {
    let count = u32::try_from(price.1).map_err(|_| StoreError::MissingConfig)?;
    settle_in_tx(
        tx,
        catalog,
        player,
        SettlementPlan {
            source: RewardSource::OutfitDye { outfit_id },
            trigger: CostTrigger::OutfitDye,
            delivery: Delivery::None,
            cost: Some((price.0, count)),
        },
        &[],
        debits,
    )
    .await?;
    Ok(())
}

/// Buys one dye slot. Both client paths end here: request 1645 names the slot,
/// the generic payment request leaves it out and means the first locked one.
/// Returns every slot of the outfit after the purchase.
pub(crate) async fn unlock_dye_scheme(
    tx: &mut (impl FashionAppearanceRepository + ExplorationRepository),
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    outfit_id: u32,
    index: Option<u32>,
    debits: &mut InventoryDebits,
) -> Result<Vec<FashionDyeSchemeRow>, ServiceError> {
    catalog
        .fashion_row(outfit_id)
        .ok_or(StoreError::MissingConfig)?;
    if !tx.owns_fashion(player, outfit_id).await? {
        return Err(DomainError::NotEligible.into());
    }
    let schemes = tx.load_dye_schemes(player, outfit_id).await?;
    let is_unlocked = |index| {
        schemes
            .iter()
            .any(|s| s.scheme_index == index && s.is_unlocked)
    };
    let index = match index {
        Some(index) if is_unlocked(index) => None,
        Some(index) => Some(index),
        None => (1..max_dye_schemes(catalog)).find(|&index| !is_unlocked(index)),
    }
    .ok_or(DomainError::AlreadyClaimed)?;
    let price = catalog
        .global_config_str("Fashion_ColoringPlan_Price")
        .and_then(parse_currency_pair)
        .ok_or(StoreError::MissingConfig)?;
    dye_cost(tx, catalog, player, outfit_id, price, debits).await?;
    tx.save_dye_scheme(
        player,
        outfit_id,
        &FashionDyeSchemeRow {
            scheme_index: index,
            is_unlocked: true,
            colors: Vec::new(),
        },
    )
    .await?;
    Ok(tx.load_dye_schemes(player, outfit_id).await?)
}

pub(crate) fn unlock_dye_status(error: &ServiceError) -> i32 {
    if matches!(error, ServiceError::Domain(DomainError::AlreadyClaimed)) {
        pb::StatusCode::HasUnlocked as i32
    } else {
        map_status(error)
    }
}

pub(crate) fn push_dye_schemes(
    output: &mut HandlerOutput,
    catalog: &lh_catalog::Catalog,
    outfit_id: u32,
    schemes: &[FashionDyeSchemeRow],
    debits: &InventoryDebits,
) {
    let mut items = debits.details(catalog);
    items.push(outfit_detail(outfit_id, schemes));
    crate::handlers::item_ops::push_pack_notice(output, items, false);
}

/// Gives the outfit another dye pattern.
pub(crate) async fn reroll_dye_pattern(
    tx: &mut (impl FashionAppearanceRepository + ExplorationRepository),
    player: PlayerId,
    outfit_id: u32,
    now_ms: i64,
) -> Result<(), ServiceError> {
    if !tx.owns_fashion(player, outfit_id).await? {
        return Err(DomainError::NotEligible.into());
    }
    let next = tx.dye_pattern(player, outfit_id).await?.wrapping_add(1);
    tx.save_dye_pattern(player, outfit_id, next, now_ms).await?;
    Ok(())
}

fn max_dye_schemes(catalog: &lh_catalog::Catalog) -> u32 {
    catalog
        .global_config_u32("Fashion_ColoringPlan_Count")
        .unwrap_or(5)
}

impl<S> SubsystemHandler<S> for FashionAndAppearance
where
    S: UnitOfWork + FashionAppearanceReader,
    for<'a> S::Transaction<'a>: FashionAppearanceRepository + ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::CHANGE_PLAYER_SEX_REQ,
        cmd::UNLOCK_HEAD_LIST_REQ,
        cmd::OUTFIT_DYE_UNLOCK_INDEX_REQ,
        cmd::OUTFIT_DYE_REQ,
        cmd::OUTFIT_COLORANT_SELECT_REQ,
        cmd::OUTFIT_RANDOM_COLOR_REQ,
        cmd::OUT_FIT_DYE_SAVE_REQ,
        cmd::UPDATE_PLAYER_APPEARANCE_REQ,
        cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::CHANGE_PLAYER_SEX_REQ => {
                let req: pb::ChangePlayerSexReq = decode(frame.payload)?;
                if req.sex != pb::ESexType::Male as i32 && req.sex != pb::ESexType::Female as i32 {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHANGE_PLAYER_SEX_RSP,
                        BAD_REQ,
                        &pb::ChangePlayerSexRsp {
                            status: BAD_REQ,
                            sex: 0,
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, "change_player_sex", &payload)
                        .await?
                        == MutationEffect::Applied
                    {
                        tx.set_player_sex(ctx.player, req.sex as u8).await?;
                    }
                    Ok(())
                }
                .await;
                match finish(tx, res).await {
                    Ok(()) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::CHANGE_PLAYER_SEX_RSP,
                        OK,
                        &pb::ChangePlayerSexRsp {
                            status: OK,
                            sex: req.sex,
                        },
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::CHANGE_PLAYER_SEX_RSP,
                            code,
                            &pb::ChangePlayerSexRsp {
                                status: code,
                                sex: 0,
                            },
                        )))
                    }
                }
            }
            cmd::UNLOCK_HEAD_LIST_REQ => {
                let _: pb::UnlockHeadListReq = decode(frame.payload)?;
                let heads = ctx.store.unlocked_heads(ctx.player).await?;
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::UNLOCK_HEAD_LIST_RSP,
                    OK,
                    &pb::UnlockHeadListRsp { status: OK, heads },
                )))
            }
            cmd::OUTFIT_DYE_UNLOCK_INDEX_REQ => {
                let req: pb::OutfitDyeUnlockIndexReq = decode(frame.payload)?;
                if req.index == 0 || req.index >= max_dye_schemes(ctx.catalog) {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::OUTFIT_DYE_UNLOCK_INDEX_RSP,
                        BAD_REQ,
                        &pb::OutfitDyeUnlockIndexRsp { status: BAD_REQ },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "outfit_dye_unlock",
                        &payload,
                    )
                    .await?
                    {
                        return Ok((rsp, None));
                    }
                    let schemes = unlock_dye_scheme(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        req.outfit_id,
                        Some(req.index),
                        &mut debits,
                    )
                    .await?;
                    let rsp = pb::OutfitDyeUnlockIndexRsp { status: OK };
                    let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
                    Ok((rsp, Some(schemes)))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, schemes)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUTFIT_DYE_UNLOCK_INDEX_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(schemes) = schemes {
                            push_dye_schemes(
                                &mut out,
                                ctx.catalog,
                                req.outfit_id,
                                &schemes,
                                &debits,
                            );
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = unlock_dye_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUTFIT_DYE_UNLOCK_INDEX_RSP,
                            code,
                            &pb::OutfitDyeUnlockIndexRsp { status: code },
                        )))
                    }
                }
            }
            cmd::OUTFIT_COLORANT_SELECT_REQ => {
                let req: pb::OutfitColorantSelectReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if let Some(rsp) = recorded(
                        &mut tx,
                        ctx.player,
                        ctx.request_key,
                        "outfit_colorant_select",
                        &payload,
                    )
                    .await?
                    {
                        return Ok(rsp);
                    }
                    ctx.catalog
                        .fashion_row(req.outfit_id)
                        .ok_or(StoreError::MissingConfig)?;
                    if !tx.owns_fashion(ctx.player, req.outfit_id).await? {
                        return Err(DomainError::NotEligible.into());
                    }
                    if req.colorant_item_id != 0 {
                        ctx.catalog
                            .dye_data_row(req.colorant_item_id)
                            .ok_or(StoreError::MissingConfig)?;
                    }
                    let mut unsaved = tx.load_unsaved_dye(ctx.player).await?;
                    unsaved.selected_colorant_id = req.colorant_item_id;
                    unsaved.selected_outfit_id = req.outfit_id;
                    tx.save_unsaved_dye(ctx.player, &unsaved).await?;
                    let (picture_id, params) = lh_domain::fashion::LocalRules::swirl_v1(
                        req.outfit_id,
                        req.colorant_item_id,
                        tx.dye_pattern(ctx.player, req.outfit_id).await?,
                    );
                    let rsp = pb::OutfitColorantSelectRsp {
                        status: OK,
                        param: Some(pb::OutfitDyeParam {
                            picture_id,
                            params,
                            uvy: 0.5,
                            is_dye: true,
                        }),
                    };
                    record(&mut tx, ctx.player, ctx.request_key, rsp).await
                }
                .await;
                match finish(tx, res).await {
                    Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::OUTFIT_COLORANT_SELECT_RSP,
                        OK,
                        &rsp,
                    ))),
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUTFIT_COLORANT_SELECT_RSP,
                            code,
                            &pb::OutfitColorantSelectRsp {
                                status: code,
                                param: None,
                            },
                        )))
                    }
                }
            }
            cmd::OUTFIT_RANDOM_COLOR_REQ => {
                let req: pb::OutfitRandomColorReq = decode(frame.payload)?;
                let (picture_id, params) = lh_domain::fashion::LocalRules::swirl_v1(
                    req.outfit_id,
                    ITEM_DYE_STUFF,
                    ctx.store.dye_pattern(ctx.player, req.outfit_id).await?,
                );
                let preview = if let Some((w, h, rgba)) = ctx.catalog.swirl_texture(picture_id) {
                    lh_domain::fashion::swirl_preview_colors(w, h, rgba, &params, 0, req.uvy)?
                } else {
                    lh_domain::fashion::fallback_preview_colors(
                        req.outfit_id,
                        0,
                        req.uvy,
                        ITEM_DYE_STUFF,
                    )?
                };
                let roll = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
                let color = preview[(roll % 5) as usize];
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::OUTFIT_RANDOM_COLOR_RSP,
                    OK,
                    &pb::OutfitRandomColorRsp {
                        status: OK,
                        outfit_id: req.outfit_id,
                        pos_color: Some(pos_color_wire(color)),
                    },
                )))
            }
            cmd::OUTFIT_DYE_REQ => {
                let req: pb::OutfitDyeReq = decode(frame.payload)?;
                if req.scheme_index >= max_dye_schemes(ctx.catalog) || !req.uvy.is_finite() {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::OUTFIT_DYE_RSP,
                        BAD_REQ,
                        &pb::OutfitDyeRsp {
                            status: BAD_REQ,
                            outfit_id: req.outfit_id,
                            ..Default::default()
                        },
                    )));
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let res = async {
                    let mut unsaved = tx.load_unsaved_dye(ctx.player).await?;
                    if tx
                        .claim(ctx.player, ctx.request_key, "outfit_dye", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                            .await?
                            .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, None));
                    }
                    ctx.catalog
                        .fashion_row(req.outfit_id)
                        .ok_or(StoreError::MissingConfig)?;
                    if !tx.owns_fashion(ctx.player, req.outfit_id).await? {
                        return Err(DomainError::NotEligible.into());
                    }
                    if req.scheme_index != 0 {
                        let schemes = tx.load_dye_schemes(ctx.player, req.outfit_id).await?;
                        if !schemes
                            .iter()
                            .any(|s| s.scheme_index == req.scheme_index && s.is_unlocked)
                        {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    let dye_item_id = if unsaved.selected_outfit_id == req.outfit_id
                        && unsaved.selected_colorant_id != 0
                    {
                        unsaved.selected_colorant_id
                    } else {
                        ITEM_DYE_STUFF
                    };
                    let specify = req
                        .specify_color
                        .map(|spec| {
                            DyeColor {
                                pos: req.pos,
                                red: spec.red,
                                green: spec.green,
                                blue: spec.blue,
                            }
                            .validate()
                        })
                        .transpose()?;
                    let is_fixed = dye_item_id != ITEM_DYE_STUFF
                        && ctx
                            .catalog
                            .dye_data_row(dye_item_id)
                            .is_some_and(|r| r["new_dye_type"] == 1);
                    let (color, next_pity, price) = if is_fixed {
                        let cfg = ctx
                            .catalog
                            .dye_data_row(dye_item_id)
                            .ok_or(StoreError::MissingConfig)?;
                        let rgb = |key| {
                            cfg[key]
                                .as_u64()
                                .and_then(|n| u32::try_from(n).ok())
                                .unwrap_or_default()
                        };
                        let color = DyeColor {
                            pos: req.pos,
                            red: rgb("color_r"),
                            green: rgb("color_g"),
                            blue: rgb("color_b"),
                        }
                        .validate()?;
                        let count = ctx
                            .catalog
                            .global_config_u32("Fashion_DyeStuff_Num")
                            .ok_or(StoreError::MissingConfig)?;
                        (
                            color,
                            unsaved.total_guarantee_dye_num,
                            (dye_item_id, i64::from(count)),
                        )
                    } else {
                        let count = ctx
                            .catalog
                            .global_config_u32("Fashion_DyeStuff_Num")
                            .ok_or(StoreError::MissingConfig)?;
                        let cap = ctx
                            .catalog
                            .global_config_u32("Fashion_dye_ProbabilityAdd")
                            .unwrap_or(10);
                        let (next, triggered) =
                            advance_dye_pity(unsaved.total_guarantee_dye_num, cap);
                        let (picture_id, params) = lh_domain::fashion::LocalRules::swirl_v1(
                            req.outfit_id,
                            dye_item_id,
                            tx.dye_pattern(ctx.player, req.outfit_id).await?,
                        );
                        let preview =
                            if let Some((w, h, rgba)) = ctx.catalog.swirl_texture(picture_id) {
                                lh_domain::fashion::swirl_preview_colors(
                                    w, h, rgba, &params, req.pos, req.uvy,
                                )?
                            } else {
                                lh_domain::fashion::fallback_preview_colors(
                                    req.outfit_id,
                                    req.pos,
                                    req.uvy,
                                    dye_item_id,
                                )?
                            };
                        let roll_bps = u32::try_from(
                            getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)? % 10_000,
                        )
                        .unwrap_or(0);
                        let (picked, _boosted) = lh_domain::fashion::pick_outfit_dye_color(
                            &preview,
                            specify,
                            req.add_rate_color_index,
                            triggered,
                            roll_bps,
                        );
                        let price = if specify.is_some() {
                            ctx.catalog
                                .global_config_str("Fashion_Customize_Color_Price")
                                .and_then(parse_currency_pair)
                                .unwrap_or((dye_item_id, i64::from(count)))
                        } else {
                            (dye_item_id, i64::from(count))
                        };
                        (picked, next, price)
                    };
                    dye_cost(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        req.outfit_id,
                        price,
                        &mut debits,
                    )
                    .await?;
                    unsaved.has_unsaved = true;
                    unsaved.outfit_id = req.outfit_id;
                    unsaved.scheme_index = req.scheme_index;
                    unsaved.color = color;
                    unsaved.dye_item_id = dye_item_id;
                    unsaved.total_guarantee_dye_num = next_pity;
                    tx.save_unsaved_dye(ctx.player, &unsaved).await?;
                    let rsp = pb::OutfitDyeRsp {
                        status: OK,
                        outfit_id: req.outfit_id,
                        pos_color: Some(pos_color_wire(color)),
                        total_guarantee_dye_num: next_pity,
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    let progress = report(&mut tx, ctx, ProgressEvent::OutfitDyed).await?;
                    Ok((rsp, Some(progress)))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUTFIT_DYE_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(progress) = progress {
                            debits.push_notice(&mut out, ctx.catalog);
                            crate::progress_engine::publish(&mut out, progress);
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUTFIT_DYE_RSP,
                            code,
                            &pb::OutfitDyeRsp {
                                status: code,
                                outfit_id: req.outfit_id,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::OUT_FIT_DYE_SAVE_REQ => {
                let req: pb::OutFitDyeSaveReq = decode(frame.payload)?;
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    let mut unsaved = tx.load_unsaved_dye(ctx.player).await?;
                    if tx
                        .claim(ctx.player, ctx.request_key, "outfit_dye_save", &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                            .await?
                            .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, false));
                    }
                    if !unsaved.has_unsaved
                        || unsaved.outfit_id != req.outfit_id
                        || unsaved.scheme_index != req.scheme_index
                        || unsaved.color.pos != req.pos
                    {
                        return Err(DomainError::NotEligible.into());
                    }
                    let color = unsaved.color;
                    let mut items = Vec::new();
                    if req.is_save_dye_result {
                        let mut schemes = tx.load_dye_schemes(ctx.player, req.outfit_id).await?;
                        let mut target = schemes
                            .iter()
                            .find(|s| s.scheme_index == req.scheme_index)
                            .cloned()
                            .unwrap_or(FashionDyeSchemeRow {
                                scheme_index: req.scheme_index,
                                is_unlocked: true,
                                colors: Vec::new(),
                            });
                        target.is_unlocked = true;
                        if let Some(existing) =
                            target.colors.iter_mut().find(|c| c.pos == color.pos)
                        {
                            *existing = color;
                        } else {
                            target.colors.push(color);
                        }
                        tx.save_dye_scheme(ctx.player, req.outfit_id, &target)
                            .await?;
                        if let Some(pos) = schemes
                            .iter()
                            .position(|s| s.scheme_index == req.scheme_index)
                        {
                            schemes[pos] = target;
                        } else {
                            schemes.push(target);
                        }
                        items.push(outfit_detail(req.outfit_id, &schemes));
                    }
                    unsaved.has_unsaved = false;
                    tx.save_unsaved_dye(ctx.player, &unsaved).await?;
                    let rsp = pb::OutFitDyeSaveRsp {
                        status: OK,
                        scheme_index: req.scheme_index,
                        pos_color: Some(pos_color_wire(color)),
                        items,
                        is_save_dye_result: req.is_save_dye_result,
                    };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    Ok((rsp, true))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, committed)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUT_FIT_DYE_SAVE_RSP,
                            OK,
                            &rsp,
                        ));
                        if committed && !rsp.items.is_empty() {
                            crate::handlers::item_ops::push_pack_notice(&mut out, rsp.items, false);
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::OUT_FIT_DYE_SAVE_RSP,
                            code,
                            &pb::OutFitDyeSaveRsp {
                                status: code,
                                scheme_index: req.scheme_index,
                                is_save_dye_result: req.is_save_dye_result,
                                ..Default::default()
                            },
                        )))
                    }
                }
            }
            cmd::UPDATE_PLAYER_APPEARANCE_REQ => {
                let req: pb::UpdatePlayerAppearanceReq = decode(frame.payload)?;
                let Some(app) = req.appearance else {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::UPDATE_PLAYER_APPEARANCE_RSP,
                        BAD_REQ,
                        &pb::UpdatePlayerAppearanceRsp {
                            status: BAD_REQ,
                            appearance: None,
                        },
                    )));
                };
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let res = async {
                    if tx
                        .claim(
                            ctx.player,
                            ctx.request_key,
                            "update_player_appearance",
                            &payload,
                        )
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        return Ok((app, Vec::new(), Default::default()));
                    }
                    if app.avatar_frame != 0 {
                        if ctx.catalog.item_tag(app.avatar_frame) != Some(44) {
                            return Err(DomainError::AppearanceIneligible.into());
                        }
                        if tx.stackable_balance(ctx.player, app.avatar_frame).await? <= 0 {
                            return Err(DomainError::AppearanceIneligible.into());
                        }
                    }
                    if app.pendant != 0 {
                        if ctx.catalog.item_tag(app.pendant) != Some(43) {
                            return Err(DomainError::AppearanceIneligible.into());
                        }
                        if tx.stackable_balance(ctx.player, app.pendant).await? <= 0 {
                            return Err(DomainError::AppearanceIneligible.into());
                        }
                    }
                    tx.update_player_appearance(ctx.player, app.avatar_frame, app.pendant)
                        .await?;
                    let mut refreshed = Vec::new();
                    for id in [app.avatar_frame, app.pendant]
                        .into_iter()
                        .filter(|id| *id != 0)
                    {
                        refreshed.push(crate::handlers::item_ops::stack_detail(
                            ctx.catalog,
                            id,
                            tx.stackable_balance(ctx.player, id).await?,
                        ));
                    }
                    let progress = report(&mut tx, ctx, ProgressEvent::CaptainLookChanged).await?;
                    Ok((app, refreshed, progress))
                }
                .await;
                match finish(tx, res).await {
                    Ok((appearance, items, progress)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::UPDATE_PLAYER_APPEARANCE_RSP,
                            OK,
                            &pb::UpdatePlayerAppearanceRsp {
                                status: OK,
                                appearance: Some(appearance),
                            },
                        ));
                        crate::handlers::item_ops::push_pack_notice(&mut out, items, false);
                        crate::progress_engine::publish(&mut out, progress);
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::UPDATE_PLAYER_APPEARANCE_RSP,
                            code,
                            &pb::UpdatePlayerAppearanceRsp {
                                status: code,
                                appearance: None,
                            },
                        )))
                    }
                }
            }
            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ => {
                let req: pb::PhotoShareCopyFashionDyeReq = decode(frame.payload)?;
                let (Some(outfit), true) = (req.outfit.clone(), req.code > 0) else {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                        FAIL,
                        &pb::PhotoShareCopyFashionDyeRsp { status: FAIL },
                    )));
                };
                let outfit_id = outfit.outfit_id;
                let Some(scheme) = outfit.dye_schemes else {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                        FAIL,
                        &pb::PhotoShareCopyFashionDyeRsp { status: FAIL },
                    )));
                };
                let max_plans = ctx
                    .catalog
                    .global_config_u32("Fashion_ColoringPlan_Count")
                    .unwrap_or(5);
                if outfit_id == 0 || scheme.scheme_index >= max_plans {
                    return Ok(HandlerOutput::reply(OutboundCommand::message(
                        cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                        BAD_REQ,
                        &pb::PhotoShareCopyFashionDyeRsp { status: BAD_REQ },
                    )));
                }
                let mut colors = Vec::with_capacity(scheme.colors.len());
                for c in scheme.colors {
                    let Ok(valid) = (DyeColor {
                        pos: c.pos,
                        red: c.red,
                        green: c.green,
                        blue: c.blue,
                    })
                    .validate() else {
                        return Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                            BAD_REQ,
                            &pb::PhotoShareCopyFashionDyeRsp { status: BAD_REQ },
                        )));
                    };
                    colors.push(valid);
                }
                let payload = req.encode_to_vec();
                let mut tx = ctx.store.begin().await?;
                let mut debits = InventoryDebits::default();
                let scope = format!("photo_copy_dye:{}", req.code);
                let res = async {
                    if tx
                        .claim(ctx.player, ctx.request_key, &scope, &payload)
                        .await?
                        == MutationEffect::AlreadyApplied
                    {
                        let rsp: pb::PhotoShareCopyFashionDyeRsp =
                            replay(&mut tx, ctx.player, ctx.request_key)
                                .await?
                                .ok_or(DomainError::AlreadyClaimed)?;
                        return Ok((rsp, None));
                    }
                    let Some((_, meta_bytes)) = tx.load_shared_photo_metadata(req.code).await?
                    else {
                        return Err(DomainError::NotEligible.into());
                    };
                    let photo = pb::PhotoDetailInfo::decode(meta_bytes.as_slice())
                        .map_err(|_| StoreError::InvalidSceneRequest)?;
                    if !photo.outfits.is_empty()
                        && !photo.outfits.iter().any(|o| o.outfit_id == outfit_id)
                    {
                        return Err(DomainError::NotEligible.into());
                    }
                    ctx.catalog
                        .fashion_row(outfit_id)
                        .ok_or(StoreError::MissingConfig)?;
                    if !tx.owns_fashion(ctx.player, outfit_id).await? {
                        return Err(DomainError::NotEligible.into());
                    }
                    if scheme.scheme_index != 0 {
                        let owned_schemes = tx.load_dye_schemes(ctx.player, outfit_id).await?;
                        if !owned_schemes
                            .iter()
                            .any(|s| s.scheme_index == scheme.scheme_index && s.is_unlocked)
                        {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    let price = copy_dye_price(ctx.catalog)?;
                    dye_cost(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        outfit_id,
                        price,
                        &mut debits,
                    )
                    .await?;
                    tx.save_dye_scheme(
                        ctx.player,
                        outfit_id,
                        &FashionDyeSchemeRow {
                            scheme_index: scheme.scheme_index,
                            is_unlocked: true,
                            colors,
                        },
                    )
                    .await?;
                    let rsp = pb::PhotoShareCopyFashionDyeRsp { status: OK };
                    tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                        .await?;
                    let plans = tx.load_dye_schemes(ctx.player, outfit_id).await?;
                    Ok((rsp, Some(plans)))
                }
                .await;
                match finish(tx, res).await {
                    Ok((rsp, plans)) => {
                        let mut out = HandlerOutput::reply(OutboundCommand::message(
                            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                            OK,
                            &rsp,
                        ));
                        if let Some(plans) = plans {
                            let mut items = debits.details(ctx.catalog);
                            items.push(outfit_detail(outfit_id, &plans));
                            crate::handlers::item_ops::push_pack_notice(&mut out, items, false);
                        }
                        Ok(out)
                    }
                    Err(e) => {
                        let code = map_status(&e);
                        Ok(HandlerOutput::reply(OutboundCommand::message(
                            cmd::PHOTO_SHARE_COPY_FASHION_DYE_RSP,
                            code,
                            &pb::PhotoShareCopyFashionDyeRsp { status: code },
                        )))
                    }
                }
            }
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

fn copy_dye_price(catalog: &lh_catalog::Catalog) -> Result<(u32, i64), ServiceError> {
    if catalog
        .global_config("PhotoWall_CopyDye_Currency")
        .is_none()
    {
        return Ok((102, 50));
    }
    let values = catalog.global_config_str_list("PhotoWall_CopyDye_Currency");
    if values.len() >= 2 {
        let item_id = values[0]
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|&id| id != 0)
            .ok_or(StoreError::MissingConfig)?;
        let count = values[1]
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or(StoreError::MissingConfig)?;
        return Ok((item_id, count));
    }
    if values.len() == 1
        && let Some(pair) = parse_currency_pair(&values[0])
    {
        return Ok(pair);
    }
    Err(StoreError::MissingConfig.into())
}

fn outfit_detail(id: u32, schemes: &[FashionDyeSchemeRow]) -> pb::ItemDetail {
    pb::ItemDetail {
        main_item: Some(pb::ItemInfo {
            item_id: id,
            item_tag: pb::EBagItemTag::Fashion as i32,
            item: Some(pb::item_info::Item::Outfit(pb::Outfit {
                outfit_id: id,
                dye_schemes: schemes
                    .iter()
                    .map(crate::character_projection::dye_scheme_to_wire)
                    .collect(),
            })),
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn pos_color_wire(color: DyeColor) -> pb::PosColor {
    pb::PosColor {
        pos: color.pos,
        red: color.red,
        green: color.green,
        blue: color.blue,
    }
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}
