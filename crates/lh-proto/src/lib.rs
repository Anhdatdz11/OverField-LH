#![forbid(unsafe_code)]

pub mod saved_wire;

use lh_types::MsgId;

pub mod pb {
    include!(concat!(env!("OUT_DIR"), "/pb.rs"));
}

include!(concat!(env!("OUT_DIR"), "/commands.rs"));

/// Shared wire projection for replies with only the status field populated.
#[derive(Clone, Copy, prost::Message)]
pub struct StatusOnly {
    #[prost(enumeration = "pb::StatusCode", tag = "1")]
    pub status: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RpcOutcomeClass {
    Success,
    ExpectedGameplayRejection,
    ProtocolOrServerError,
}

pub fn classify_outcome(message: MsgId, status: i32) -> RpcOutcomeClass {
    use RpcOutcomeClass::*;
    use commands::*;
    let expected: &[i32] = match message {
        VERIFY_LOGIN_TOKEN_RSP => &[5, 14, 15, 21, 31, 205],
        PLAYER_LOGIN_RSP => &[2, 3, 5, 10, 11, 14, 31],
        PLAYER_MAIN_DATA_RSP => &[11, 5],
        CHANGE_SCENE_CHANNEL_RSP => &[3, 11, 12, 226, 227, 228, 234, 236],
        PLAYER_OFFLINE_RSP
        | GET_ARCHIVE_INFO_RSP
        | SET_ARCHIVE_INFO_RSP
        | PLAYER_SCENE_RECORD_RSP => &[3],
        SCENE_SIT_CHAIR_RSP => &[3, 12, 17, 581, 582, 583],
        GARDEN_PLACE_CHARACTER_RSP => &[3, 12, 581],
        MULTIPLE_ACTION_ACCEPT_RSP
        | GM_CODE_RSP
        | CLIENT_LOG_AUTH_RSP
        | CLIENT_LOG_MESSAGE_RSP
        | UPLOAD_FG_BYTES_RSP
        | SCENE_SIT_VEHICLE_RSP
        | WISH_LIST_OPERATE_RSP
        | WISH_LIST_BY_SHOP_ID_RSP
        | WISH_LIST_BUY_RSP
        | SP_OPERATE_RSP
        | COLLAPSE_FAIL_RSP
        | ABYSS_FRIEND_RANK_RSP
        | MP_TEAM_CREATE_RSP
        | MP_SWAP_CHARACTER_RSP
        | MP_BEACON_ACTION_RSP
        | MP_TEAM_GAME_MODE_CHANGE_RSP
        | MP_TEAM_INFO_RSP
        | MP_GAME_START_RSP
        | MP_TEAM_RENAME_RSP
        | MP_TEAM_INVITE_RSP
        | MP_TEAM_JOIN_RSP
        | MP_TEAM_QUIT_RSP
        | MP_TEAM_KICK_MEMBER_RSP
        | MP_TEAM_DISMISS_RSP
        | MP_BEACON_PLAYER_READY_RSP
        | MP_PLAY_ROOM_EVENT_RSP
        | MP_PLAY_ROOM_READY_RSP
        | MP_PLAY_ROOM_REWARD_INFO_RSP
        | MP_PLAY_ROOM_EXIT_RSP
        | ABYSS_ALL_SERVER_RANK_RSP
        | BOSS_RUSH_FRIEND_RANK_RSP
        | BOSS_RUSH_FRIEND_DETAIL_RSP
        | CHALLENGE_FRIEND_RANK_RSP
        | GOMOKU_ONLINE_PLAYER_READY_RSP
        | GOMOKU_ONLINE_PLAYER_WATCH_RSP
        | GET_GOMOKU_ONLINE_CHESSBOARD_RSP
        | GOMOKU_ONLINE_PLAYER_PLACE_STONE_RSP
        | GOMOKU_ONLINE_PLAYER_LEAVE_RSP
        | GOMOKU_ONLINE_PLAYER_START_PLAY_RSP => &[2],
        // 1451 is "not paid": the server takes no real money, so it refuses every order on purpose.
        CREATE_PAY_ORDER_RSP => &[2, 1451],
        PLAYER_ENERGY_BUY_RSP
        | PLAYER_VITALITY_BUY_RSP
        | COLLECT_COIN_RSP
        | ITEM_SWEEP_RSP
        | TEMP_PACK_ITEM_DROP_RSP
        | TEMP_PACK_ITEM_STORE_RSP
        | TEMP_PACK_SORT_RSP
        | TEMP_PACK_WEAR_EQUIP_RSP
        | GAME_PLAY_REWARD_RSP
        | SHOP_INFO_RSP
        | SHOP_BUY_RSP
        | SUPPLY_BOX_REWARD_RSP
        | ITEM_USE_RSP
        | MONTH_CARD_REWARD_RSP
        | BUY_GAME_COIN_RSP
        | PLAYER_LEVEL_REWARD_RSP
        | TUTORIAL_RSP
        | ACCEPT_QUEST_RSP
        | CLAIM_QUEST_REWARD_RSP
        | GET_ACHIEVE_GROUP_AWARD_RSP
        | GET_ONE_ACHIEVE_AWARD_RSP
        | MANUAL_FLAG_UNLOCK_RSP
        | MANUAL_FLAG_REWARD_RSP
        | DAILY_TASK_EXCHANGE_RSP
        | CHARACTER_SKILL_LEVEL_UP_RSP
        | CHARACTER_STAR_UP_RSP
        | CHARACTER_LEVEL_UP_RSP
        | CHARACTER_LEVEL_BREAK_RSP
        | CHARACTER_EQUIP_UPDATE_RSP
        | CHARACTER_EQUIP_PRESET_SWITCH_RSP
        | POSTER_STAR_UP_RSP
        | POSTER_ILLUSTRATION_REWARD_RSP
        | LOCK_EQUIP_RSP
        | GET_CHARACTER_ACHIEVEMENT_LIST_RSP
        | GET_CHARACTER_ACHIEVEMENT_AWARD_RSP
        | GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_RSP
        | GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_RSP
        | UPDATE_TEAM_RSP
        | WEAPON_INSCRIPTION_INLAID_RSP
        | WEAPON_INSCRIPTION_REMOVE_RSP
        | CHARACTER_GATHER_WEAPON_UPDATE_RSP
        | EQUIP_DISASSEMBLE_RSP
        | WEAPON_STRENGTH_RSP
        | ARMOR_STRENGTH_RSP
        | CHANGE_PLAYER_SEX_RSP
        | OUTFIT_DYE_UNLOCK_INDEX_RSP
        | OUTFIT_DYE_RSP
        | OUTFIT_COLORANT_SELECT_RSP
        | OUTFIT_RANDOM_COLOR_RSP
        | OUT_FIT_DYE_SAVE_RSP
        | UPDATE_PLAYER_APPEARANCE_RSP
        | FLAG_BATTLE_STATE_UPDATE_RSP
        | BATTLE_ENCOUNTER_STATE_UPDATE_RSP
        | BATTLE_ENCOUNTER_INFO_RSP
        | DUNGEON_REPEAT_ENTER_RSP
        | DUNGEON_VIEW_RSP
        | DUNGEON_ENTER_RSP
        | DUNGEON_EXIT_RSP
        | DUNGEON_FINISH_RSP
        | DUNGEON_OPERATE_RSP
        | DUNGEON_TASK_FINISH_REWARD_RSP
        | DUNGEON_STAR_REWARD_RSP
        | DUNGEON_SWEEP_RSP
        | MONSTER_DEAD_RSP
        | CHARACTER_DEAD_RSP
        | CHARACTER_REVIVE_RSP
        | ABYSS_INFO_RSP
        | ABYSS_TEAM_UPDATE_RSP
        | ABYSS_TEAM_SWITCH_RSP
        | ABYSS_QUEST_REWARD_RSP
        | BOSS_RUSH_START_CHALLENGE_RSP
        | BOSS_RUSH_ENTER_STAGE_RSP
        | BOSS_RUSH_START_BATTLE_RSP
        | BOSS_RUSH_LEAVE_STAGE_RSP
        | BOSS_RUSH_TERMINATE_CHALLENGE_RSP
        | BOSS_RUSH_QUEST_REWARD_RSP
        | CHALLENGE_STATE_UPDATE_RSP
        | RIDDLE_STATE_UPDATE_RSP
        | COLLECTING_RSP
        | COLLECTION_REWARD_RSP
        | TREASURE_BOX_OPEN_RSP
        | TREASURE_BOX_PICKUP_RSP
        | PICKUP_RSP
        | GATHER_RSP
        | AREA_CLOSE_RSP
        | AREA_UNLOCK_RSP
        | AREA_LEVEL_UP_RSP
        | AREA_ACHIEVE_LIST_RSP
        | COLLECT_MOON_RSP
        | GET_COLLECT_MOON_INFO_RSP
        | EMOTION_MOON_INTERACT_RSP
        | PLACE_MOON_SPOT_RSP
        | COLLECT_VOICE_REGION_RSP
        | TREASURE_DIG_RSP
        | TREASURE_ILLUSTRATION_REWARD_RSP
        | GET_TREASURE_ACHIEVE_REWARD_RSP
        | GOMOKU_SINGLE_PLAYER_REWARD_RSP
        | PLAYER_ABILITY_LEVEL_UP_RSP
        | ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP
        | ABILITY_BADGE_PAGE_REWARD_RSP
        | ABILITY_BADGE_ACHIEVE_REWARD_RSP
        | BLESS_TREE_RSP
        | BLESS_TREE_UNLOCK_RSP
        | GACHA_RSP
        | GACHA_FULL_PICK_RSP
        | GACHA_RECORD_RSP
        | OPTIONAL_UP_POOL_ITEM_RSP
        | CHOOSE_GACHA_RSP
        | GET_ONE_TYPE_LIFE_PICTORIAL_BOOK_COUNT_RSP
        | COOKING_FOOD_RSP
        | MAKE_PROP_RSP
        | HANDICRAFT_RSP
        | SEWING_RSP
        | GET_LIFE_ACHIEVEMENT_REWARD_RSP
        | LIFE_LEVE_UP_RSP
        | GET_LIFE_ACHIEVE_RSP
        | LIFE_SKILL_LEVEL_UP_RSP
        | GET_LIFE_SKILL_RSP
        | FISHING_RSP
        | SWITCH_GARDEN_STATUS_RSP
        | DO_LIKES_RSP
        | GARDEN_LIKE_RECORD_RSP
        | HANDING_FURNITURE_RSP
        | TAKE_OUT_HANDING_FURNITURE_RSP
        | GARDEN_FURNITURE_SAVE_RSP
        | GARDEN_SCHEME_FURNITURE_LIST_RSP
        | GARDEN_FURNITURE_SCHEME_SET_NAME_RSP
        | GARDEN_FURNITURE_SCHEME_RSP
        | SET_ROOM_DECOR_RSP
        | ACTIVITY_SIGN_IN_RSP
        | ACTIVITY_QUEST_REWARD_RSP
        | ACTIVITY_REGULAR_REWARD_RSP
        | ACTIVITY_GIFT_REWARD_RSP
        | ACTIVITY_BATTLE_PASS_BUY_EXP_RSP
        | GET_ACTIVITY_BATTLE_PASS_LEVEL_REWARD_RSP
        | GET_ACTIVITY_BATTLE_PASS_QUEST_REWARD_RSP
        | ACTIVITY_TURNTABLE_DRAW_RSP
        | ACTIVITY_TURNTABLE_RECORD_RSP
        | RESTAURANT_GAME_INFO_RSP
        | RESTAURANT_GAME_OPERATE_RSP
        | RESTAURANT_GAME_EAT_RSP
        | RESTAURANT_GAME_QUEST_REWARD_RSP
        | ACTIVITY_SANDBAG_REWARD_RSP
        | ACTIVITY_SANDBAG_HIT_RSP
        | ACTIVITY_KOI_USE_ITEM_RSP
        | EXPLORE_RSP
        | EXPLORE_QUICK_FINISH_RSP
        | EXPLORE_REWARD_RSP
        | EXPLORE_CANCEL_RSP
        | EXPLORE_COLLECT_REWARD_RSP
        | INTERVAL_START_RSP
        | INTERVAL_JOIN_RSP
        | INTERVAL_QUICK_RSP
        | INTERVAL_REWARD_RSP
        | PET_CAPTURE_RSP
        | PET_RENAME_RSP
        | PET_DECOMPOSE_RSP
        | GET_PET_RSP
        | CHANGE_PET_RSP
        | OPERATE_MAILS_RSP
        | USE_REDEMPTION_CODE_RSP
        | NPC_TALK_RSP
        | POP_EMOJI_RSP
        | PLACE_CAMP_FIRE_RSP
        | SCENE_INTER_ACTION_PLAY_STATUS_RSP
        | REMOVE_CAMP_FIRE_RSP
        | SEND_ACTION_RSP
        | CLAP_RSP
        | THROW_DICE_RSP
        | ACTION_STUDY_RSP
        | GENERIC_GAME_A_RSP
        | GENERIC_SCENE_A_RSP
        | GENERIC_SCENE_B_RSP
        | UNFREEZE_PLAYER_ACTION_RSP
        | CHANGE_MUSICAL_ITEM_RSP
        | PLAY_MUSIC_NOTE_RSP => &[
            2, 3, 11, 12, 13, 207, 380, 381, 382, 423, 430, 494, 570, 661, 692, 697, 853, 865, 903,
            1325, 1361, 1410, 1445, 1812,
        ],
        ACTIVITY_INVITE_REWARD_CLAIM_RSP
        | INVITE_CODE_USE_RSP
        | ACTIVITY_RECALL_REWARD_CLAIM_RSP
        | RECALL_CODE_USE_RSP
        | ACTIVITY_UPLOAD_WISH_TXT_RSP
        | FRIEND_SEARCH_RSP
        | FRIEND_ADD_RSP
        | FRIEND_DEL_RSP
        | FRIEND_BLACK_RSP
        | FRIEND_HANDLE_RSP
        | SET_FRIEND_EXT_INFO_RSP
        | CHANGE_CHAT_CHANNEL_RSP
        | SEND_CHAT_MSG_RSP
        | OTHER_PLAYER_INFO_RSP
        | PRIVATE_CHAT_MSG_RECORD_RSP
        | REPORT_RSP
        | ACCOUNT_NAME_BINDING_CANCEL_RSP
        | UPLOAD_PHOTO_SHARE_RSP
        | CHANGE_PHOTO_SHARE_TITLE_RSP
        | PHOTO_SHARE_SEARCH_RSP
        | PHOTO_SHARE_DETAIL_RSP
        | OPERATE_PHOTO_SHARE_RSP
        | PHOTO_SHARE_COPY_FASHION_DYE_RSP
        | PHOTO_SHARE_PAYMENT_ADD_UPLOAD_GRID_RSP
        | GET_EXPRESS_ADDRESS_RSP
        | UPLOAD_EXPRESS_ADDRESS_RSP
        | USE_ITEM_FRIEND_INTIMACY_RSP
        | INHERIT_CODE_USE_RSP => &[2],
        PLAYER_ENERGY_INFO_RSP
        | PLAYER_VITALITY_RSP
        | GET_ACHIEVE_GROUP_LIST_RSP
        | GET_WEAPON_RSP
        | GET_ARMOR_RSP
        | GET_POSTER_RSP
        | GET_ALL_CHARACTER_EQUIP_RSP
        | UNLOCK_HEAD_LIST_RSP
        | PLAYER_LEVEL_EXP_NOTICE
        | FLAG_UNLOCK_ADD_NOTICE
        | FLAG_UN_LOCK_REMOVE_NOTICE
        | DAILY_TASK_UPDATE_NOTICE
        | TEAM_CHAR_EXP_UPDATE_NOTICE
        | OUTFIT_PRESET_UPDATE_NOTICE
        | SHOP_REFRESH_NOTICE
        | SHOP_INIT_NOTICE
        | GAME_REFRESH_NOTICE
        | GATHER_SCENE_LIMIT_RECOVERY_NOTICE
        | FRIEND_HANDLE_NOTICE
        | CHAT_MSG_NOTICE
        | MP_TEAM_BEACON_NOTICE
        | MP_TEAM_GAME_MODE_CHANGE_NOTICE
        | SCENE_MP_BEACON_NOTICE
        | MP_BEACON_CAN_START_NOTICE
        | MP_TEAM_DISMISS_NOTICE
        | MP_TEAM_INVITE_NOTICE
        | MP_TEAM_PLAYER_KICKED_NOTICE
        | MP_TEAM_MEMBER_NOTICE
        | MP_TEAM_RENAME_NOTICE
        | MP_ROOM_ASSIGN_HOST_NOTICE
        | MP_ROOM_DISMISS_NOTICE
        | MP_ROOM_ENTER_NOTICE
        | MP_PLAY_ROOM_EVENT_NOTICE
        | MP_PLAY_ROOM_SETTLEMENT_NOTICE
        | MP_PLAY_ROOM_EXIT_NOTICE
        | CHAT_UN_LOCK_EXPRESSION_NOTICE
        | QUEST_NOTICE
        | ACHIEVE_NOTICE
        | ACHIEVE_FINISH_NOTICE
        | ACHIEVE_ACTION_UN_LOCK_NOTICE
        | PLAYER_TIRED_DROP_NOTICE
        | PACK_NOT_SHOW_NOTICE
        | MONTH_CARD_NOTICE
        | MOON_QUEST_GAME_PLAY_REWARD_NOTICE
        | BLESS_TREE_NOTICE
        | PLACE_MOON_SPOT_NOTICE
        | PLAYER_ABILITY_UNLOCK_NOTICE
        | LIFE_PROFICIENCY_NOTICE
        | LIFE_ACHIEVE_NOTICE
        | FISHING_RESULT_NOTICE
        | LIFE_SKILL_LEVEL_UP_NOTICE
        | ACTIVITY_SIGN_IN_DATA_NOTICE
        | ACTIVITY_CHANGE_NOTICE
        | ACTIVITY_QUEST_DATA_NOTICE
        | ACTIVITY_REGULAR_DATA_NOTICE
        | ACTIVITY_BATTLE_PASS_INFO_NOTICE
        | RESTAURANT_GAME_DAY_NOTICE
        | ACTIVITY_SANDBAG_NOTICE
        | ACTIVITY_SANDBAG_DROP_NOTICE
        | ROOM_DECOR_NOTICE
        | POP_EMOJI_NOTICE
        | PLACE_CAMP_FIRE_NOTICE
        | SCENE_INTER_ACTION_PLAY_STATUS_NOTICE
        | REMOVE_CAMP_FIRE_NOTICE
        | SEND_ACTION_NOTICE
        | CLAP_RESULT_NOTICE
        | THROW_DICE_NOTICE
        | THROW_DICE_RESULT_NOTICE
        | ACTION_STUDY_NOTICE
        | SCENE_WEATHER_CHANGE_NOTICE
        | ACTIVITY_GIFT_DATA_NOTICE
        | MODULE_CLOSE_NOTICE
        | ACTIVITY_TURNTABLE_DATA_NOTICE
        | GM_RECOMMEND_CHANNEL_NOTICE
        | INTERVAL_CHANGE_NOTICE
        | PLAYER_BUFF_NOTICE => &[],
        PLAYER_SCENE_SYNC_DATA_NOTICE => &[17],
        CHANGE_NICK_NAME_RSP => &[6, 7, 8, 9, 13],
        CHANGE_SIGN_RSP => &[6, 7, 8],
        UNLOCK_WORLD_LEVEL_RSP => &[220, 12, 2],
        CHANGE_WORLD_LEVEL_RSP => &[3, 12, 2],
        OUTFIT_PRESET_UPDATE_RSP => &[3, 12, 13],
        CHANGE_HEAD_RSP
        | CHANGE_PHONE_BACKGROUND_RSP
        | CHANGE_PHONE_CASE_RSP
        | OUTFIT_PRESET_SWITCH_RSP
        | OUTFIT_HIDE_SWITCH_RSP
        | UPDATE_CHARACTER_APPEARANCE_RSP => &[3, 12],
        PLACE_FURNITURE_RSP => &[13, 12, 3],
        TAKE_OUT_FURNITURE_RSP => &[3, 2, 12, 581],
        GARDEN_FURNITURE_REMOVE_ALL_RSP | GARDEN_FURNITURE_APPLY_SCHEME_RSP => {
            &[2, 3, 11, 12, 13, 581]
        }
        GET_GARDEN_INFO_RSP => &[11],
        CHANGE_IS_HIDE_BIRTHDAY_RSP | CHANGE_HIDE_TYPE_RSP => &[3],
        TRANSMIT_SCENE_RSP | SCENE_TRANSMIT_RSP => &[11, 12, 17, 229, 234],
        PLAYER_PING_RSP
        | GACHA_LIST_RSP
        | WISH_LIST_BY_FRIEND_ID_RSP
        | FRIEND_RSP
        | BOSS_RUSH_INFO_RSP
        | SELF_INTERVAL_INIT_RSP
        | FRIEND_INTERVAL_INIT_RSP
        | POSTER_ILLUSTRATION_LIST_RSP
        | WORLD_LEVEL_ACHIEVE_LIST_RSP
        | SUPPLY_BOX_INFO_RSP
        | ABILITY_BADGE_LIST_RSP
        | TREASURE_ILLUSTRATION_INFO_RSP
        | PLAYER_ABILITY_LIST_RSP
        | GET_LIFE_INFO_RSP
        | SCENE_PROCESS_LIST_RSP
        | GET_MAILS_RSP
        | GET_ACHIEVE_ONE_GROUP_RSP
        | EXPLORE_INIT_RSP
        | GENERIC_GAME_B_RSP
        | GET_COLLECT_ITEM_IDS_RSP
        | MANUAL_LIST_RSP
        | GARDEN_FURNITURE_BATCH_UPDATE_NOTICE
        | FURNITURE_ITEM_CHANGE_NOTICE
        | GARDEN_PLACE_CHARACTER_NOTICE
        | SCENE_DATA_NOTICE
        | SERVER_SCENE_SYNC_DATA_NOTICE
        | CHARACTER_BP_BUY_NOTICE
        | PACK_NOTICE
        | PET_WAREHOUSE_LIMIT_NOTICE
        | ABYSS_SERVER_RANK_NOTICE
        | COLLECT_MOON_INFO_UPDATE_NOTICE
        | PLAYER_UNLOCK_FUNCTION_NOTICE
        | CHARACTER_APPEARANCE_UPDATE_NOTICE
        | SCENE_GARDEN_FURNITURE_UPDATE_NOTICE
        | SCENE_GARDEN_FURNITURE_REMOVE_NOTICE => &[],
        _ => return ProtocolOrServerError,
    };
    if status == pb::StatusCode::Ok as i32 {
        Success
    } else if expected.contains(&status) {
        ExpectedGameplayRejection
    } else {
        ProtocolOrServerError
    }
}

#[cfg(test)]
mod tests {
    use super::{RpcOutcomeClass::*, *};

    #[test]
    fn status_codes_depend_on_the_message() {
        use commands::*;
        assert_eq!(classify_outcome(PLAYER_PING_RSP, 1), Success);
        assert_eq!(classify_outcome(PLAYER_PING_RSP, 0), ProtocolOrServerError);
        for notice in [
            SCENE_DATA_NOTICE,
            GAME_REFRESH_NOTICE,
            GATHER_SCENE_LIMIT_RECOVERY_NOTICE,
            CHAT_UN_LOCK_EXPRESSION_NOTICE,
            PLAYER_SCENE_SYNC_DATA_NOTICE,
            SERVER_SCENE_SYNC_DATA_NOTICE,
            PACK_NOTICE,
            PLAYER_UNLOCK_FUNCTION_NOTICE,
            CHARACTER_APPEARANCE_UPDATE_NOTICE,
            GARDEN_FURNITURE_BATCH_UPDATE_NOTICE,
            FURNITURE_ITEM_CHANGE_NOTICE,
            SCENE_GARDEN_FURNITURE_UPDATE_NOTICE,
            SCENE_GARDEN_FURNITURE_REMOVE_NOTICE,
            LIFE_SKILL_LEVEL_UP_NOTICE,
            ACTIVITY_SIGN_IN_DATA_NOTICE,
            ACTIVITY_CHANGE_NOTICE,
            ACTIVITY_QUEST_DATA_NOTICE,
            ACTIVITY_REGULAR_DATA_NOTICE,
            ACTIVITY_BATTLE_PASS_INFO_NOTICE,
            RESTAURANT_GAME_DAY_NOTICE,
            ACTIVITY_SANDBAG_NOTICE,
            ACTIVITY_SANDBAG_DROP_NOTICE,
        ] {
            assert_eq!(classify_outcome(notice, 0), ProtocolOrServerError);
            assert_eq!(classify_outcome(notice, 1), Success);
        }
        assert_eq!(
            classify_outcome(SCENE_DATA_NOTICE, 0),
            ProtocolOrServerError
        );
        assert_eq!(
            classify_outcome(CHANGE_SIGN_RSP, 6),
            ExpectedGameplayRejection
        );
        assert_eq!(classify_outcome(PLAYER_PING_RSP, 6), ProtocolOrServerError);
        assert_eq!(
            classify_outcome(
                CREATE_PAY_ORDER_RSP,
                crate::pb::StatusCode::NotPayment as i32
            ),
            RpcOutcomeClass::ExpectedGameplayRejection
        );
        assert_eq!(
            classify_outcome(CHANGE_WORLD_LEVEL_RSP, 2),
            ExpectedGameplayRejection
        );
        assert_eq!(classify_outcome(CHANGE_SIGN_RSP, 2), ProtocolOrServerError);
        assert_eq!(
            classify_outcome(TREASURE_BOX_PICKUP_RSP, 1410),
            ExpectedGameplayRejection
        );
        assert_eq!(
            classify_outcome(GAME_PLAY_REWARD_RSP, 1410),
            ExpectedGameplayRejection
        );
        assert_eq!(classify_outcome(SCENE_WEATHER_CHANGE_NOTICE, 1), Success);
        assert_eq!(classify_outcome(ACTIVITY_GIFT_DATA_NOTICE, 1), Success);
        assert_eq!(classify_outcome(MODULE_CLOSE_NOTICE, 1), Success);
        assert_eq!(classify_outcome(ACTIVITY_TURNTABLE_DATA_NOTICE, 1), Success);
        assert_eq!(classify_outcome(GM_RECOMMEND_CHANNEL_NOTICE, 1), Success);
        assert_eq!(classify_outcome(INTERVAL_CHANGE_NOTICE, 1), Success);
        assert_eq!(classify_outcome(PLAYER_BUFF_NOTICE, 1), Success);
        assert_eq!(classify_outcome(GACHA_RSP, 1325), ExpectedGameplayRejection);
        assert_eq!(
            classify_outcome(PLAYER_VITALITY_BUY_RSP, 1361),
            ExpectedGameplayRejection
        );
        assert_eq!(
            classify_outcome(GATHER_RSP, 1445),
            ExpectedGameplayRejection
        );
        assert_eq!(classify_outcome(MsgId(u32::MAX), 1), ProtocolOrServerError);
    }

    #[test]
    fn manual_flag_finish_count_round_trips_all_presence_states() {
        use prost::Message;

        for (expected, wire) in [
            (None, &[][..]),
            (Some(0), &[0x18, 0x00][..]),
            (Some(23), &[0x18, 0x17][..]),
        ] {
            let decoded = pb::ManualFlag::decode(wire).unwrap();
            assert_eq!(expected, decoded.dungeon_task_finish_num);
            assert_eq!(decoded.encode_to_vec(), wire);
        }
    }
}
