use crate::{MutationEffect, ports::Repository};
use crate::{
    ServiceError, finish,
    handlers::item_ops::{BatchInventoryRepository, OK, map_status, reply_bytes},
    layout::{LayoutChange, LayoutEdit, edit_layout},
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, StoreError, SubsystemHandler,
        UnitOfWork,
    },
    state::GardenAccess,
};
use lh_domain::{
    DomainError, Placement,
    economy::cn_day_number,
    garden_activity::{validate_daily_like_cap, validate_garden_password, validate_scheme_name},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use std::{collections::BTreeMap, future::Future};

pub struct GardenAndHousing;

#[derive(Clone, Debug)]
pub struct GardenLikeRecord {
    pub player_id: PlayerId,
    pub name: String,
    pub head_id: u32,
    pub like_num: u32,
    pub sign: String,
}

pub trait GardenReader: Sync {
    fn garden_access(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<Option<GardenAccess>, StoreError>> + Send;

    fn garden_like_records(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<Vec<GardenLikeRecord>, StoreError>> + Send;

    fn list_garden_schemes(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<BTreeMap<u32, String>, StoreError>> + Send;

    fn list_scheme_furniture_items(
        &self,
        owner: PlayerId,
        scheme_id: u32,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;
}

pub trait GardenRepository:
    crate::handlers::progression::ProgressionRepository + BatchInventoryRepository
{
    fn set_garden_access(
        &mut self,
        owner: PlayerId,
        is_open: bool,
        password: &str,
        expire_time: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn record_garden_like(
        &mut self,
        actor: PlayerId,
        target_owner: PlayerId,
        like_day: i64,
        daily_cap: u32,
        now: i64,
    ) -> impl Future<Output = Result<Option<(u32, i64)>, StoreError>> + Send;

    fn rename_garden_scheme(
        &mut self,
        owner: PlayerId,
        scheme_id: u32,
        name: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn replace_room_decor(
        &mut self,
        owner: PlayerId,
        entries: &[(u32, u32, u32)],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for GardenAndHousing
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::SWITCH_GARDEN_STATUS_REQ,
        cmd::DO_LIKES_REQ,
        cmd::GARDEN_LIKE_RECORD_REQ,
        cmd::HANDING_FURNITURE_REQ,
        cmd::TAKE_OUT_HANDING_FURNITURE_REQ,
        cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
        cmd::GARDEN_FURNITURE_SAVE_REQ,
        cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ,
        cmd::GARDEN_SCHEME_FURNITURE_LIST_REQ,
        cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_REQ,
        cmd::GARDEN_FURNITURE_SCHEME_REQ,
        cmd::SET_ROOM_DECOR_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::SWITCH_GARDEN_STATUS_REQ => handle_switch_status(ctx, frame).await,
            cmd::DO_LIKES_REQ => handle_do_likes(ctx).await,
            cmd::GARDEN_LIKE_RECORD_REQ => handle_like_record(ctx).await,
            cmd::HANDING_FURNITURE_REQ => handle_handing_furniture(ctx, frame).await,
            cmd::TAKE_OUT_HANDING_FURNITURE_REQ => handle_take_out_handing(ctx, frame).await,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ => handle_remove_all(ctx).await,
            cmd::GARDEN_FURNITURE_SAVE_REQ => handle_save_scheme(ctx, frame).await,
            cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ => handle_apply_scheme(ctx, frame).await,
            cmd::GARDEN_SCHEME_FURNITURE_LIST_REQ => handle_scheme_list(ctx, frame).await,
            cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_REQ => handle_scheme_set_name(ctx, frame).await,
            cmd::GARDEN_FURNITURE_SCHEME_REQ => handle_schemes(ctx).await,
            cmd::SET_ROOM_DECOR_REQ => handle_room_decor(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

fn require_garden_owner<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
) -> Result<PlayerId, ServiceError> {
    ctx.garden_access.write_owner()
}

async fn handle_switch_status<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::SwitchGardenStatusReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::SWITCH_GARDEN_STATUS_RSP,
                status,
                pb::SwitchGardenStatusRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ));
        }
    };
    let pwd_len = usize::try_from(
        ctx.catalog
            .global_config_u32("GardenPasswordLen")
            .unwrap_or(4),
    )
    .unwrap_or(4);
    let expire_secs = i64::from(
        ctx.catalog
            .global_config_u32("GardenPasswordExpireTime")
            .unwrap_or(259_200),
    );
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::SwitchGardenStatusRsp, ServiceError> = async {
        let pwd = validate_garden_password(req.is_open, &req.password, pwd_len)?;
        let expire = if pwd.is_empty() {
            0
        } else {
            ctx.clock.unix_seconds().saturating_add(expire_secs)
        };
        tx.set_garden_access(owner, req.is_open, &pwd, expire)
            .await?;
        Ok(pb::SwitchGardenStatusRsp {
            status: OK,
            is_open: req.is_open,
            password: pwd,
            password_expire_time: expire,
        })
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(reply_bytes(
            cmd::SWITCH_GARDEN_STATUS_RSP,
            OK,
            rsp.encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::SWITCH_GARDEN_STATUS_RSP,
                status,
                pb::SwitchGardenStatusRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_do_likes<S>(ctx: &CommandContext<'_, S>) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let Some(target_owner) = ctx.garden_access.read_owner() else {
        let status = map_status(&DomainError::Placement.into());
        return Ok(reply_bytes(
            cmd::DO_LIKES_RSP,
            status,
            pb::DoLikesRsp {
                status,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let daily_cap = ctx.catalog.global_config_u32("HomeLikesNum").unwrap_or(10);
    let now = ctx.clock.unix_seconds();
    let day = cn_day_number(now);
    let mut tx = ctx.store.begin().await?;
    let res: Result<(u32, i64, crate::progress_engine::Delta), ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "garden_like", &[])
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let Some((used_today, total_likes)) = tx
            .record_garden_like(ctx.player, target_owner, day, daily_cap, now)
            .await?
        else {
            validate_daily_like_cap(daily_cap, daily_cap)?;
            unreachable!();
        };
        let delta = crate::progress_engine::consume(
            &mut tx,
            ctx,
            ctx.request_key,
            vec![lh_domain::progress_fact::ProgressEvent::GardenLiked],
        )
        .await?;
        Ok((daily_cap.saturating_sub(used_today), total_likes, delta))
    }
    .await;
    match finish(tx, res).await {
        Ok((left, total, delta)) => {
            let mut out = reply_bytes(
                cmd::DO_LIKES_RSP,
                OK,
                pb::DoLikesRsp {
                    status: OK,
                    left_like_nums: left,
                    like_nums: total,
                }
                .encode_to_vec(),
            );
            crate::progress_engine::publish(&mut out, delta);
            Ok(out)
        }
        Err(err) => {
            let status =
                super::item_ops::map_limit_or_status(&err, pb::StatusCode::TipsLikesNumLimit);
            Ok(reply_bytes(
                cmd::DO_LIKES_RSP,
                status,
                pb::DoLikesRsp {
                    status,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_like_record<S>(ctx: &CommandContext<'_, S>) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let rows = if let Some(owner) = ctx.garden_access.read_owner() {
        ctx.store.garden_like_records(owner).await?
    } else {
        Vec::new()
    };
    let rsp = pb::GardenLikeRecordRsp {
        status: OK,
        record: rows
            .into_iter()
            .map(|r| pb::GardenLikeRecordInfo {
                player_id: r.player_id.0,
                name: r.name,
                head: r.head_id,
                like_num: r.like_num,
                sign: r.sign,
                team_leader_badge: 0,
            })
            .collect(),
    };
    Ok(reply_bytes(
        cmd::GARDEN_LIKE_RECORD_RSP,
        OK,
        rsp.encode_to_vec(),
    ))
}

fn stock_notices(out: &mut HandlerOutput, change: LayoutChange) {
    for (item_id, num) in change.stock {
        out.push_notice(
            cmd::FURNITURE_ITEM_CHANGE_NOTICE,
            pb::FurnitureItemChangeNotice {
                status: OK,
                furniture_item_info: Some(pb::BaseItem { item_id, num }),
            }
            .encode_to_vec(),
        );
    }
}

async fn handle_handing_furniture<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::HandingFurnitureReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    if req.item_id == 0
        || (!ctx.catalog.rows("HomeItem", "home_item").is_empty()
            && ctx.catalog.home_item_row(req.item_id).is_none())
    {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::HANDING_FURNITURE_RSP,
            status,
            pb::HandingFurnitureRsp {
                status,
                furniture_id: 0,
            }
            .encode_to_vec(),
        ));
    }
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::HANDING_FURNITURE_RSP,
                status,
                pb::HandingFurnitureRsp {
                    status,
                    furniture_id: 0,
                }
                .encode_to_vec(),
            ));
        }
    };
    match edit_layout(
        ctx.store,
        owner,
        ctx.request_key,
        LayoutEdit::Hold(req.item_id),
        ctx.catalog,
    )
    .await
    {
        Ok(change) => {
            let replayed = change.replay;
            let mut out = reply_bytes(
                cmd::HANDING_FURNITURE_RSP,
                OK,
                pb::HandingFurnitureRsp {
                    status: OK,
                    furniture_id: change.hand_id,
                }
                .encode_to_vec(),
            );
            stock_notices(&mut out, change);
            if !replayed {
                let mut tx = ctx.store.begin().await?;
                let progress = crate::progress_engine::consume(
                    &mut tx,
                    ctx,
                    ctx.request_key,
                    vec![lh_domain::progress_fact::ProgressEvent::FurnitureHanded],
                )
                .await;
                let progress = crate::finish(tx, progress).await?;
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::HANDING_FURNITURE_RSP,
                status,
                pb::HandingFurnitureRsp {
                    status,
                    furniture_id: 0,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_take_out_handing<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::TakeOutHandingFurnitureReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
                status,
                pb::TakeOutHandingFurnitureRsp {
                    status,
                    furniture_id: req.furniture_id,
                }
                .encode_to_vec(),
            ));
        }
    };
    match edit_layout(
        ctx.store,
        owner,
        ctx.request_key,
        LayoutEdit::Cancel(req.furniture_id),
        ctx.catalog,
    )
    .await
    {
        Ok(change) => {
            let mut out = reply_bytes(
                cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
                OK,
                pb::TakeOutHandingFurnitureRsp {
                    status: OK,
                    furniture_id: req.furniture_id,
                }
                .encode_to_vec(),
            );
            stock_notices(&mut out, change);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
                status,
                pb::TakeOutHandingFurnitureRsp {
                    status,
                    furniture_id: req.furniture_id,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_remove_all<S>(ctx: &CommandContext<'_, S>) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
                status,
                pb::GardenFurnitureRemoveAllRsp { status }.encode_to_vec(),
            ));
        }
    };
    match edit_layout(
        ctx.store,
        owner,
        ctx.request_key,
        LayoutEdit::Clear,
        ctx.catalog,
    )
    .await
    {
        Ok(change) => {
            let mut out = reply_bytes(
                cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
                OK,
                pb::GardenFurnitureRemoveAllRsp { status: OK }.encode_to_vec(),
            );
            push_furniture_batch(&mut out, owner, change)?;
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
                status,
                pb::GardenFurnitureRemoveAllRsp { status }.encode_to_vec(),
            ))
        }
    }
}

async fn handle_save_scheme<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::GardenFurnitureSaveReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_SAVE_RSP,
                status,
                pb::GardenFurnitureSaveRsp {
                    status,
                    scheme_id: req.scheme_id,
                }
                .encode_to_vec(),
            ));
        }
    };
    if req.scheme_id == 0 {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::GARDEN_FURNITURE_SAVE_RSP,
            status,
            pb::GardenFurnitureSaveRsp {
                status,
                scheme_id: req.scheme_id,
            }
            .encode_to_vec(),
        ));
    }
    match edit_layout(
        ctx.store,
        owner,
        ctx.request_key,
        LayoutEdit::Save(req.scheme_id),
        ctx.catalog,
    )
    .await
    {
        Ok(_) => Ok(reply_bytes(
            cmd::GARDEN_FURNITURE_SAVE_RSP,
            OK,
            pb::GardenFurnitureSaveRsp {
                status: OK,
                scheme_id: req.scheme_id,
            }
            .encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_SAVE_RSP,
                status,
                pb::GardenFurnitureSaveRsp {
                    status,
                    scheme_id: req.scheme_id,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_apply_scheme<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::GardenFurnitureApplySchemeReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
                status,
                pb::GardenFurnitureApplySchemeRsp {
                    status,
                    scheme_id: req.scheme_id,
                }
                .encode_to_vec(),
            ));
        }
    };
    match edit_layout(
        ctx.store,
        owner,
        ctx.request_key,
        LayoutEdit::Apply(req.scheme_id),
        ctx.catalog,
    )
    .await
    {
        Ok(change) => {
            let mut out = reply_bytes(
                cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
                OK,
                pb::GardenFurnitureApplySchemeRsp {
                    status: OK,
                    scheme_id: req.scheme_id,
                }
                .encode_to_vec(),
            );
            push_furniture_batch(&mut out, owner, change)?;
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
                status,
                pb::GardenFurnitureApplySchemeRsp {
                    status,
                    scheme_id: req.scheme_id,
                }
                .encode_to_vec(),
            ))
        }
    }
}

fn push_furniture_batch(
    output: &mut HandlerOutput,
    owner: PlayerId,
    change: LayoutChange,
) -> Result<(), ServiceError> {
    if change.replay {
        return Ok(());
    }
    let placements = change
        .placements
        .iter()
        .copied()
        .map(furniture_details)
        .collect::<Result<_, _>>()?;
    output.push_notice(
        cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE,
        pb::GardenFurnitureBatchUpdateNotice {
            status: OK,
            player_id: owner.0,
            furniture_point_num: change.points,
            new_furniture_list: placements,
        }
        .encode_to_vec(),
    );
    for &actor in &change.vacated {
        output.push_notice(
            cmd::GARDEN_PLACE_CHARACTER_NOTICE,
            pb::GardenPlaceCharacterNotice {
                status: OK,
                remove_character_id: actor,
                ..Default::default()
            }
            .encode_to_vec(),
        );
    }
    stock_notices(output, change);
    Ok(())
}

pub fn furniture_details(placement: Placement) -> Result<pb::FurnitureDetailsInfo, DomainError> {
    Ok(pb::FurnitureDetailsInfo {
        furniture_id: placement.id().0,
        furniture_item_id: placement.item().0,
        pos: Some(furniture_vector(placement.position())?),
        rotation: Some(furniture_vector(placement.rotation())?),
        layer_num: placement.layer(),
    })
}

fn furniture_vector(value: [f64; 3]) -> Result<pb::Vector3, DomainError> {
    // The CN HomeSystem divides furniture coordinates and rotation by 100.
    let xyz = value.map(|coord| (coord * 100.0).round());
    if !xyz
        .iter()
        .all(|&coord| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&coord))
    {
        return Err(DomainError::Placement);
    }
    let [x, y, z] = xyz.map(|coord| coord as i32);
    Ok(pb::Vector3 {
        x,
        y,
        z,
        decimal_places: 2,
    })
}

async fn handle_scheme_list<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::GardenSchemeFurnitureListReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let items = if let Some(owner) = ctx.garden_access.read_owner() {
        ctx.store
            .list_scheme_furniture_items(owner, req.scheme_id)
            .await?
    } else {
        Vec::new()
    };
    Ok(reply_bytes(
        cmd::GARDEN_SCHEME_FURNITURE_LIST_RSP,
        OK,
        pb::GardenSchemeFurnitureListRsp {
            status: OK,
            scheme_id: req.scheme_id,
            furniture_item_id: items,
        }
        .encode_to_vec(),
    ))
}

async fn handle_scheme_set_name<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req = pb::GardenFurnitureSchemeSetNameReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_RSP,
                status,
                pb::GardenFurnitureSchemeSetNameRsp {
                    status,
                    scheme_id: req.scheme_id,
                    name: String::new(),
                }
                .encode_to_vec(),
            ));
        }
    };
    let mut tx = ctx.store.begin().await?;
    let res: Result<String, ServiceError> = async {
        let name = validate_scheme_name(&req.name)?;
        if !tx.rename_garden_scheme(owner, req.scheme_id, &name).await? {
            return Err(DomainError::MissingConfig.into());
        }
        Ok(name)
    }
    .await;
    match finish(tx, res).await {
        Ok(name) => Ok(reply_bytes(
            cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_RSP,
            OK,
            pb::GardenFurnitureSchemeSetNameRsp {
                status: OK,
                scheme_id: req.scheme_id,
                name,
            }
            .encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::GARDEN_FURNITURE_SCHEME_SET_NAME_RSP,
                status,
                pb::GardenFurnitureSchemeSetNameRsp {
                    status,
                    scheme_id: req.scheme_id,
                    name: String::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_schemes<S>(ctx: &CommandContext<'_, S>) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let schemes = if let Some(owner) = ctx.garden_access.read_owner() {
        ctx.store.list_garden_schemes(owner).await?
    } else {
        BTreeMap::new()
    };
    Ok(reply_bytes(
        cmd::GARDEN_FURNITURE_SCHEME_RSP,
        OK,
        pb::GardenFurnitureSchemeRsp {
            status: OK,
            schemes,
        }
        .encode_to_vec(),
    ))
}

async fn handle_room_decor<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GardenReader,
    for<'a> S::Transaction<'a>: GardenRepository,
{
    let req =
        pb::SetRoomDecorReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let owner = match require_garden_owner(ctx) {
        Ok(o) => o,
        Err(e) => {
            let status = map_status(&e);
            return Ok(reply_bytes(
                cmd::SET_ROOM_DECOR_RSP,
                status,
                pb::SetRoomDecorRsp { status }.encode_to_vec(),
            ));
        }
    };
    let entries: Vec<(u32, u32, u32)> = req
        .decor_list
        .iter()
        .map(|d| (d.decor_id, d.pos_id, d.item_id))
        .collect();
    let validate_catalog = !ctx.catalog.rows("HomeItem", "room_decor").is_empty();
    if validate_catalog
        && entries
            .iter()
            .any(|&(did, pid, _)| !ctx.catalog.room_decor_valid(did, pid))
    {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::SET_ROOM_DECOR_RSP,
            status,
            pb::SetRoomDecorRsp { status }.encode_to_vec(),
        ));
    }
    let mut tx = ctx.store.begin().await?;
    let res: Result<(), ServiceError> = tx
        .replace_room_decor(owner, &entries)
        .await
        .map_err(Into::into);
    match finish(tx, res).await {
        Ok(()) => {
            let mut out = reply_bytes(
                cmd::SET_ROOM_DECOR_RSP,
                OK,
                pb::SetRoomDecorRsp { status: OK }.encode_to_vec(),
            );
            out.push_notice(
                cmd::ROOM_DECOR_NOTICE,
                pb::RoomDecorNotice {
                    status: OK,
                    decor_list: req.decor_list,
                }
                .encode_to_vec(),
            );
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::SET_ROOM_DECOR_RSP,
                status,
                pb::SetRoomDecorRsp { status }.encode_to_vec(),
            ))
        }
    }
}
