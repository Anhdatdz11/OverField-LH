//! `GenericGameA`: one packet that carries several unrelated commands, told
//! apart by `generic_msg_id`. A command that nothing here carries out is
//! refused, never acknowledged.
use crate::{
    ServiceError, finish,
    handlers::{
        exploration::ExplorationRepository,
        fashion_and_appearance::{
            FashionAppearanceRepository, push_dye_schemes, reroll_dye_pattern, unlock_dye_scheme,
            unlock_dye_status,
        },
        item_ops::{BAD_REQ, FAIL, InventoryDebits, OK, map_status, reply_bytes},
        world_and_scene::{SceneReader, SceneRepository},
    },
    ports::{CommandContext, HandlerOutput, StoreError, UnitOfWork},
    settlement::{record, recorded},
};
use lh_domain::DomainError;
use lh_proto::{
    commands as cmd,
    pb::{self, GenericMsgId},
};
use prost::Message;

const PREFER_CHANNEL_KEY: &str = "lh:prefer_channel_type";

fn reply(status: i32, id: u32, params: Vec<pb::CommonParam>) -> pb::GenericGameARsp {
    pb::GenericGameARsp {
        status,
        generic_msg_id: id,
        params,
        ..Default::default()
    }
}

fn send(rsp: &pb::GenericGameARsp) -> HandlerOutput {
    reply_bytes(cmd::GENERIC_GAME_A_RSP, rsp.status, rsp.encode_to_vec())
}

fn param(req: &pb::GenericGameAReq, index: usize) -> Result<u32, ServiceError> {
    req.params
        .get(index)
        .and_then(|p| u32::try_from(p.int_value).ok())
        .ok_or_else(|| DomainError::InvalidInput.into())
}

fn positive(value: u32) -> Result<u32, ServiceError> {
    if value == 0 {
        return Err(DomainError::InvalidInput.into());
    }
    Ok(value)
}

pub(crate) async fn handle<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + SceneReader,
    for<'a> S::Transaction<'a>:
        SceneRepository + FashionAppearanceRepository + ExplorationRepository,
{
    let mut req = pb::GenericGameAReq::decode(raw).map_err(|_| StoreError::InvalidSceneRequest)?;
    let id = req.generic_msg_id;
    let command = i32::try_from(id)
        .ok()
        .and_then(|id| GenericMsgId::try_from(id).ok());
    let command = match command {
        Some(GenericMsgId::GetPlayerPreferChannelType) => {
            // The settings screen reads params[0] without checking the length.
            let saved = ctx
                .store
                .archive_value(ctx.player, PREFER_CHANNEL_KEY)
                .await?;
            let value = saved.and_then(|v| v.parse().ok()).unwrap_or(0);
            return Ok(send(&reply(
                OK,
                id,
                vec![pb::CommonParam {
                    param_type: pb::CommonParamType::Int as i32,
                    int_value: value,
                    ..Default::default()
                }],
            )));
        }
        Some(
            command @ (GenericMsgId::DungeonMulti
            | GenericMsgId::PaymentAddDyeScheme
            | GenericMsgId::ResetDyeParameter
            | GenericMsgId::SetPlayerPreferChannelType),
        ) => command,
        _ => {
            tracing::warn!(
                player_id = ctx.player.0,
                generic_msg_id = id,
                params_len = req.params.len(),
                "generic game A command is not implemented"
            );
            return Ok(send(&reply(FAIL, id, req.params)));
        }
    };

    let now_ms = ctx.clock.unix_millis();
    let mut debits = InventoryDebits::default();
    let mut tx = ctx.store.begin().await?;
    let res: Result<_, ServiceError> = async {
        if let Some(rsp) =
            recorded(&mut tx, ctx.player, ctx.request_key, "generic_game_a", raw).await?
        {
            return Ok((rsp, None));
        }
        let mut unlocked = None;
        match command {
            GenericMsgId::DungeonMulti => {
                let dungeon_id = positive(param(&req, 0)?)?;
                let rate = param(&req, 1)?;
                if !(1..=3).contains(&rate) {
                    return Err(DomainError::InvalidInput.into());
                }
                ctx.catalog
                    .dungeon_row(dungeon_id)
                    .ok_or(StoreError::MissingConfig)?;
                tx.clear_dungeon_multi(ctx.player).await?;
                let key = format!("dungeon_multi:{dungeon_id}");
                tx.set_archive(ctx.player, &key, &rate.to_string(), now_ms)
                    .await?;
            }
            GenericMsgId::PaymentAddDyeScheme => {
                let outfit_id = positive(param(&req, 0)?)?;
                let schemes = unlock_dye_scheme(
                    &mut tx,
                    ctx.catalog,
                    ctx.player,
                    outfit_id,
                    None,
                    &mut debits,
                )
                .await?;
                unlocked = Some((outfit_id, schemes));
            }
            GenericMsgId::ResetDyeParameter => {
                let outfit_id = positive(param(&req, 0)?)?;
                reroll_dye_pattern(&mut tx, ctx.player, outfit_id, now_ms).await?;
            }
            // The switch on the settings screen sends 0 or 1.
            GenericMsgId::SetPlayerPreferChannelType => {
                let value = param(&req, 0)?;
                if value > 1 {
                    return Err(DomainError::InvalidInput.into());
                }
                tx.set_archive(ctx.player, PREFER_CHANNEL_KEY, &value.to_string(), now_ms)
                    .await?;
            }
            _ => return Err(DomainError::InvalidInput.into()),
        }
        let mut rsp = reply(OK, id, std::mem::take(&mut req.params));
        rsp.param_map = std::mem::take(&mut req.param_map);
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, unlocked))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, unlocked)) => {
            let mut out = send(&rsp);
            if let Some((outfit_id, schemes)) = unlocked {
                push_dye_schemes(&mut out, ctx.catalog, outfit_id, &schemes, &debits);
            }
            Ok(out)
        }
        Err(err) => {
            let status = match command {
                GenericMsgId::PaymentAddDyeScheme => unlock_dye_status(&err),
                _ => map_status(&err),
            };
            tracing::warn!(
                player_id = ctx.player.0,
                generic_msg_id = id,
                status,
                bad_request = status == BAD_REQ,
                reason = %err,
                "generic game A rejected"
            );
            Ok(send(&reply(status, id, req.params)))
        }
    }
}
