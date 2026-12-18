use crate::{
    MutationEffect, ServiceError, finish,
    handlers::item_ops::{map_status, reply_bytes},
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, replay},
};
use lh_domain::{
    DomainError,
    companions::{CompanionsLocalRules, distance_sq_meters, vector_to_meters},
    scene::{ARCHIVE_KEY_BYTES, ARCHIVE_VALUE_BYTES, ScenePose, SceneRoom, SceneSeat},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

const OK: i32 = pb::StatusCode::Ok as i32;
const BAD_REQ: i32 = pb::StatusCode::BadReq as i32;

pub struct WorldArchive;

#[derive(Clone, Debug, Default)]
pub struct CampFireRow {
    pub campfire_id: u32,
    pub player_id: u32,
    pub scene_id: u32,
    pub channel_id: u32,
    pub action_id: u32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub pos_z: i32,
    pub pos_dp: i32,
    pub rot_x: i32,
    pub rot_y: i32,
    pub rot_z: i32,
    pub rot_dp: i32,
    pub place_time: i64,
    pub expire_time: i64,
}

pub fn campfire_to_wire(r: &CampFireRow) -> pb::CampFire {
    pb::CampFire {
        pos: Some(pb::Vector3 {
            x: r.pos_x,
            y: r.pos_y,
            z: r.pos_z,
            decimal_places: u32::try_from(r.pos_dp.max(0)).unwrap_or(0),
        }),
        rot: Some(pb::Vector3 {
            x: r.rot_x,
            y: r.rot_y,
            z: r.rot_z,
            decimal_places: u32::try_from(r.rot_dp.max(0)).unwrap_or(0),
        }),
        id: r.campfire_id,
        player_id: r.player_id,
        place_time: r.place_time,
        action_id: r.action_id,
    }
}

pub trait SceneReader: Sync {
    fn archive_value(
        &self,
        player: PlayerId,
        key: &str,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
    fn scene_pose(
        &self,
        player: PlayerId,
        scene: u32,
    ) -> impl Future<Output = Result<ScenePose, StoreError>> + Send;
    fn scene_characters(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
    fn chair_layout(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
    fn placed_chairs(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<BTreeMap<i64, u32>, StoreError>> + Send;
    fn character_seats(
        &self,
        owner: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, SceneSeat)>, StoreError>> + Send;
}

pub trait SceneRepository:
    crate::handlers::progression::ProgressionRepository + SettlementReceiptRepository + Repository
{
    fn set_archive(
        &mut self,
        player: PlayerId,
        key: &str,
        value: &str,
        time: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn clear_dungeon_multi(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn enter_scene(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        pose: ScenePose,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn write_scene_record(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        pose: ScenePose,
        record: &[u8],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn place_character(
        &mut self,
        player: PlayerId,
        character: u32,
        seat: SceneSeat,
        remove: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn prune_expired_campfires_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn list_room_campfires_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> impl Future<Output = Result<Vec<CampFireRow>, StoreError>> + Send;
    #[expect(clippy::too_many_arguments)]
    fn place_campfire(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        action_id: u32,
        pos: [i32; 3],
        pos_dp: i32,
        rot: [i32; 3],
        rot_dp: i32,
        place_time: i64,
        expire_time: i64,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
    fn remove_campfire(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        campfire_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for WorldArchive
where
    S: UnitOfWork + SceneReader,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::GET_ARCHIVE_INFO_REQ,
        cmd::SET_ARCHIVE_INFO_REQ,
        cmd::NPC_TALK_REQ,
        cmd::POP_EMOJI_REQ,
        cmd::PLACE_CAMP_FIRE_REQ,
        cmd::SCENE_INTER_ACTION_PLAY_STATUS_REQ,
        cmd::REMOVE_CAMP_FIRE_REQ,
        cmd::SEND_ACTION_REQ,
        cmd::CLAP_REQ,
        cmd::THROW_DICE_REQ,
        cmd::ACTION_STUDY_REQ,
        cmd::GENERIC_GAME_A_REQ,
        cmd::GENERIC_SCENE_A_REQ,
        cmd::GENERIC_SCENE_B_REQ,
        cmd::UNFREEZE_PLAYER_ACTION_REQ,
        cmd::CHANGE_MUSICAL_ITEM_REQ,
        cmd::PLAY_MUSIC_NOTE_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        let out = match frame.msg_id {
            cmd::GET_ARCHIVE_INFO_REQ => {
                let req = pb::GetArchiveInfoReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let (status, key, value) = if valid_key(&req.key) {
                    let value = ctx
                        .store
                        .archive_value(ctx.player, &req.key)
                        .await?
                        .unwrap_or_default();
                    (OK, req.key, value)
                } else {
                    (BAD_REQ, String::new(), String::new())
                };
                reply_bytes(
                    cmd::GET_ARCHIVE_INFO_RSP,
                    status,
                    pb::GetArchiveInfoRsp { status, key, value }.encode_to_vec(),
                )
            }
            cmd::SET_ARCHIVE_INFO_REQ => {
                let req = pb::SetArchiveInfoReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let (status, key, value) =
                    if !valid_key(&req.key) || req.value.len() > ARCHIVE_VALUE_BYTES {
                        (BAD_REQ, String::new(), String::new())
                    } else {
                        match set_archive(ctx, &req).await {
                            Ok(()) => (OK, req.key, req.value),
                            Err(ServiceError::Store(StoreError::IdempotencyConflict)) => {
                                (BAD_REQ, req.key, String::new())
                            }
                            Err(error) => return Err(error),
                        }
                    };
                reply_bytes(
                    cmd::SET_ARCHIVE_INFO_RSP,
                    status,
                    pb::SetArchiveInfoRsp { status, key, value }.encode_to_vec(),
                )
            }
            cmd::NPC_TALK_REQ => {
                let req = pb::NpcTalkReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let mechanism = ctx.catalog.row("Mechanism", "mechanism", req.id);
                let talk_40 = ctx.catalog.has_talk_condition_40(req.id);
                let status = if req.talk_type == 1 && mechanism.is_none() && !talk_40 {
                    BAD_REQ
                } else {
                    OK
                };
                let mut out = reply_bytes(
                    cmd::NPC_TALK_RSP,
                    status,
                    pb::NpcTalkRsp { status }.encode_to_vec(),
                );
                if status == OK {
                    let mut tx = ctx.store.begin().await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![lh_domain::progress_fact::ProgressEvent::Talked { id: req.id }],
                    )
                    .await;
                    crate::progress_engine::publish(&mut out, finish(tx, progress).await?);
                }
                out
            }
            cmd::POP_EMOJI_REQ => {
                let req = pb::PopEmojiReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let status = if !ctx.catalog.rows("Expression", "expression").is_empty()
                    && ctx.catalog.expression_row(req.emoji_id).is_none()
                {
                    BAD_REQ
                } else {
                    OK
                };
                let mut out = reply_bytes(
                    cmd::POP_EMOJI_RSP,
                    status,
                    pb::PopEmojiRsp { status }.encode_to_vec(),
                );
                if status == OK {
                    out.push_notice(
                        cmd::POP_EMOJI_NOTICE,
                        pb::PopEmojiNotice {
                            status: OK,
                            emoji_id: req.emoji_id,
                            from_player_id: ctx.player.0,
                        }
                        .encode_to_vec(),
                    );
                }
                if status == OK && ctx.catalog.expression_row(req.emoji_id).is_some() {
                    let mut tx = ctx.store.begin().await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![lh_domain::progress_fact::ProgressEvent::ActionPerformed {
                            action_id: req.emoji_id,
                            emotion: false,
                        }],
                    )
                    .await;
                    crate::progress_engine::publish(&mut out, finish(tx, progress).await?);
                }
                out
            }
            cmd::PLACE_CAMP_FIRE_REQ => handle_place_campfire(ctx, frame).await?,
            cmd::SCENE_INTER_ACTION_PLAY_STATUS_REQ => {
                let req = pb::SceneInterActionPlayStatusReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let mut out = reply_bytes(
                    cmd::SCENE_INTER_ACTION_PLAY_STATUS_RSP,
                    OK,
                    pb::SceneInterActionPlayStatusRsp { status: OK }.encode_to_vec(),
                );
                out.push_notice(
                    cmd::SCENE_INTER_ACTION_PLAY_STATUS_NOTICE,
                    pb::SceneInterActionPlayStatusNotice {
                        status: OK,
                        action_status: req.action_status,
                        push_type: req.push_type,
                        player_id: ctx.player.0,
                    }
                    .encode_to_vec(),
                );
                out
            }
            cmd::REMOVE_CAMP_FIRE_REQ => handle_remove_campfire(ctx, frame).await?,
            cmd::SEND_ACTION_REQ => {
                let req = pb::SendActionReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let status = if !ctx.catalog.rows("Action", "action_info").is_empty()
                    && ctx.catalog.action_row(req.action_id).is_none()
                {
                    BAD_REQ
                } else {
                    OK
                };
                let mut out = reply_bytes(
                    cmd::SEND_ACTION_RSP,
                    status,
                    pb::SendActionRsp { status }.encode_to_vec(),
                );
                if status == OK {
                    out.push_notice(
                        cmd::SEND_ACTION_NOTICE,
                        pb::SendActionNotice {
                            status: OK,
                            action_id: req.action_id,
                            from_player_id: ctx.player.0,
                            ..Default::default()
                        }
                        .encode_to_vec(),
                    );
                }
                if status == OK && ctx.catalog.action_row(req.action_id).is_some() {
                    let mut tx = ctx.store.begin().await?;
                    let progress = crate::progress_engine::consume(
                        &mut tx,
                        ctx,
                        ctx.request_key,
                        vec![lh_domain::progress_fact::ProgressEvent::ActionPerformed {
                            action_id: req.action_id,
                            emotion: true,
                        }],
                    )
                    .await;
                    crate::progress_engine::publish(&mut out, finish(tx, progress).await?);
                }
                out
            }
            cmd::CLAP_REQ => {
                let req = pb::ClapReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let mut out = reply_bytes(
                    cmd::CLAP_RSP,
                    OK,
                    pb::ClapRsp {
                        status: OK,
                        movement_id: req.movement_id,
                        is_cancel: req.is_cancel,
                    }
                    .encode_to_vec(),
                );
                if !req.is_cancel {
                    out.push_notice(
                        cmd::CLAP_RESULT_NOTICE,
                        pb::ClapResultNotice {
                            status: OK,
                            matched_player_id_lst: vec![ctx.player.0],
                            movement_id: req.movement_id,
                        }
                        .encode_to_vec(),
                    );
                }
                out
            }
            cmd::THROW_DICE_REQ => {
                let req = pb::ThrowDiceReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let pips = req.pips.clamp(1, 6);
                let mut out = reply_bytes(
                    cmd::THROW_DICE_RSP,
                    OK,
                    pb::ThrowDiceRsp { status: OK }.encode_to_vec(),
                );
                out.push_notice(
                    cmd::THROW_DICE_NOTICE,
                    pb::ThrowDiceNotice {
                        status: OK,
                        position: req.position,
                        pips,
                        player_name: String::new(),
                        dice_id: req.dice_id,
                    }
                    .encode_to_vec(),
                );
                out
            }
            cmd::ACTION_STUDY_REQ => {
                let req = pb::ActionStudyReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let mut out = reply_bytes(
                    cmd::ACTION_STUDY_RSP,
                    OK,
                    pb::ActionStudyRsp { status: OK }.encode_to_vec(),
                );
                out.push_notice(
                    cmd::ACTION_STUDY_NOTICE,
                    pb::ActionStudyNotice {
                        status: OK,
                        player_id: ctx.player.0,
                        name: String::new(),
                        action_id: req.action_id,
                    }
                    .encode_to_vec(),
                );
                out
            }
            cmd::GENERIC_GAME_A_REQ => {
                let req = pb::GenericGameAReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                if req.generic_msg_id == pb::GenericMsgId::DungeonMulti as u32 {
                    let dungeon_id = req
                        .params
                        .first()
                        .and_then(|p| u32::try_from(p.int_value).ok())
                        .filter(|&id| id != 0);
                    let rate = req
                        .params
                        .get(1)
                        .map(|p| p.int_value)
                        .filter(|&r| (1..=3).contains(&r));
                    let (Some(did), Some(rate)) = (dungeon_id, rate) else {
                        tracing::warn!(
                            player_id = ctx.player.0,
                            generic_msg_id = req.generic_msg_id,
                            params_len = req.params.len(),
                            reason = "invalid dungeon_multi params",
                            "generic game A rejected"
                        );
                        return Ok(reply_bytes(
                            cmd::GENERIC_GAME_A_RSP,
                            BAD_REQ,
                            pb::GenericGameARsp {
                                status: BAD_REQ,
                                generic_msg_id: req.generic_msg_id,
                                params: req.params,
                                param_map: req.param_map,
                            }
                            .encode_to_vec(),
                        ));
                    };
                    if ctx.catalog.dungeon_row(did).is_none() {
                        let code = pb::StatusCode::CfgNotFound as i32;
                        tracing::warn!(
                            player_id = ctx.player.0,
                            dungeon_id = did,
                            rate,
                            reason = "unknown dungeon_id in dungeon_multi",
                            "generic game A rejected"
                        );
                        return Ok(reply_bytes(
                            cmd::GENERIC_GAME_A_RSP,
                            code,
                            pb::GenericGameARsp {
                                status: code,
                                generic_msg_id: req.generic_msg_id,
                                params: req.params,
                                param_map: req.param_map,
                            }
                            .encode_to_vec(),
                        ));
                    }
                    let key = format!("dungeon_multi:{did}");
                    let val = rate.to_string();
                    let now_ms = ctx.clock.unix_millis();
                    let mut tx = ctx.store.begin().await?;
                    tx.clear_dungeon_multi(ctx.player).await?;
                    tx.set_archive(ctx.player, &key, &val, now_ms).await?;
                    finish(tx, Ok::<_, ServiceError>(())).await?;
                }
                reply_bytes(
                    cmd::GENERIC_GAME_A_RSP,
                    OK,
                    pb::GenericGameARsp {
                        status: OK,
                        generic_msg_id: req.generic_msg_id,
                        params: req.params,
                        param_map: req.param_map,
                    }
                    .encode_to_vec(),
                )
            }
            cmd::GENERIC_SCENE_A_REQ => {
                let req = pb::GenericSceneAReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                reply_bytes(
                    cmd::GENERIC_SCENE_A_RSP,
                    OK,
                    pb::GenericSceneARsp {
                        status: OK,
                        generic_msg_id: req.generic_msg_id,
                        params: req.params,
                        param_map: req.param_map,
                    }
                    .encode_to_vec(),
                )
            }
            cmd::GENERIC_SCENE_B_REQ => {
                let req = pb::GenericSceneBReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let params = if req.generic_msg_id == pb::GenericMsgId::WeatherForecast as u32 {
                    let hours = ctx.catalog.weather_forecast_hours();
                    let forecast = lh_domain::world_clock::weather_forecast(
                        ctx.clock.unix_millis(),
                        lh_domain::world_clock::HostCivilTime::CN_OFFSET_SECS,
                        hours,
                    );
                    forecast
                        .into_iter()
                        .map(|(hour, weather)| pb::CommonParam {
                            param_type: 0,
                            int_value: i64::from(hour),
                            float_value: 0.0,
                            double_value: 0.0,
                            bool_value: false,
                            string_value: weather.to_string(),
                        })
                        .collect()
                } else {
                    req.params
                };
                reply_bytes(
                    cmd::GENERIC_SCENE_B_RSP,
                    OK,
                    pb::GenericSceneBRsp {
                        status: OK,
                        generic_msg_id: req.generic_msg_id,
                        params,
                        param_map: req.param_map,
                    }
                    .encode_to_vec(),
                )
            }
            cmd::UNFREEZE_PLAYER_ACTION_REQ => {
                let _req = pb::UnfreezePlayerActionReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                reply_bytes(
                    cmd::UNFREEZE_PLAYER_ACTION_RSP,
                    OK,
                    pb::UnfreezePlayerActionRsp { status: OK }.encode_to_vec(),
                )
            }
            cmd::CHANGE_MUSICAL_ITEM_REQ => {
                let req = pb::ChangeMusicalItemReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                reply_bytes(
                    cmd::CHANGE_MUSICAL_ITEM_RSP,
                    OK,
                    pb::ChangeMusicalItemRsp {
                        status: OK,
                        source: req.source,
                        musical_item_instance_id: req.musical_item_instance_id,
                        musical_item_id: u32::try_from(req.musical_item_instance_id.max(0))
                            .unwrap_or(0),
                    }
                    .encode_to_vec(),
                )
            }
            cmd::PLAY_MUSIC_NOTE_REQ => {
                let req = pb::PlayMusicNoteReq::decode(frame.payload)
                    .map_err(|_| StoreError::InvalidSceneRequest)?;
                let status = if !ctx.catalog.rows("MusicNote", "music_note").is_empty()
                    && ctx.catalog.music_note_row(req.music_note_id).is_none()
                {
                    BAD_REQ
                } else {
                    OK
                };
                reply_bytes(
                    cmd::PLAY_MUSIC_NOTE_RSP,
                    status,
                    pb::PlayMusicNoteRsp {
                        status,
                        player_id: ctx.player.0,
                        music_note_id: req.music_note_id,
                        start_time: ctx.clock.unix_seconds(),
                    }
                    .encode_to_vec(),
                )
            }
            _ => return Err(StoreError::InvalidSceneRequest.into()),
        };
        Ok(out)
    }
}

async fn handle_place_campfire<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + SceneReader,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    let req =
        pb::PlaceCampFireReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    if !ctx.catalog.rows("Action", "action_info").is_empty()
        && req.action_id != 0
        && ctx.catalog.action_row(req.action_id).is_none()
    {
        return Ok(reply_bytes(
            cmd::PLACE_CAMP_FIRE_RSP,
            BAD_REQ,
            pb::PlaceCampFireRsp {
                status: BAD_REQ,
                camp_fire: None,
            }
            .encode_to_vec(),
        ));
    }
    let pos_v = req.pos.unwrap_or_default();
    let rot_v = req.rot.unwrap_or_default();
    let now = ctx.clock.unix_seconds();
    let ttl = ctx.catalog.campfire_ttl_secs(req.action_id);
    let min_radius = ctx.catalog.campfire_detection_radius();
    let pos_dp = if pos_v.decimal_places == 0 {
        2_u32
    } else {
        pos_v.decimal_places
    };
    let req_meters = vector_to_meters(pos_v.x, pos_v.y, pos_v.z, pos_dp);
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::PlaceCampFireRsp, ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "place_campfire", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        let scene_id = ctx.room.scene_id;
        let channel_id = ctx.room.channel_id;
        tx.prune_expired_campfires_tx(scene_id, channel_id, now)
            .await?;
        let existing = tx.list_room_campfires_tx(scene_id, channel_id, now).await?;
        let own_count = existing
            .iter()
            .filter(|c| c.player_id == ctx.player.0)
            .count();
        if own_count >= CompanionsLocalRules::CAMPFIRE_MAX_PER_PLAYER_IN_ROOM_V1 {
            return Err(DomainError::LimitReached.into());
        }
        let min_dist_sq = min_radius * min_radius;
        for other in &existing {
            let other_dp = if other.pos_dp == 0 {
                2_u32
            } else {
                u32::try_from(other.pos_dp.max(0)).unwrap_or(2)
            };
            let other_m = vector_to_meters(other.pos_x, other.pos_y, other.pos_z, other_dp);
            if distance_sq_meters(req_meters, other_m) < min_dist_sq {
                return Err(DomainError::NotEligible.into());
            }
        }
        let expire_time = if ttl > 0 { now.saturating_add(ttl) } else { 0 };
        let id = tx
            .place_campfire(
                ctx.player,
                scene_id,
                channel_id,
                req.action_id,
                [pos_v.x, pos_v.y, pos_v.z],
                i32::try_from(pos_v.decimal_places).unwrap_or(2),
                [rot_v.x, rot_v.y, rot_v.z],
                i32::try_from(rot_v.decimal_places).unwrap_or(2),
                now,
                expire_time,
            )
            .await?;
        let cf = pb::CampFire {
            pos: Some(pos_v),
            rot: Some(rot_v),
            id,
            player_id: ctx.player.0,
            place_time: now,
            action_id: req.action_id,
        };
        let rsp = pb::PlaceCampFireRsp {
            status: OK,
            camp_fire: Some(cf),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => {
            let mut out = reply_bytes(cmd::PLACE_CAMP_FIRE_RSP, OK, rsp.encode_to_vec());
            if let Some(cf) = rsp.camp_fire {
                out.push_notice(
                    cmd::PLACE_CAMP_FIRE_NOTICE,
                    pb::PlaceCampFireNotice {
                        status: OK,
                        camp_fires: vec![cf],
                    }
                    .encode_to_vec(),
                );
            }
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::PLACE_CAMP_FIRE_RSP,
                status,
                pb::PlaceCampFireRsp {
                    status,
                    camp_fire: None,
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_remove_campfire<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + SceneReader,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    let req = pb::RemoveCampFireReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let mut tx = ctx.store.begin().await?;
    let res: Result<bool, ServiceError> = tx
        .remove_campfire(
            ctx.player,
            ctx.room.scene_id,
            ctx.room.channel_id,
            req.camp_fire_id,
        )
        .await
        .map_err(Into::into);
    let removed = finish(tx, res).await?;
    let status = if removed { OK } else { BAD_REQ };
    let mut out = reply_bytes(
        cmd::REMOVE_CAMP_FIRE_RSP,
        status,
        pb::RemoveCampFireRsp { status }.encode_to_vec(),
    );
    if removed {
        out.push_notice(
            cmd::REMOVE_CAMP_FIRE_NOTICE,
            pb::RemoveCampFireNotice {
                status: OK,
                camp_fire_id: vec![req.camp_fire_id],
            }
            .encode_to_vec(),
        );
    }
    Ok(out)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= ARCHIVE_KEY_BYTES
}

async fn set_archive<S>(
    ctx: &CommandContext<'_, S>,
    req: &pb::SetArchiveInfoReq,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    let mut tx = ctx.store.begin().await?;
    let result = async {
        let payload = req.encode_to_vec();
        if tx
            .claim(ctx.player, ctx.request_key, "set_archive_info", &payload)
            .await?
            == MutationEffect::Applied
        {
            tx.set_archive(ctx.player, &req.key, &req.value, ctx.clock.unix_millis())
                .await?;
        }
        Ok(())
    }
    .await;
    finish(tx, result).await
}

pub async fn enter<S>(
    store: &S,
    player: PlayerId,
    room: SceneRoom,
    pose: ScenePose,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    if !room.can_save(player) {
        return Ok(());
    }
    let mut tx = store.begin().await?;
    let result = tx.enter_scene(player, room, pose).await.map_err(Into::into);
    finish(tx, result).await
}

pub struct SceneRecording {
    pub room: SceneRoom,
    pub pose: ScenePose,
    pub recorder: pb::PlayerRecorderData,
}

impl SceneRecording {
    pub fn merge(&mut self, newer: Self) {
        debug_assert_eq!(self.room, newer.room);
        self.pose = self.pose.merge(newer.pose);
        self.recorder = newer.recorder;
    }
}

pub fn pose(pos: Option<&pb::Vector3>, rot: Option<&pb::Vector3>) -> Result<ScenePose, StoreError> {
    let position = pos.map(vector).transpose()?;
    let yaw = rot.map(vector).transpose()?.map(|rot| rot[1]);
    ScenePose::new(position, yaw).ok_or(StoreError::InvalidSceneRequest)
}

fn vector_with_default_precision(v: &pb::Vector3, default_dp: u32) -> Result<[f64; 3], StoreError> {
    if v.decimal_places > 9 {
        return Err(StoreError::InvalidSceneRequest);
    }
    let dp = if v.decimal_places == 0 {
        default_dp
    } else {
        v.decimal_places
    };
    let ratio = 10_f64.powi(dp as i32);
    Ok([v.x, v.y, v.z].map(|coord| f64::from(coord) / ratio))
}

fn vector(v: &pb::Vector3) -> Result<[f64; 3], StoreError> {
    vector_with_default_precision(v, 0)
}

fn recorder_pose(
    pos: Option<&pb::Vector3>,
    rot: Option<&pb::Vector3>,
) -> Result<ScenePose, StoreError> {
    let position = pos
        .map(|v| vector_with_default_precision(v, 2))
        .transpose()?
        .filter(|&[x, y, z]| x != 0.0 || y != 0.0 || z != 0.0);
    let yaw = rot
        .map(|v| vector_with_default_precision(v, 2))
        .transpose()?
        .map(|rot| rot[1])
        .filter(|&y| position.is_some() || y != 0.0);
    ScenePose::new(position, yaw).ok_or(StoreError::InvalidSceneRequest)
}

pub fn recording(
    room: SceneRoom,
    data: pb::PlayerRecorderData,
    roster: &BTreeSet<u32>,
    lead: Option<u32>,
) -> Result<SceneRecording, StoreError> {
    // These events have no Batch 1 ownership contract. They are not forwarded.
    if !data.network_event.is_empty() || !data.pet_record_data_lst.is_empty() || data.ping < 0 {
        return Err(StoreError::InvalidSceneRequest);
    }
    let mut ids = BTreeSet::new();
    let mut authoritative = ScenePose::default();
    let mut fallback_pose = ScenePose::default();
    for character in &data.char_recorder_data_lst {
        if !roster.contains(&character.char_id) || !ids.insert(character.char_id) {
            return Err(StoreError::InvalidSceneRequest);
        }
        let mut sample = recorder_pose(character.pos.as_ref(), character.rot.as_ref())?;
        for property in &character.data_lst {
            if !property.anime_input_speed.is_finite()
                || !property.anime_vertical_speed.is_finite()
                || property
                    .command_floats
                    .iter()
                    .any(|value| !value.is_finite())
            {
                return Err(StoreError::InvalidSceneRequest);
            }
            for value in &property.common_vector3s {
                vector(value)?;
            }
            sample = sample.merge(recorder_pose(property.pos.as_ref(), property.rot.as_ref())?);
        }
        if fallback_pose == ScenePose::default() && sample != ScenePose::default() {
            fallback_pose = sample;
        }
        if lead == Some(character.char_id) {
            authoritative = sample;
        }
    }
    if authoritative.position().is_none() && fallback_pose.position().is_some() {
        authoritative = authoritative.merge(fallback_pose);
    }
    for frame in &data.frame_data {
        for value in [
            &frame.position,
            &frame.velocity,
            &frame.euler_angles,
            &frame.angular_velocity,
        ]
        .into_iter()
        .flatten()
        {
            vector(value)?;
        }
    }
    Ok(SceneRecording {
        room,
        pose: authoritative,
        recorder: data,
    })
}

pub async fn save_recording<S>(
    store: &S,
    player: PlayerId,
    sample: &SceneRecording,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    if !sample.room.can_save(player) {
        return Ok(());
    }
    let bytes = sample.recorder.encode_to_vec();
    let mut tx = store.begin().await?;
    let result = tx
        .write_scene_record(player, sample.room, sample.pose, &bytes)
        .await
        .map_err(Into::into);
    finish(tx, result).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChairLayout {
    catalog_manifest_sha256: String,
    static_chairs: BTreeMap<u32, BTreeMap<i64, BTreeSet<i32>>>,
    furniture_chairs: BTreeMap<u32, BTreeSet<i32>>,
}

#[derive(Clone, Copy)]
pub struct SeatValidationContext<'a> {
    pub require_furniture: bool,
    pub active_theme: Option<lh_domain::scene::HomeStageTheme>,
    pub extra_placed: &'a BTreeMap<i64, u32>,
}

/// A scene's prefab seat indexes are not encoded by Item/HomeItem.json.
/// A manifest-bound retained observation supplies the exact IDs and indexes.
pub async fn validate_seat(
    store: &impl SceneReader,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    room: SceneRoom,
    seat: SceneSeat,
    ctx: SeatValidationContext<'_>,
) -> Result<(), StoreError> {
    let SeatValidationContext {
        require_furniture,
        active_theme,
        extra_placed,
    } = ctx;
    if seat.furniture_id == 0 || seat.seat_id < 0 || seat.seat_id >= 16 {
        return Err(StoreError::InvalidSceneRequest);
    }
    let layout_owner = room.garden_owner.unwrap_or(player);
    let garden_owner = room.garden_owner;
    let is_home_chair = |item: u32| -> bool {
        if let Some(kind) = catalog.home_item_type(item) {
            return kind == 1;
        }
        let rows = catalog.rows("HomeItem", "home_item");
        if rows.is_empty() {
            return true;
        }
        rows.iter().any(|row| {
            (row["item_i_d"].as_u64() == Some(u64::from(item))
                || row["i_d"].as_u64() == Some(u64::from(item)))
                && row["new_home_item_type"].as_u64() == Some(1)
        })
    };
    let parsed_layout = if let Some(input) = store.chair_layout(layout_owner).await? {
        let shape = crate::json_strict::parse(input.as_bytes())
            .map_err(|_| StoreError::InvalidSceneRequest)?;
        let layout: ChairLayout =
            serde_json::from_value(shape).map_err(|_| StoreError::InvalidSceneRequest)?;
        Some(layout)
    } else {
        None
    };
    let placed = if let Some(owner) = garden_owner {
        store.placed_chairs(owner).await?
    } else {
        Default::default()
    };

    if (garden_owner.is_some()
        && placed.values().any(|&item_id| {
            is_home_chair(item_id)
                && lh_domain::scene::home_item_subchair_seat_count(item_id, seat.furniture_id)
                    .is_some_and(|count| (0..count).contains(&seat.seat_id))
        }))
        || (!require_furniture
            && extra_placed.values().any(|&item_id| {
                is_home_chair(item_id)
                    && lh_domain::scene::home_item_subchair_seat_count(item_id, seat.furniture_id)
                        .is_some_and(|count| (0..count).contains(&seat.seat_id))
            }))
    {
        if require_furniture && room.garden_owner != Some(player) {
            return Err(StoreError::MissingConfig);
        }
        return Ok(());
    }

    // Home also has positive scene-local indices and active HomeStage chairs. In personal
    // gardens, a placed instance takes precedence; public Home channels never read personal chairs.
    if room.scene_id == 9999
        && (lh_domain::scene::home_static_seat(seat.furniture_id, seat.seat_id)
            || lh_domain::scene::home_stage_static_seat_for_theme(
                active_theme,
                seat.furniture_id,
                seat.seat_id,
            ))
        && !placed.contains_key(&seat.furniture_id)
    {
        if require_furniture && room.garden_owner != Some(player) {
            return Err(StoreError::MissingConfig);
        }
        return Ok(());
    }
    // Preserve signed indices reported by other scene controllers.
    if seat.furniture_id < 0 {
        if !catalog.rows("Scene", "scene").is_empty()
            && catalog.row("Scene", "scene", room.scene_id).is_none()
        {
            return Err(StoreError::MissingConfig);
        }
        if require_furniture && (room.scene_id != 9999 || room.garden_owner != Some(player)) {
            return Err(StoreError::MissingConfig);
        }
        if let Some(layout) = &parsed_layout
            && let Some(scene_map) = layout.static_chairs.get(&room.scene_id)
            && scene_map.keys().any(|&id| id < 0)
            && !scene_map
                .get(&seat.furniture_id)
                .is_some_and(|seats| seats.contains(&seat.seat_id))
        {
            return Err(StoreError::MissingConfig);
        }
        return Ok(());
    }

    if let Some(layout) = &parsed_layout {
        if layout.catalog_manifest_sha256 != catalog.manifest_sha256() {
            return Err(StoreError::MissingConfig);
        }
        if let Some(item) = placed.get(&seat.furniture_id)
            && garden_owner.is_some()
        {
            if is_home_chair(*item)
                && seat.seat_id < lh_domain::scene::home_item_max_seats(*item)
                && layout
                    .furniture_chairs
                    .get(item)
                    .is_none_or(|seats| seats.contains(&seat.seat_id))
            {
                return Ok(());
            }
        } else if !require_furniture && let Some(item) = extra_placed.get(&seat.furniture_id) {
            if is_home_chair(*item)
                && seat.seat_id < lh_domain::scene::home_item_max_seats(*item)
                && layout
                    .furniture_chairs
                    .get(item)
                    .is_none_or(|seats| seats.contains(&seat.seat_id))
            {
                return Ok(());
            }
        } else if !require_furniture
            && layout
                .static_chairs
                .get(&room.scene_id)
                .and_then(|chairs| chairs.get(&seat.furniture_id))
                .is_some_and(|seats| seats.contains(&seat.seat_id))
        {
            return Ok(());
        }
        return Err(StoreError::MissingConfig);
    }

    if garden_owner.is_some() {
        if let Some(item) = placed.get(&seat.furniture_id)
            && is_home_chair(*item)
            && seat.seat_id < lh_domain::scene::home_item_max_seats(*item)
        {
            return Ok(());
        }
        return Err(StoreError::MissingConfig);
    }
    if !require_furniture
        && let Some(item) = extra_placed.get(&seat.furniture_id)
        && is_home_chair(*item)
        && seat.seat_id < lh_domain::scene::home_item_max_seats(*item)
    {
        return Ok(());
    }
    if room.scene_id == 9999 && seat.furniture_id > 0 {
        return Err(StoreError::MissingConfig);
    }
    if !require_furniture {
        return Ok(());
    }
    Err(StoreError::MissingConfig)
}

pub async fn seat_character<S>(
    store: &S,
    player: PlayerId,
    character: u32,
    seat: SceneSeat,
    remove: bool,
    request_key: &str,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: SceneRepository,
{
    let mut tx = store.begin().await?;
    let result = async {
        let bytes = pb::GardenPlaceCharacterReq {
            character_id: character,
            furniture_id: seat.furniture_id,
            seat_id: seat.seat_id,
            is_remove: remove,
        }
        .encode_to_vec();
        if tx
            .claim(player, request_key, "garden_place_character", &bytes)
            .await?
            == MutationEffect::Applied
        {
            tx.place_character(player, character, seat, remove).await?;
        }
        Ok(())
    }
    .await;
    finish(tx, result).await
}
