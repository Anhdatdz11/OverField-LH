use super::{Mode, Replies};
use anyhow::Result;
use lh_application::boot::{self, Query, ReadError};
use lh_application::ports::Clock;
use lh_net::Frame;
use lh_proto::{commands as cmd, pb};
use lh_store_sqlite::SqliteStore;
use lh_types::{MsgId, PlayerId};

/// Drops a found rift that has closed again and moves the times to the client's clock.
fn project_rift(
    rift: &mut pb::SelfIntervalInitRsp,
    catalog: &lh_catalog::Catalog,
    clock: &dyn Clock,
) {
    let closed = catalog
        .explore_interval_config(rift.interval_id)
        .is_none_or(|cfg| {
            clock.unix_millis() >= rift.end_time.saturating_add(cfg.retention_time_ms)
        });
    if !rift.is_start && closed {
        rift.interval_id = 0;
        rift.end_time = 0;
    }
    rift.end_time = clock.client_deadline_ms(rift.end_time);
    if let Some(info) = &mut rift.interval {
        info.finish_time = clock.client_deadline_ms(info.finish_time);
        info.create_time = clock.client_deadline_ms(info.create_time);
        for member in &mut info.member {
            member.join_time = clock.client_deadline_ms(member.join_time);
        }
    }
}

pub(super) async fn dispatch(
    store: &SqliteStore,
    mode: &Mode,
    player: PlayerId,
    clock: &dyn Clock,
    input: &Frame,
    replies: &mut Replies<'_>,
) -> Result<Option<Frame>> {
    let query = match input.msg_id() {
        cmd::GACHA_LIST_REQ => {
            let _: pb::GachaListReq = input.decode_message()?;
            Query::Gacha
        }
        cmd::WISH_LIST_BY_FRIEND_ID_REQ => Query::Wish(
            input
                .decode_message::<pb::WishListByFriendIdReq>()?
                .player_id,
        ),
        cmd::FRIEND_REQ => Query::Friends(input.decode_message::<pb::FriendReq>()?.r#type),
        cmd::BOSS_RUSH_INFO_REQ => {
            let asked = input.decode_message::<pb::BossRushInfoReq>()?.season_id;
            // The client asks for season 0 after the login (`BossRushSystem.Init`) and learns from
            // the answer which season it is. Without one it shows the mode as "coming soon".
            Query::BossRush(match asked {
                0 => mode
                    .catalog()?
                    .boss_rush_current_season(clock.unix_seconds())
                    .unwrap_or(0),
                season => season,
            })
        }
        cmd::SELF_INTERVAL_INIT_REQ => {
            let _: pb::SelfIntervalInitReq = input.decode_message()?;
            Query::SelfInterval
        }
        cmd::FRIEND_INTERVAL_INIT_REQ => {
            let _: pb::FriendIntervalInitReq = input.decode_message()?;
            Query::FriendInterval
        }
        cmd::POSTER_ILLUSTRATION_LIST_REQ => {
            let _: pb::PosterIllustrationListReq = input.decode_message()?;
            Query::Posters
        }
        cmd::WORLD_LEVEL_ACHIEVE_LIST_REQ => {
            let _: pb::WorldLevelAchieveListReq = input.decode_message()?;
            Query::WorldAchievements
        }
        cmd::SUPPLY_BOX_INFO_REQ => {
            let _: pb::SupplyBoxInfoReq = input.decode_message()?;
            Query::Supply
        }
        cmd::ABILITY_BADGE_LIST_REQ => {
            Query::Badges(input.decode_message::<pb::AbilityBadgeListReq>()?.scene_id)
        }
        cmd::TREASURE_ILLUSTRATION_INFO_REQ => {
            let _: pb::TreasureIllustrationInfoReq = input.decode_message()?;
            Query::Treasure
        }
        cmd::PLAYER_ABILITY_LIST_REQ => {
            let _: pb::PlayerAbilityListReq = input.decode_message()?;
            Query::Ability
        }
        cmd::GET_LIFE_INFO_REQ => {
            Query::Life(input.decode_message::<pb::GetLifeInfoReq>()?.life_type)
        }
        cmd::SCENE_PROCESS_LIST_REQ => {
            let _: pb::SceneProcessListReq = input.decode_message()?;
            Query::SceneProcess
        }
        cmd::GET_MAILS_REQ => {
            let _: pb::GetMailsReq = input.decode_message()?;
            Query::Mail
        }
        cmd::GET_ACHIEVE_ONE_GROUP_REQ => Query::Achievements(
            input
                .decode_message::<pb::GetAchieveOneGroupReq>()?
                .group_id,
        ),
        cmd::EXPLORE_INIT_REQ => {
            let _: pb::ExploreInitReq = input.decode_message()?;
            Query::Explore
        }
        cmd::GENERIC_GAME_B_REQ => {
            let request: pb::GenericGameBReq = input.decode_message()?;
            if request.generic_msg_id == pb::GenericMsgId::DungeonMulti as u32 {
                let dungeon_id = request
                    .params
                    .first()
                    .and_then(|p| u32::try_from(p.int_value).ok())
                    .filter(|&id| id != 0);
                let mut params = request.params;
                if let Some(did) = dungeon_id {
                    let pending =
                        lh_application::handlers::world_and_scene::SceneReader::archive_value(
                            store,
                            player,
                            &format!("dungeon_multi:{did}"),
                        )
                        .await?
                        .and_then(|v| v.trim().parse::<i64>().ok())
                        .filter(|&r| (1..=3).contains(&r));
                    let rate = if let Some(r) = pending {
                        r
                    } else {
                        store
                            .active_dungeon_multi(player, did)
                            .await?
                            .map(i64::from)
                            .unwrap_or(1)
                    };
                    if params.len() < 2 {
                        params.push(pb::CommonParam {
                            param_type: 1,
                            int_value: rate,
                            ..Default::default()
                        });
                    } else {
                        params[1].int_value = rate;
                    }
                }
                return Ok(Some(replies.encoded(
                    cmd::GENERIC_GAME_B_RSP,
                    pb::StatusCode::Ok as i32,
                    prost::Message::encode_to_vec(&pb::GenericGameBRsp {
                        status: pb::StatusCode::Ok as i32,
                        generic_msg_id: request.generic_msg_id,
                        params,
                        param_map: request.param_map,
                    }),
                )));
            }
            Query::Collections {
                selector: request.generic_msg_id,
                empty_params: request.params.is_empty() && request.param_map.is_empty(),
            }
        }
        cmd::GET_COLLECT_ITEM_IDS_REQ => {
            let _: pb::GetCollectItemIdsReq = input.decode_message()?;
            Query::Items
        }
        cmd::MANUAL_LIST_REQ => {
            let _: pb::ManualListReq = input.decode_message()?;
            Query::Manual
        }
        _ => return Ok(None),
    };
    let catalog = mode.catalog()?;
    if matches!(query, Query::Gacha) {
        if let Err(error) =
            lh_application::handlers::gacha::reconcile_gacha(store, catalog, player).await
        {
            tracing::warn!(%error, "gacha section unavailable");
            let status = pb::StatusCode::CfgNotFound as i32;
            return Ok(Some(replies.encoded(
                cmd::GACHA_LIST_RSP,
                status,
                prost::Message::encode_to_vec(&pb::GachaListRsp {
                    status,
                    ..Default::default()
                }),
            )));
        }
        use lh_application::ports::{Repository, UnitOfWork};
        let hydration: Result<(), lh_application::ServiceError> = async {
            let mut tx = store.begin().await?;
            let res = lh_application::onboarding::reconcile_v2_deferred_state_tx(
                &mut tx, catalog, player,
            )
            .await;
            match res {
                Ok(()) => tx.commit().await.map_err(Into::into),
                Err(err) => {
                    tx.rollback().await?;
                    Err(err)
                }
            }
        }
        .await;
        if let Err(error) = hydration {
            tracing::warn!(%error, "gacha v2 recovery unavailable");
            let status = pb::StatusCode::CfgNotFound as i32;
            return Ok(Some(replies.encoded(
                cmd::GACHA_LIST_RSP,
                status,
                prost::Message::encode_to_vec(&pb::GachaListRsp {
                    status,
                    ..Default::default()
                }),
            )));
        }
    }
    if let Query::BossRush(season) = query
        && let Err(error) = lh_application::handlers::combat_and_dungeon::refresh_season(
            store,
            catalog,
            player,
            season,
            clock.unix_seconds(),
        )
        .await
    {
        tracing::warn!(%error, "the boss rush season was not brought up to date");
    }
    let result = boot::read(store, catalog, player, query).await;
    if let Err(ReadError::Gap(gap)) = &result {
        tracing::warn!(req_msg_id=gap.req_msg_id, rsp_msg_id=gap.rsp_msg_id,
            selector=gap.selector, section=gap.section, field=%gap.field, reason=%gap.reason,
            "BootProjectionGap");
    }
    let (_, response) = query.ids();
    let mut result = result?;
    if let boot::Reply::SupplyBoxInfoRsp(supply) = &mut result {
        supply.next_reward_time = clock.client_deadline(supply.next_reward_time);
    }
    if let boot::Reply::BossRushInfoRsp(rsp) = &mut result
        && let Some(info) = &mut rsp.info
    {
        info.challenge_end_time = clock.client_deadline(info.challenge_end_time);
    }
    if let boot::Reply::SelfIntervalInitRsp(rift) = &mut result {
        project_rift(rift, catalog, clock);
    }
    if let boot::Reply::GachaListRsp(list) = &mut result
        && !catalog.gacha_all_banners().is_empty()
    {
        let now_secs = clock.unix_seconds();
        list.gachas.retain(|g| {
            lh_application::handlers::gacha::is_banner_visible(
                catalog,
                g.gacha_id,
                g.gacha_times,
                now_secs,
            )
        });
    }
    Ok(Some(replies.encoded(
        MsgId(response),
        pb::StatusCode::Ok as i32,
        result.encode(),
    )))
}

pub(super) fn closed_banners(
    catalog: &lh_catalog::Catalog,
    list: &pb::GachaListRsp,
    now: i64,
) -> Vec<u32> {
    if list.status != 1 {
        return Vec::new();
    }
    catalog
        .gacha_all_banners()
        .into_iter()
        .filter_map(|banner| {
            let id = banner.gacha_id;
            let (start, end) = catalog.gacha_banner_window(id);
            let missing_window = matches!(banner.ui_gacha_type, 3 | 4)
                && id < 900_000
                && (start.is_none() || end.is_none());
            (missing_window
                || end.is_some_and(|t| t <= now)
                || (matches!(banner.ui_gacha_type, 1 | 6)
                    && !list.gachas.iter().any(|g| g.gacha_id == id)))
            .then_some(id)
        })
        .collect()
}
