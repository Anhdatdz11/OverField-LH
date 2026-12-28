use super::{Mode, Replies, status};
use crate::{fixture::OK, m1};
use anyhow::{Result, bail};
use lh_application::{
    change_sign,
    handlers::item_ops::stack_detail,
    layout::{FurnitureRules, GardenAccessContext, LayoutEdit, edit_layout},
    state::{Cosmetic, StateChange, StateEffect, mutate_state},
};
use lh_domain::Birthday;
use lh_net::Frame;
use lh_proto::{commands as cmd, pb};
use lh_store_sqlite::SqliteStore;
use lh_types::{MsgId, PlayerId, WorldLevelWire};
use prost::Message;

#[derive(Default)]
pub(super) struct ActiveReply {
    pub frames: Vec<Frame>,
    /// Notices for the other players in the room only.
    pub room_notices: Vec<(MsgId, Vec<u8>)>,
    pub appearance: Option<pb::CharacterAppearance>,
    pub progress_events: Vec<lh_domain::progress_fact::ProgressEvent>,
}

pub(super) async fn active_frames(
    store: &SqliteStore,
    mode: &Mode,
    player: PlayerId,
    access: GardenAccessContext,
    key: &str,
    input: &Frame,
    reply: &mut Replies<'_>,
) -> Result<ActiveReply> {
    let mut notices = Vec::new();
    let mut room_notices = Vec::new();
    let mut returned = None;
    let mut appearance = None;
    let mut progress_events = Vec::new();
    let response = match input.msg_id() {
        cmd::CHANGE_SIGN_REQ => {
            let request: pb::ChangeSignReq = input.decode_message()?;
            let code = status(change_sign(store, player, key, request.sign.clone()).await);
            reply.message(
                cmd::CHANGE_SIGN_RSP,
                code,
                &pb::ChangeSignRsp {
                    status: code,
                    sign: request.sign,
                },
                false,
            )
        }
        cmd::PLACE_FURNITURE_REQ => {
            let request: pb::PlaceFurnitureReq = input.decode_message()?;
            let (furniture_id, furniture_item_id) =
                (request.furniture_id, request.furniture_item_id);
            let catalog = mode.catalog()?;
            let result = async {
                let owner = access.write_owner()?;
                let place = m1::placement(&request)?;
                edit_layout(store, owner, key, LayoutEdit::Place(place), catalog).await
            }
            .await;
            let changed = result.as_ref().is_ok_and(|change| !change.replay);
            let refused = matches!(
                result,
                Err(lh_application::ServiceError::Store(
                    lh_application::ports::StoreError::FurnitureLimit
                ))
            );
            let code = status(result);
            let details = (code == OK).then(|| m1::placed(request));
            let frame = reply.message(
                cmd::PLACE_FURNITURE_RSP,
                code,
                &pb::PlaceFurnitureRsp {
                    status: code,
                    furniture_details_info: details,
                },
                false,
            );
            // `garden_info` makes the client keep a piece that does not fit in hand. If one is put
            // down anyway, the client leaves it standing: put it back in the bag and remove it.
            if refused
                && let Ok(owner) = access.write_owner()
                && edit_layout(
                    store,
                    owner,
                    &format!("{key}:refused"),
                    LayoutEdit::Cancel(furniture_id),
                    catalog,
                )
                .await
                .is_ok()
            {
                returned = Some(furniture_item_id);
                notices.push(reply.message(
                    cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE,
                    OK,
                    &pb::SceneGardenFurnitureRemoveNotice {
                        status: OK,
                        furniture_id,
                        ..Default::default()
                    },
                    false,
                ));
            }
            if changed {
                progress_events.push(lh_domain::progress_fact::ProgressEvent::FurniturePlaced);
                notices.push(reply.message(
                    cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE,
                    OK,
                    &pb::SceneGardenFurnitureUpdateNotice {
                        status: OK,
                        furniture_info: details,
                    },
                    false,
                ));
            }
            frame
        }
        cmd::TAKE_OUT_FURNITURE_REQ => {
            let request: pb::TakeOutFurnitureReq = input.decode_message()?;
            let catalog = mode.catalog()?;
            let result = async {
                let owner = access.write_owner()?;
                edit_layout(
                    store,
                    owner,
                    key,
                    LayoutEdit::Take(request.furniture_id, request.is_put_in_package),
                    catalog,
                )
                .await
            }
            .await;
            let changed = result.as_ref().is_ok_and(|change| !change.replay);
            let mut vacated = Vec::new();
            let code = status(result.map(|change| {
                vacated = change.vacated;
                returned = change.returned;
            }));
            let frame = reply.message(
                cmd::TAKE_OUT_FURNITURE_RSP,
                code,
                &pb::TakeOutFurnitureRsp {
                    status: code,
                    furniture_id: request.furniture_id,
                },
                false,
            );
            if changed {
                let notice = pb::SceneGardenFurnitureRemoveNotice {
                    status: OK,
                    furniture_id: request.furniture_id,
                    ..Default::default()
                };
                let id = cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE;
                if request.is_put_in_package {
                    notices.push(reply.message(id, OK, &notice, false));
                } else {
                    // This notice destroys the piece even in the hands of the player carrying it.
                    room_notices.push((id, notice.encode_to_vec()));
                }
            }
            for actor in vacated {
                notices.push(reply.message(
                    cmd::GARDEN_PLACE_CHARACTER_NOTICE,
                    OK,
                    &pb::GardenPlaceCharacterNotice {
                        status: OK,
                        remove_character_id: actor,
                        ..Default::default()
                    },
                    false,
                ));
            }
            frame
        }
        cmd::GET_GARDEN_INFO_REQ => {
            let _: pb::GetGardenInfoReq = input.decode_message()?;
            let response = garden_info(store, mode.catalog()?, player, access).await?;
            reply.message(cmd::GET_GARDEN_INFO_RSP, response.status, &response, false)
        }
        cmd::CHANGE_NICK_NAME_REQ => {
            let request: pb::ChangeNickNameReq = input.decode_message()?;
            let year = if request.birthday.is_empty() {
                0
            } else {
                store.cn_year().await?
            };
            let result = match Birthday::from_request(request.birthday, year) {
                Ok(birthday) => {
                    lh_application::state::rename(
                        store,
                        mode.catalog()?,
                        player,
                        request.nick_name.clone(),
                        birthday,
                    )
                    .await
                }
                Err(error) => Err(error.into()),
            };
            let code = match result {
                Ok(paid) => {
                    if let Some((item, balance)) = paid {
                        notices.push(reply.message(
                            cmd::PACK_NOTICE,
                            OK,
                            &pb::PackNotice {
                                status: OK,
                                items: vec![stack_detail(mode.catalog()?, item, balance)],
                                ..Default::default()
                            },
                            false,
                        ));
                    }
                    OK
                }
                Err(error) => status(Err::<(), _>(error)),
            };
            reply.message(
                cmd::CHANGE_NICK_NAME_RSP,
                code,
                &pb::ChangeNickNameRsp {
                    status: code,
                    nick_name: request.nick_name,
                    ..Default::default()
                },
                false,
            )
        }
        cmd::CHANGE_HIDE_TYPE_REQ => {
            let request: pb::ChangeHideTypeReq = input.decode_message()?;
            let result = mutate_state(
                store,
                player,
                StateChange::ToggleHide(request.hide_type as u32),
            )
            .await;
            let (code, hide_value) = match result {
                Ok(StateEffect::Hide(flags)) => (OK, flags.bits()),
                Ok(_) => (pb::StatusCode::SysErr as i32, 0),
                Err(error) => (status(Err::<(), _>(error)), 0),
            };
            reply.message(
                cmd::CHANGE_HIDE_TYPE_RSP,
                code,
                &pb::ChangeHideTypeRsp {
                    status: code,
                    hide_value,
                },
                false,
            )
        }
        cmd::CHANGE_IS_HIDE_BIRTHDAY_REQ => {
            let _: pb::ChangeIsHideBirthdayReq = input.decode_message()?;
            let code =
                status(mutate_state(store, player, StateChange::ToggleBirthdayVisibility).await);
            reply.message(
                cmd::CHANGE_IS_HIDE_BIRTHDAY_RSP,
                code,
                &pb::ChangeIsHideBirthdayRsp { status: code },
                false,
            )
        }
        cmd::CHANGE_HEAD_REQ => {
            let request: pb::ChangeHeadReq = input.decode_message()?;
            let code = status(
                mutate_state(
                    store,
                    player,
                    StateChange::Cosmetic(Cosmetic::Head, request.head),
                )
                .await,
            );
            if code == OK {
                progress_events.push(lh_domain::progress_fact::ProgressEvent::CaptainLookChanged);
            }
            reply.message(
                cmd::CHANGE_HEAD_RSP,
                code,
                &pb::ChangeHeadRsp {
                    status: code,
                    head: request.head,
                },
                false,
            )
        }
        cmd::CHANGE_PHONE_BACKGROUND_REQ => {
            let request: pb::ChangePhoneBackgroundReq = input.decode_message()?;
            let code = status(
                mutate_state(
                    store,
                    player,
                    StateChange::Cosmetic(Cosmetic::PhoneBackground, request.phone_background),
                )
                .await,
            );
            if code == OK {
                progress_events.push(lh_domain::progress_fact::ProgressEvent::CaptainLookChanged);
            }
            reply.message(
                cmd::CHANGE_PHONE_BACKGROUND_RSP,
                code,
                &pb::ChangePhoneBackgroundRsp {
                    status: code,
                    phone_background: request.phone_background,
                },
                false,
            )
        }
        cmd::CHANGE_PHONE_CASE_REQ => {
            let request: pb::ChangePhoneCaseReq = input.decode_message()?;
            let code = status(
                mutate_state(
                    store,
                    player,
                    StateChange::Cosmetic(Cosmetic::PhoneCase, request.phone_case),
                )
                .await,
            );
            if code == OK {
                progress_events.push(lh_domain::progress_fact::ProgressEvent::CaptainLookChanged);
            }
            reply.message(
                cmd::CHANGE_PHONE_CASE_RSP,
                code,
                &pb::ChangePhoneCaseRsp {
                    status: code,
                    phone_case: request.phone_case,
                },
                false,
            )
        }
        cmd::CHANGE_WORLD_LEVEL_REQ => {
            let request: pb::ChangeWorldLevelReq = input.decode_message()?;
            let (code, world_level) =
                world_level(store, mode, player, request.world_level, false).await;
            reply.message(
                cmd::CHANGE_WORLD_LEVEL_RSP,
                code,
                &pb::ChangeWorldLevelRsp {
                    status: code,
                    world_level,
                },
                false,
            )
        }
        cmd::UNLOCK_WORLD_LEVEL_REQ => {
            let request: pb::UnlockWorldLevelReq = input.decode_message()?;
            let (code, world_level) =
                world_level(store, mode, player, request.world_level, true).await;
            reply.message(
                cmd::UNLOCK_WORLD_LEVEL_RSP,
                code,
                &pb::UnlockWorldLevelRsp {
                    status: code,
                    world_level,
                },
                false,
            )
        }
        cmd::OUTFIT_PRESET_UPDATE_REQ => {
            let request: pb::OutfitPresetUpdateReq = input.decode_message()?;
            let (code, preset) = if let Some(preset) = request.preset {
                let outfit = m1::outfit_from_wire(preset);
                let wire = m1::outfit_to_wire(outfit.clone());
                let code = status(
                    mutate_state(
                        store,
                        player,
                        StateChange::Outfit {
                            character_id: request.char_id,
                            outfit,
                        },
                    )
                    .await,
                );
                if code == OK {
                    progress_events.push(lh_domain::progress_fact::ProgressEvent::OutfitWorn);
                }
                (code, (code == OK).then_some(wire))
            } else {
                (pb::StatusCode::BadReq as i32, None)
            };
            reply.message(
                cmd::OUTFIT_PRESET_UPDATE_RSP,
                code,
                &pb::OutfitPresetUpdateRsp {
                    status: code,
                    char_id: request.char_id,
                    preset,
                },
                false,
            )
        }
        cmd::OUTFIT_PRESET_SWITCH_REQ => {
            let request: pb::OutfitPresetSwitchReq = input.decode_message()?;
            let code = status(
                mutate_state(
                    store,
                    player,
                    StateChange::SwitchOutfit {
                        character_id: request.char_id,
                        preset_index: request.use_preset_index,
                    },
                )
                .await,
            );
            if code == OK {
                progress_events.push(lh_domain::progress_fact::ProgressEvent::OutfitWorn);
            }
            reply.message(
                cmd::OUTFIT_PRESET_SWITCH_RSP,
                code,
                &pb::OutfitPresetSwitchRsp {
                    status: code,
                    char_id: request.char_id,
                    use_preset_index: request.use_preset_index,
                },
                false,
            )
        }
        cmd::OUTFIT_HIDE_SWITCH_REQ => {
            let request: pb::OutfitHideSwitchReq = input.decode_message()?;
            let code = match request.hide_info {
                Some(hide) => status(
                    mutate_state(
                        store,
                        player,
                        StateChange::HideOutfit {
                            character_id: request.char_id,
                            visibility: lh_domain::OutfitVisibility {
                                hide_orn: hide.hide_orn,
                                hide_braid: hide.hide_braid,
                            },
                        },
                    )
                    .await,
                ),
                None => pb::StatusCode::BadReq as i32,
            };
            reply.message(
                cmd::OUTFIT_HIDE_SWITCH_RSP,
                code,
                &pb::OutfitHideSwitchRsp {
                    status: code,
                    char_id: request.char_id,
                    hide_info: if code == OK { request.hide_info } else { None },
                },
                false,
            )
        }
        cmd::UPDATE_CHARACTER_APPEARANCE_REQ => {
            let request: pb::UpdateCharacterAppearanceReq = input.decode_message()?;
            let (response, events) =
                update_appearance(store, mode.catalog()?, player, request).await;
            progress_events.extend(events);
            appearance = response.appearance;
            reply.message(
                cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
                response.status,
                &response,
                false,
            )
        }
        _ => {
            tracing::error!(
                msg_id = input.head.msg_id,
                packet_id = input.head.packet_id,
                outcome = "server_error",
                "unsupported RPC"
            );
            bail!("unsupported RPC {}", input.head.msg_id);
        }
    };
    if let Some(item_id) = returned {
        notices.push(reply.message(
            cmd::FURNITURE_ITEM_CHANGE_NOTICE,
            OK,
            &pb::FurnitureItemChangeNotice {
                status: OK,
                furniture_item_info: Some(pb::BaseItem { item_id, num: 1 }),
            },
            false,
        ));
    }
    Ok(ActiveReply {
        frames: std::iter::once(response).chain(notices).collect(),
        room_notices,
        appearance,
        progress_events,
    })
}

/// The garden's decoration points, as the client compares them before it puts a piece down.
///
/// The client keeps a piece in hand only while the points in use reach the limit, and does not
/// count the piece itself. A garden with no room for the piece in hand is therefore sent as full.
pub(super) async fn garden_info(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    access: GardenAccessContext,
) -> Result<pb::GetGardenInfoRsp> {
    let info = async {
        let Some(owner) = access.read_owner() else {
            return Ok(None);
        };
        let Some(garden) = store.garden(owner).await? else {
            return Ok(None);
        };
        let limit = store
            .garden_point_limit(owner, garden.furniture_limit_num, catalog)
            .await?;
        let mut points = lh_application::layout::layout_points(catalog, &garden.furniture)?;
        if owner == player
            && let Some(item) = store.carried_furniture(player).await?
            && points.saturating_add(FurnitureRules::points(catalog, item).unwrap_or(0)) > limit
        {
            points = points.max(limit);
        }
        Ok::<_, lh_application::ports::StoreError>(Some(pb::GardenBaseInfo {
            likes_num: garden.like_num,
            access_num: garden.access_num,
            furniture_num: points,
            furniture_limit_num: limit,
            is_open: garden.is_open,
            password_expire_time: garden.password_expire_time,
            ..Default::default()
        }))
    }
    .await;
    Ok(match info {
        Ok(Some(info)) => pb::GetGardenInfoRsp {
            status: OK,
            garden_info: Some(info),
        },
        Ok(None) => pb::GetGardenInfoRsp {
            status: pb::StatusCode::PlayerNotFound as i32,
            ..Default::default()
        },
        Err(error) => pb::GetGardenInfoRsp {
            status: status(Err::<(), _>(error.into())),
            ..Default::default()
        },
    })
}

pub(super) async fn update_appearance(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    request: pb::UpdateCharacterAppearanceReq,
) -> (
    pb::UpdateCharacterAppearanceRsp,
    Vec<lh_domain::progress_fact::ProgressEvent>,
) {
    use lh_domain::progress_fact::ProgressEvent;
    let result = if let Some(appearance) = request.appearance {
        lh_application::state::change_appearance(
            store,
            catalog,
            player,
            request.char_id,
            m1::appearance_from_wire(appearance),
        )
        .await
    } else {
        let refused = pb::UpdateCharacterAppearanceRsp {
            status: pb::StatusCode::BadReq as i32,
            char_id: request.char_id,
            appearance: None,
        };
        return (refused, Vec::new());
    };
    let mut events = Vec::new();
    let (code, appearance) = match result {
        Ok(StateEffect::Appearance {
            saved,
            badge_changed,
            umbrella_changed,
        }) => {
            if badge_changed {
                events.push(ProgressEvent::CaptainLookChanged);
            }
            if umbrella_changed {
                events.push(ProgressEvent::UmbrellaChanged);
            }
            (OK, Some(m1::appearance_to_wire(saved)))
        }
        Ok(_) => (pb::StatusCode::SysErr as i32, None),
        Err(error) => (status(Err::<(), _>(error)), None),
    };
    let response = pb::UpdateCharacterAppearanceRsp {
        status: code,
        char_id: request.char_id,
        appearance,
    };
    (response, events)
}

async fn world_level(
    store: &SqliteStore,
    mode: &Mode,
    player: PlayerId,
    wire: u32,
    unlock: bool,
) -> (i32, u32) {
    let Ok(level) = WorldLevelWire::try_from(wire) else {
        return (
            if unlock {
                pb::StatusCode::CfgNotFound
            } else {
                pb::StatusCode::BadReq
            } as i32,
            0,
        );
    };
    let Some(row) = mode
        .catalog()
        .ok()
        .and_then(|catalog| catalog.world_level(level))
    else {
        return (pb::StatusCode::CfgNotFound as i32, 0);
    };
    let required_achieves = row
        .requirements
        .iter()
        .filter_map(|r| (r.achieve_i_d != 0).then_some(r.achieve_i_d))
        .collect();
    let required_flags = row
        .requirements
        .iter()
        .filter_map(|r| (r.flag_i_d != 0).then_some(r.flag_i_d))
        .collect();
    match mutate_state(
        store,
        player,
        StateChange::World {
            requested: row.display,
            unlock,
            required_achieves,
            required_flags,
        },
    )
    .await
    {
        Ok(StateEffect::World(value)) => (OK, u32::from(WorldLevelWire::from(value).get())),
        Ok(_) => (pb::StatusCode::SysErr as i32, 0),
        Err(error) => (status(Err::<(), _>(error)), 0),
    }
}
