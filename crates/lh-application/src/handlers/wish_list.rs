//! The player's own shop wish list. The same rows answer the add/remove
//! command here and the list request in `boot`. Friends' lists and gifts live
//! on the online service, so nobody else can want an item locally.
use crate::{
    ServiceError, finish,
    handlers::{
        economy_and_inventory::{EconomyRepository, current_shop_pool},
        item_ops::{BAD_REQ, OK, map_status, reply_bytes},
    },
    ports::{CommandContext, HandlerOutput, Repository, StoreError, UnitOfWork},
    settlement::{SettlementReceiptRepository, record, recorded},
};
use lh_proto::{commands as cmd, pb};
use lh_types::PlayerId;
use prost::Message;
use serde::{Deserialize, Serialize};
use std::future::Future;

pub const ARCHIVE_KEY: &str = "lh:wish_list";

/// Field names follow `WishListInfo`, as the saved boot section spells them.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WishRow {
    pub shop_id: u32,
    pub grid_id: u32,
    pub pool_id: u32,
    pub create_time: i64,
}

pub trait WishListRepository: Repository {
    fn load_wish_list(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<WishRow>, StoreError>> + Send;
    fn save_wish_list(
        &mut self,
        player: PlayerId,
        rows: &[WishRow],
        now_ms: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

pub(crate) async fn operate<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>:
        WishListRepository + EconomyRepository + SettlementReceiptRepository,
{
    let req = pb::WishListOperateReq::decode(raw).map_err(|_| StoreError::InvalidSceneRequest)?;
    let reply = |status, pool_id| pb::WishListOperateRsp {
        status,
        operate_type: req.operate_type,
        shop_id: req.shop_id,
        grid_id: req.grid_id,
        pool_id,
    };
    let send = |rsp: &pb::WishListOperateRsp| {
        reply_bytes(cmd::WISH_LIST_OPERATE_RSP, rsp.status, rsp.encode_to_vec())
    };
    let add = match pb::WishListOperateType::try_from(req.operate_type) {
        Ok(pb::WishListOperateType::Add) => true,
        Ok(pb::WishListOperateType::Del) => false,
        _ => return Ok(send(&reply(BAD_REQ, 0))),
    };
    let limit = ctx
        .catalog
        .global_config_u32("WishListsMaximumNumber")
        .unwrap_or(30) as usize;
    let mut tx = ctx.store.begin().await?;
    // A refusal is an ordinary reply: nothing was written, so nothing is recorded.
    let res: Result<pb::WishListOperateRsp, ServiceError> = async {
        if let Some(rsp) = recorded(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "wish_list_operate",
            raw,
        )
        .await?
        {
            return Ok(rsp);
        }
        let mut rows = tx.load_wish_list(ctx.player).await?;
        let found = rows
            .iter()
            .position(|row| (row.shop_id, row.grid_id) == (req.shop_id, req.grid_id));
        let pool_id = match (add, found) {
            (true, Some(_)) => return Ok(reply(pb::StatusCode::WishListExist as i32, 0)),
            (false, None) => return Ok(reply(pb::StatusCode::WishListNotExist as i32, 0)),
            (true, None) if rows.len() >= limit => {
                return Ok(reply(pb::StatusCode::WishListLimit as i32, 0));
            }
            (true, None) => {
                let Some(pool_id) =
                    current_shop_pool(&mut tx, ctx, req.shop_id, req.grid_id).await?
                else {
                    return Ok(reply(pb::StatusCode::WishListShopErr as i32, 0));
                };
                rows.push(WishRow {
                    shop_id: req.shop_id,
                    grid_id: req.grid_id,
                    pool_id,
                    create_time: ctx.clock.unix_millis(),
                });
                pool_id
            }
            (false, Some(index)) => rows.remove(index).pool_id,
        };
        tx.save_wish_list(ctx.player, &rows, ctx.clock.unix_millis())
            .await?;
        record(&mut tx, ctx.player, ctx.request_key, reply(OK, pool_id)).await
    }
    .await;
    Ok(send(
        &finish(tx, res)
            .await
            .unwrap_or_else(|err| reply(map_status(&err), 0)),
    ))
}

/// Which friends want this item: none are reachable offline.
pub(crate) fn wanted_by_friends(raw: &[u8]) -> Result<HandlerOutput, ServiceError> {
    pb::WishListByShopIdReq::decode(raw).map_err(|_| StoreError::InvalidSceneRequest)?;
    Ok(reply_bytes(
        cmd::WISH_LIST_BY_SHOP_ID_RSP,
        OK,
        pb::WishListByShopIdRsp {
            status: OK,
            ..Default::default()
        }
        .encode_to_vec(),
    ))
}
