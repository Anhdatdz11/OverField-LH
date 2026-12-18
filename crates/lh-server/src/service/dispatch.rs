mod ability_systems;
mod account_and_social;
mod character_and_equipment;
mod combat_and_dungeon;
mod companions_and_dispatch;
mod economy_and_inventory;
mod events_and_activities;
mod exploration;
mod fashion_and_appearance;
mod gacha;
mod garden_and_housing;
mod life_and_crafting;
mod progression;

use super::Replies;
use anyhow::Result;
use futures_util::future::BoxFuture;
use lh_application::{
    handlers::Subsystem,
    ports::{CommandContext, HandlerOutput, InboundCommand},
};
use lh_net::Frame;
use lh_proto::{commands as cmd, pb};
use lh_store_sqlite::SqliteStore;
use lh_types::MsgId;

type Handler = for<'a> fn(
    &'a CommandContext<'a, SqliteStore>,
    &'a InboundCommand<'a>,
) -> BoxFuture<'a, Result<HandlerOutput>>;

struct Binding {
    subsystem: Subsystem,
    requests: &'static [MsgId],
    handler: Option<Handler>,
}

const WORLD: &[MsgId] = &[
    cmd::CHANGE_SCENE_CHANNEL_REQ,
    cmd::GET_ARCHIVE_INFO_REQ,
    cmd::SET_ARCHIVE_INFO_REQ,
    cmd::PLAYER_SCENE_RECORD_REQ,
    cmd::SCENE_SIT_CHAIR_REQ,
    cmd::GARDEN_PLACE_CHARACTER_REQ,
    cmd::TRANSMIT_SCENE_REQ,
    cmd::SCENE_TRANSMIT_REQ,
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
const REGISTRATIONS: [Binding; 13] = [
    combat_and_dungeon::REGISTRATION,
    character_and_equipment::REGISTRATION,
    economy_and_inventory::REGISTRATION,
    gacha::REGISTRATION,
    fashion_and_appearance::REGISTRATION,
    exploration::REGISTRATION,
    progression::REGISTRATION,
    ability_systems::REGISTRATION,
    life_and_crafting::REGISTRATION,
    garden_and_housing::REGISTRATION,
    events_and_activities::REGISTRATION,
    companions_and_dispatch::REGISTRATION,
    account_and_social::REGISTRATION,
];

pub(super) fn subsystem(id: MsgId) -> Option<Subsystem> {
    if WORLD.contains(&id) {
        return Some(Subsystem::WorldAndScene);
    }
    REGISTRATIONS
        .iter()
        .find(|binding| binding.requests.contains(&id))
        .map(|binding| binding.subsystem)
}

pub(super) async fn module_rpc<'a>(
    ctx: &'a CommandContext<'a, SqliteStore>,
    frame: &'a InboundCommand<'a>,
) -> Result<Option<HandlerOutput>> {
    if let Some(binding) = REGISTRATIONS
        .iter()
        .find(|binding| binding.requests.contains(&frame.msg_id))
    {
        let owner = binding.subsystem.id();
        let handle = binding
            .handler
            .ok_or_else(|| anyhow::anyhow!("missing registered handler for {owner}"))?;
        return handle(ctx, frame).await.map(Some);
    }
    Ok(None)
}

pub(super) fn local_unavailable(id: MsgId, reply: &mut Replies<'_>) -> Option<Frame> {
    let code = pb::StatusCode::Fail as i32;
    macro_rules! unsupported {
        ($msg:ident, $ty:ident) => {
            reply.message(cmd::$msg, code, &pb::$ty { status: code }, false)
        };
        ($msg:ident, $ty:ident, default_fields) => {
            reply.message(
                cmd::$msg,
                code,
                &pb::$ty {
                    status: code,
                    ..Default::default()
                },
                false,
            )
        };
    }
    Some(match id {
        cmd::MULTIPLE_ACTION_ACCEPT_REQ => {
            unsupported!(MULTIPLE_ACTION_ACCEPT_RSP, MultipleActionAcceptRsp)
        }
        cmd::CLIENT_LOG_AUTH_REQ => unsupported!(CLIENT_LOG_AUTH_RSP, ClientLogAuthRsp),
        cmd::CLIENT_LOG_MESSAGE_REQ => {
            unsupported!(CLIENT_LOG_MESSAGE_RSP, ClientLogMessageRsp, default_fields)
        }
        cmd::UPLOAD_FG_BYTES_REQ => unsupported!(UPLOAD_FG_BYTES_RSP, UploadFgBytesRsp),
        cmd::SCENE_SIT_VEHICLE_REQ => {
            unsupported!(SCENE_SIT_VEHICLE_RSP, SceneSitVehicleRsp, default_fields)
        }
        cmd::WISH_LIST_OPERATE_REQ => {
            unsupported!(WISH_LIST_OPERATE_RSP, WishListOperateRsp, default_fields)
        }
        cmd::WISH_LIST_BY_SHOP_ID_REQ => {
            unsupported!(
                WISH_LIST_BY_SHOP_ID_RSP,
                WishListByShopIdRsp,
                default_fields
            )
        }
        cmd::WISH_LIST_BUY_REQ => {
            unsupported!(WISH_LIST_BUY_RSP, WishListBuyRsp, default_fields)
        }
        cmd::SP_OPERATE_REQ => unsupported!(SP_OPERATE_RSP, SpOperateRsp, default_fields),
        cmd::BOSS_RUSH_FRIEND_RANK_REQ => {
            unsupported!(
                BOSS_RUSH_FRIEND_RANK_RSP,
                BossRushFriendRankRsp,
                default_fields
            )
        }
        cmd::BOSS_RUSH_FRIEND_DETAIL_REQ => {
            unsupported!(
                BOSS_RUSH_FRIEND_DETAIL_RSP,
                BossRushFriendDetailRsp,
                default_fields
            )
        }
        cmd::GOMOKU_ONLINE_PLAYER_READY_REQ => {
            unsupported!(GOMOKU_ONLINE_PLAYER_READY_RSP, GomokuOnlinePlayerReadyRsp)
        }
        cmd::GOMOKU_ONLINE_PLAYER_WATCH_REQ => {
            unsupported!(GOMOKU_ONLINE_PLAYER_WATCH_RSP, GomokuOnlinePlayerWatchRsp)
        }
        cmd::GET_GOMOKU_ONLINE_CHESSBOARD_REQ => {
            unsupported!(
                GET_GOMOKU_ONLINE_CHESSBOARD_RSP,
                GetGomokuOnlineChessboardRsp,
                default_fields
            )
        }
        cmd::GOMOKU_ONLINE_PLAYER_PLACE_STONE_REQ => {
            unsupported!(
                GOMOKU_ONLINE_PLAYER_PLACE_STONE_RSP,
                GomokuOnlinePlayerPlaceStoneRsp,
                default_fields
            )
        }
        cmd::GOMOKU_ONLINE_PLAYER_LEAVE_REQ => {
            unsupported!(GOMOKU_ONLINE_PLAYER_LEAVE_RSP, GomokuOnlinePlayerLeaveRsp)
        }
        cmd::GOMOKU_ONLINE_PLAYER_START_PLAY_REQ => {
            unsupported!(
                GOMOKU_ONLINE_PLAYER_START_PLAY_RSP,
                GomokuOnlinePlayerStartPlayRsp,
                default_fields
            )
        }
        cmd::ACTIVITY_INVITE_REWARD_CLAIM_REQ => {
            unsupported!(
                ACTIVITY_INVITE_REWARD_CLAIM_RSP,
                ActivityInviteRewardClaimRsp,
                default_fields
            )
        }
        cmd::INVITE_CODE_USE_REQ => {
            unsupported!(INVITE_CODE_USE_RSP, InviteCodeUseRsp, default_fields)
        }
        cmd::ACTIVITY_RECALL_REWARD_CLAIM_REQ => {
            unsupported!(
                ACTIVITY_RECALL_REWARD_CLAIM_RSP,
                ActivityRecallRewardClaimRsp,
                default_fields
            )
        }
        cmd::RECALL_CODE_USE_REQ => {
            unsupported!(RECALL_CODE_USE_RSP, RecallCodeUseRsp, default_fields)
        }
        cmd::ACTIVITY_UPLOAD_WISH_TXT_REQ => {
            unsupported!(
                ACTIVITY_UPLOAD_WISH_TXT_RSP,
                ActivityUploadWishTxtRsp,
                default_fields
            )
        }
        cmd::SET_FRIEND_EXT_INFO_REQ => {
            unsupported!(SET_FRIEND_EXT_INFO_RSP, SetFriendExtInfoRsp, default_fields)
        }
        cmd::REPORT_REQ => unsupported!(REPORT_RSP, ReportRsp),
        cmd::ACCOUNT_NAME_BINDING_CANCEL_REQ => {
            unsupported!(
                ACCOUNT_NAME_BINDING_CANCEL_RSP,
                AccountNameBindingCancelRsp,
                default_fields
            )
        }
        cmd::CHANGE_PHOTO_SHARE_TITLE_REQ => {
            unsupported!(
                CHANGE_PHOTO_SHARE_TITLE_RSP,
                ChangePhotoShareTitleRsp,
                default_fields
            )
        }
        cmd::PHOTO_SHARE_PAYMENT_ADD_UPLOAD_GRID_REQ => {
            unsupported!(
                PHOTO_SHARE_PAYMENT_ADD_UPLOAD_GRID_RSP,
                PhotoSharePaymentAddUploadGridRsp
            )
        }
        cmd::GET_EXPRESS_ADDRESS_REQ => {
            unsupported!(
                GET_EXPRESS_ADDRESS_RSP,
                GetExpressAddressRsp,
                default_fields
            )
        }
        cmd::UPLOAD_EXPRESS_ADDRESS_REQ => {
            unsupported!(
                UPLOAD_EXPRESS_ADDRESS_RSP,
                UploadExpressAddressRsp,
                default_fields
            )
        }
        cmd::USE_ITEM_FRIEND_INTIMACY_REQ => {
            unsupported!(
                USE_ITEM_FRIEND_INTIMACY_RSP,
                UseItemFriendIntimacyRsp,
                default_fields
            )
        }
        cmd::INHERIT_CODE_USE_REQ => {
            unsupported!(INHERIT_CODE_USE_RSP, InheritCodeUseRsp, default_fields)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_module_slots_exist_and_no_request_has_two_owners() {
        let mut owners = std::collections::BTreeSet::new();
        assert_eq!(Subsystem::ALL[0], Subsystem::WorldAndScene);
        for id in WORLD {
            assert!(owners.insert(id.0));
        }
        for (binding, owner) in REGISTRATIONS.iter().zip(&Subsystem::ALL[1..]) {
            assert_eq!(binding.subsystem, *owner);
            for id in binding.requests {
                assert!(owners.insert(id.0));
                assert!(binding.handler.is_some());
            }
        }
    }
}
