use super::{
    Mode, Replies,
    directory::{Directory, Member, SeatResult},
    status,
};
use crate::{fixture::OK, m1};
use anyhow::Result;
use lh_application::{
    ServiceError,
    handlers::{
        Subsystem,
        combat_and_dungeon::{CombatDungeonReader, dungeon_wire},
        exploration::{
            WorldChestPhase, gather_usage_wire, pending_item_to_detail, rewarded_on_pickup,
        },
        world_and_scene::{self as scene, SceneReader, SceneRecording, WorldArchive},
    },
    ports::{
        Clock, CommandContext, HandlerOutput, InboundCommand, NoticeSink, OutboundCommand,
        Repository, StoreError, SubsystemHandler, UnitOfWork,
    },
};
use lh_domain::{
    GardenChannel, World9999ChannelBand,
    economy::cn_day_number,
    scene::{ScenePose, SceneRoom, SceneSeat},
};
use lh_net::Frame;
use lh_proto::{commands as cmd, pb, pb::StatusCode};
use lh_store_sqlite::SqliteStore;
use lh_types::{MsgId, PlayerId, PlayerLabel};
use prost::Message;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::{sync::broadcast, time::Instant};

const SAVE_INTERVAL: Duration = Duration::from_millis(250);
const BAD_REQ: i32 = StatusCode::BadReq as i32;

#[derive(Clone)]
pub(super) struct World {
    pub(super) hub: super::multiplayer::ChannelHub,
    pub directory: Directory,
    pub events: broadcast::Sender<SceneEvent>,
    pub(super) dice: super::dice::DiceTable,
}

#[derive(Clone)]
pub(super) struct SceneEvent {
    pub origin: u64,
    pub room: SceneRoom,
    pub message: MsgId,
    pub body: Vec<u8>,
    pub exclude_player: Option<PlayerId>,
}

pub(super) struct Presence {
    pub member: Member,
    pub roster: BTreeSet<u32>,
    pub lead: Option<u32>,
    pending: Option<SceneRecording>,
    last_write: Instant,
    last_record_packet: u32,
    pub(super) in_dungeon: bool,
    pub(super) entered_at_secs: i64,
}

impl Presence {
    pub(super) fn dungeon_return_point(
        &self,
    ) -> lh_application::handlers::combat_and_dungeon::DungeonReturnPoint {
        let lead = self
            .member
            .avatar
            .as_ref()
            .and_then(|a| a.team.as_ref())
            .and_then(|t| t.char1.as_ref());
        let pose = lead
            .and_then(|actor| {
                ScenePose::new(
                    actor.pos.as_ref().map(vector_meters),
                    actor.rot.as_ref().map(|v| vector_meters(v)[1]),
                )
            })
            .unwrap_or_default();
        lh_application::handlers::combat_and_dungeon::DungeonReturnPoint::new(
            self.member.room,
            pose,
            lead.map(|actor| actor.char_id),
        )
    }

    pub(super) fn enter_dungeon(&mut self) {
        self.in_dungeon = true;
        self.pending = None;
    }

    pub(super) async fn flush(&mut self, store: &SqliteStore) -> Result<()> {
        if let Some(pending) = &self.pending {
            scene::save_recording(store, self.member.player, pending).await?;
            self.pending = None;
            self.last_write = Instant::now();
        }
        Ok(())
    }

    pub(super) fn flush_deadline(&self) -> Option<Instant> {
        self.pending
            .as_ref()
            .map(|_| self.last_write + SAVE_INTERVAL)
    }

    async fn record(&mut self, store: &SqliteStore, record: SceneRecording) -> Result<()> {
        apply_pose(self.member.avatar.as_mut(), record.pose);
        if !self.member.room.can_save(self.member.player) {
            return Ok(());
        }
        if let Some(current) = self.pending.as_mut() {
            current.merge(record);
        } else {
            self.pending = Some(record);
        }
        if self.last_write.elapsed() >= SAVE_INTERVAL {
            self.flush(store).await?;
        }
        Ok(())
    }
}

impl World {
    pub(super) fn push(&self, origin: u64, room: SceneRoom, message: MsgId, body: &impl Message) {
        let _ = self.events.send(SceneEvent {
            origin,
            room,
            message,
            body: body.encode_to_vec(),
            exclude_player: None,
        });
    }

    pub(super) fn entity(&self, origin: u64, member: &Member, action: pb::SceneActionType) {
        if let Some(avatar) = &member.avatar {
            let _ = self.events.send(SceneEvent {
                origin,
                room: member.room,
                message: cmd::SERVER_SCENE_SYNC_DATA_NOTICE,
                body: m1::scene_entity(avatar, action).encode_to_vec(),
                exclude_player: Some(member.player),
            });
        }
    }

    /// Shows a changed Abyss title to the room and returns the place for the player's own notice.
    pub(super) async fn refresh_abyss_title(
        &self,
        store: &SqliteStore,
        catalog: &lh_catalog::Catalog,
        now_secs: i64,
        session: u64,
        presence: &mut Presence,
    ) -> Result<Option<u32>> {
        let player = presence.member.player;
        let rank = lh_application::abyss_rank::title_rank(store, catalog, player, now_secs).await?;
        let Some(avatar) = presence.member.avatar.as_mut() else {
            return Ok(None);
        };
        if avatar.abyss_rank == rank {
            return Ok(None);
        }
        avatar.abyss_rank = rank;
        self.directory
            .enter(session, presence.member.clone())
            .await?;
        if !presence.in_dungeon {
            self.entity(
                session,
                &presence.member,
                pb::SceneActionType::UpdateAbyssRank,
            );
        }
        Ok(Some(rank))
    }

    pub(super) async fn prepare(
        &self,
        ctx: &WorldContext<'_>,
        room: SceneRoom,
        pose: ScenePose,
        snapshot: &lh_application::state::Snapshot,
        schemes: &lh_application::state::FashionDyeSchemes,
    ) -> Result<(Presence, pb::SceneData)> {
        let active_pet = ctx.store.active_pet(ctx.player).await?;
        let mut avatar = m1::scene_player(snapshot, schemes, active_pet.as_ref());
        apply_pose(avatar.as_mut(), pose);
        let catalog = ctx.mode.catalog()?;
        let now_secs = ctx.clock.unix_seconds();
        if let Some(avatar) = avatar.as_mut() {
            avatar.abyss_rank =
                lh_application::abyss_rank::title_rank(ctx.store, catalog, ctx.player, now_secs)
                    .await?;
        }
        let camp_fires = ctx
            .store
            .list_room_campfires(room.scene_id, room.channel_id, now_secs)
            .await?
            .iter()
            .map(scene::campfire_to_wire)
            .collect();
        let moon_spots = ctx
            .store
            .list_room_moon_spots(room.scene_id, room.channel_id, now_secs)
            .await?
            .iter()
            .map(lh_application::handlers::exploration::moon_spot_to_wire)
            .collect();
        let host_time = lh_domain::world_clock::HostCivilTime::from_unix_millis(
            ctx.clock.client_millis(),
            i64::from(m1::SERVER_TIME_ZONE),
        );
        let mut data = pb::SceneData {
            scene_id: room.scene_id,
            channel_id: room.channel_id,
            channel_label: room.channel_label,
            players: avatar.clone().into_iter().collect(),
            current_gather_group_id: catalog.scene_gather_group(room.scene_id),
            tod_time: host_time.tod_time_secs,
            weather_type: host_time.current_weather_type(),
            camp_fires,
            moon_spots,
            ..Default::default()
        };
        self.project_exploration(ctx, &mut data).await?;
        let kinds: Vec<_> = (0..6)
            .filter(|&kind| catalog.gather_limit(room.scene_id, kind).is_some())
            .collect();
        if !kinds.is_empty() {
            let today = cn_day_number(ctx.clock.unix_seconds());
            let usage = ctx
                .store
                .scene_gather_usage(ctx.player, room.scene_id, today)
                .await?;
            data.gather_limits = kinds
                .into_iter()
                .map(|kind| gather_usage_wire(kind, usage.get(&kind).copied().unwrap_or_default()))
                .collect();
        }
        if room.scene_id == GardenChannel::SCENE.0
            && let Some(owner) = room.garden_owner
        {
            let mut seats = Vec::new();
            let mut projected = pb::SceneGardenData::default();
            if let Some((garden, held, saved_seats)) = ctx.store.garden_view(owner).await? {
                projected = m1::scene_garden(&garden)?;
                if !catalog.rows("HomeItem", "home_item").is_empty() {
                    projected.furniture_current_point_num =
                        lh_application::layout::layout_points(catalog, &garden.furniture)?;
                }
                seats = saved_seats;
                if owner == ctx.player {
                    for (id, item) in held {
                        projected.player_handing_furniture_info_map.insert(
                            id,
                            pb::SceneGardenOtherPlayerData {
                                player_id: owner.0,
                                furniture_info: Some(pb::FurnitureDetailsInfo {
                                    furniture_id: id,
                                    furniture_item_id: item,
                                    ..Default::default()
                                }),
                            },
                        );
                    }
                }
            }
            data.scene_garden_data = Some(projected);
            data.room_decor_list = ctx
                .store
                .room_decor(owner)
                .await?
                .into_iter()
                .map(|(decor_id, pos_id, item_id)| pb::RoomDecorData {
                    decor_id,
                    pos_id,
                    item_id,
                })
                .collect();
            if !seats.is_empty() {
                let other;
                let other_schemes;
                let (owner_data, owner_schemes) = if owner == snapshot.player.id {
                    (snapshot, schemes)
                } else {
                    other = ctx.store.snapshot(owner).await?;
                    other_schemes = ctx.store.fashion_dye_schemes(owner).await?;
                    (&other, &other_schemes)
                };
                for (character, seat) in seats {
                    if let Some(character) = owner_data
                        .characters
                        .iter()
                        .find(|entry| entry.character_id == character)
                    {
                        data.placed_characters.push(m1::placed_character(
                            character,
                            seat,
                            owner_schemes,
                        ));
                    }
                }
            }
        }
        if room.is_registry_home() {
            let plaza_overlay = room
                .is_public_home()
                .then(|| self.hub.plaza_snapshot(room))
                .flatten();
            let (garden_data, preset_decor) =
                ctx.mode
                    .world9999_channels
                    .project_channel(room, catalog, plaza_overlay);
            data.scene_garden_data = garden_data;
            data.room_decor_list = preset_decor;
        }
        data.m_p_beacons = self.hub.beacons(room);
        let mut seen = BTreeSet::from([ctx.player]);
        for peer in self.directory.peers(ctx.connection, room).await? {
            if self.hub.in_dungeon(peer.player.0) || !seen.insert(peer.player) {
                continue;
            }
            if let Some(avatar) = peer.avatar {
                data.players.push(avatar);
            }
            if let Some(seat) = peer.seat {
                data.chair_info_list.push(pb::ChairInfo {
                    chair_id: seat.furniture_id,
                    seat_id: seat.seat_id,
                    player_id: peer.player.0,
                });
            }
        }
        let roster = snapshot
            .characters
            .iter()
            .map(|entry| entry.character_id)
            .collect();
        let lead = snapshot
            .active_team
            .as_ref()
            .and_then(|team| team.character_ids.first().copied());
        let member = Member {
            room,
            player: ctx.player,
            avatar,
            seat: None,
        };
        Ok((
            Presence {
                member,
                roster,
                lead,
                pending: None,
                last_write: Instant::now() - SAVE_INTERVAL,
                last_record_packet: ctx.packet,
                in_dungeon: false,
                entered_at_secs: now_secs,
            },
            data,
        ))
    }

    async fn project_exploration(
        &self,
        ctx: &WorldContext<'_>,
        data: &mut pb::SceneData,
    ) -> Result<()> {
        let catalog = ctx.mode.catalog()?;
        let scene_id = data.scene_id;
        let snap = ctx.store.load_unified_exploration(ctx.player).await?;
        let item_scope = catalog.scene_visible_collection_items(scene_id);
        if !item_scope.is_empty() {
            let mut types = BTreeMap::<u32, BTreeMap<u32, pb::PbCollectionRewardData>>::new();
            for (&item_id, &rewarded) in &snap.collected_items {
                if let Some(&kind) = item_scope.get(&item_id) {
                    types.entry(kind).or_default().insert(
                        item_id,
                        pb::PbCollectionRewardData {
                            item_id,
                            status: if rewarded || rewarded_on_pickup(catalog, item_id) {
                                pb::RewardStatus::Reward
                            } else {
                                pb::RewardStatus::NotReward
                            } as i32,
                        },
                    );
                }
            }
            data.collections = types
                .into_iter()
                .map(|(kind, item_map)| {
                    let count = u32::try_from(item_map.len()).unwrap_or(u32::MAX);
                    let (level, exp) = catalog.collection_level_progress(scene_id, kind, count);
                    pb::CollectionData {
                        r#type: kind,
                        item_map,
                        level,
                        exp,
                    }
                })
                .collect();
        }
        data.region_voices = snap
            .voice_regions
            .iter()
            .filter_map(|&(entry_scene, entry_id)| (entry_scene == scene_id).then_some(entry_id))
            .collect();
        let finished_battles: BTreeSet<u32> = snap
            .flags
            .iter()
            .filter_map(|&(battle_id, state, _, _, _)| {
                (state == lh_domain::combat::BATTLE_STATE_FINISH).then_some(battle_id)
            })
            .collect();
        data.flag_ids = catalog.scene_visible_flag_ids(
            scene_id,
            &snap.manual_flags,
            &snap.active_quest_conditions,
            &finished_battles,
        );
        if let Some(placements) = catalog.scene_treasure_boxes(scene_id) {
            let mut seen_indices = BTreeSet::new();
            let placement_map: BTreeMap<_, _> = placements.iter().copied().collect();
            for (index, deadline, pending) in ctx
                .store
                .scene_chest_states(ctx.player, scene_id, ctx.clock.unix_seconds())
                .await?
            {
                if let Some(&box_id) = placement_map.get(&index) {
                    seen_indices.insert(index);
                    let (state, rewards) = if !pending.is_empty() {
                        (
                            pb::TreasureBoxState::Close as i32,
                            pending
                                .iter()
                                .map(|p| pending_item_to_detail(catalog, p))
                                .collect(),
                        )
                    } else {
                        (pb::TreasureBoxState::Open as i32, Vec::new())
                    };
                    data.treasure_boxes.push(pb::TreasureBoxData {
                        index,
                        box_id,
                        r#type: pb::ETreasureBoxType::Normal as i32,
                        state,
                        next_refresh_time: ctx
                            .clock
                            .client_deadline_ms(deadline.saturating_mul(1_000)),
                        rewards,
                    });
                }
            }
            if scene_id == lh_application::newcomer::GUIDE_SCENE_ID
                && lh_application::newcomer::is_new_account(
                    ctx.store.load_onboarding(ctx.player).await?.as_ref(),
                )
            {
                for (index, box_id) in placements {
                    if seen_indices.contains(&index) {
                        continue;
                    }
                    data.treasure_boxes.push(pb::TreasureBoxData {
                        index,
                        box_id,
                        r#type: pb::ETreasureBoxType::Normal as i32,
                        state: pb::TreasureBoxState::Close as i32,
                        next_refresh_time: 0,
                        rewards: Vec::new(),
                    });
                }
            }
        }
        let now_secs = ctx.clock.unix_seconds();
        for (index, deadline, roll, remaining) in ctx
            .store
            .scene_dynamic_chests(ctx.player, scene_id, data.channel_id, now_secs)
            .await?
        {
            let kind = catalog
                .treasure_box_row(roll.box_id)
                .and_then(|row| row["new_treasure_box_type"].as_i64())
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(pb::ETreasureBoxType::Encounter as i32);
            let collected = roll.phase == WorldChestPhase::Collected;
            let rewards = match roll.phase {
                WorldChestPhase::Opened | WorldChestPhase::PartiallyCollected => remaining
                    .iter()
                    .map(|p| pending_item_to_detail(catalog, p))
                    .collect(),
                _ => Vec::new(),
            };
            let effective_deadline =
                if roll.phase == lh_application::handlers::exploration::WorldChestPhase::Staged {
                    deadline.max(now_secs.saturating_add(60))
                } else {
                    roll.disappear_at.unwrap_or(deadline)
                };
            data.treasure_boxes.push(pb::TreasureBoxData {
                index,
                box_id: roll.box_id,
                r#type: kind,
                state: if collected {
                    pb::TreasureBoxState::Open
                } else {
                    pb::TreasureBoxState::Close
                } as i32,
                next_refresh_time: ctx
                    .clock
                    .client_deadline_ms(effective_deadline.saturating_mul(1_000)),
                rewards,
            });
        }
        let schema = catalog.scene_exploration_schema(scene_id);
        let allowed_areas: BTreeSet<u32> = if let Some(s) = &schema {
            s.areas.iter().copied().collect()
        } else {
            catalog
                .row("Area", "area_data", scene_id)
                .and_then(|row| row["area_data_group"].as_array())
                .into_iter()
                .flatten()
                .filter_map(|row| row["area_i_d"].as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect()
        };
        if !allowed_areas.is_empty() || schema.is_some() {
            for &(area_id, area_state, level) in &snap.areas {
                if allowed_areas.contains(&area_id) {
                    data.areas.push(pb::AreaData {
                        area_id,
                        area_state,
                        level: level.max(1),
                        ..Default::default()
                    });
                }
            }
            let allowed_scenics: BTreeSet<u32> = if let Some(s) = &schema {
                s.scenics.iter().copied().collect()
            } else {
                catalog
                    .scene_area_relations(scene_id)
                    .filter_map(|row| {
                        row["scenic_i_d"]
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                    })
                    .collect()
            };
            for &(battle_id, state, mission_type, finish_times, voice_id) in &snap.flags {
                let in_scene_flag = (mission_type == 1 && allowed_scenics.contains(&battle_id))
                    || catalog
                        .flag_ids_for_battle(battle_id)
                        .into_iter()
                        .any(|fid| {
                            catalog
                                .flag_row(fid)
                                .and_then(|r| r.get("scene_i_d"))
                                .and_then(|v| v.as_u64())
                                == Some(u64::from(scene_id))
                        })
                    || catalog
                        .flag_row(battle_id)
                        .and_then(|r| r.get("scene_i_d"))
                        .and_then(|v| v.as_u64())
                        == Some(u64::from(scene_id));
                if in_scene_flag {
                    data.flags.push(pb::FlagBattleData {
                        battle_id,
                        state,
                        r#type: mission_type,
                        finish_times,
                        voice_id,
                    });
                }
            }
            let riddles: BTreeSet<u32> = if let Some(s) = &schema {
                s.riddles.iter().copied().collect()
            } else {
                catalog
                    .scene_area_relations(scene_id)
                    .filter_map(|row| {
                        row["riddle_i_d"]
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                    })
                    .collect()
            };
            let challenges: Option<BTreeSet<u32>> = schema
                .as_ref()
                .map(|s| s.challenges.iter().copied().collect());
            for (kind, id, state, use_time, star, is_win) in &snap.riddles_and_challenges {
                if kind == "riddle" && riddles.contains(id) {
                    data.riddles.push(pb::RiddleData {
                        riddle_id: *id,
                        is_win: *is_win,
                        state: *state,
                    });
                } else if kind == "challenge"
                    && challenges.as_ref().map_or_else(
                        || {
                            catalog
                                .challenge_row(*id)
                                .and_then(|row| row["scene_i_d"].as_u64())
                                == Some(u64::from(scene_id))
                        },
                        |set| set.contains(id),
                    )
                {
                    data.challenges.push(pb::ChallengeData {
                        challenge_id: *id,
                        use_time: *use_time,
                        state: *state,
                        star: *star,
                    });
                }
            }
        }
        data.dungeons = ctx
            .store
            .load_all_dungeons(ctx.player)
            .await?
            .iter()
            .map(dungeon_wire)
            .collect();
        Ok(())
    }
}

fn report_dice(
    ctx: &WorldContext<'_>,
    world: &World,
    presence: &Presence,
    req: &pb::ThrowDiceReq,
) -> Result<()> {
    let Some(at) = req.position.as_ref().map(vector_meters) else {
        return Ok(());
    };
    let radius = ctx.mode.catalog()?.global_config_u32("DiceDetectionRadius");
    let avatar = presence.member.avatar.as_ref();
    let throw = super::dice::Throw {
        player: presence.member.player,
        name: avatar.map_or_else(String::new, |avatar| avatar.player_name.clone()),
        dice_id: req.dice_id,
        pips: req.pips.min(6),
    };
    world.dice.report(
        &world.events,
        presence.member.room,
        at,
        radius.unwrap_or(10).into(),
        throw,
    );
    Ok(())
}

fn vector_meters(v: &pb::Vector3) -> [f64; 3] {
    let scale = 10_f64.powi(v.decimal_places.min(9) as i32);
    [
        f64::from(v.x) / scale,
        f64::from(v.y) / scale,
        f64::from(v.z) / scale,
    ]
}

fn apply_pose(avatar: Option<&mut pb::ScenePlayer>, pose: ScenePose) {
    if let Some(lead) = avatar
        .and_then(|avatar| avatar.team.as_mut())
        .and_then(|team| team.char1.as_mut())
    {
        if let Some(position) = pose.position() {
            lead.pos = Some(vector(position));
        }
        if let Some(yaw) = pose.yaw() {
            lead.rot = Some(vector([0., yaw, 0.]));
        }
    }
}

fn vector([x, y, z]: [f64; 3]) -> pb::Vector3 {
    // Retain compact hundredths precision matching native 1.1.12.0 coordinates,
    // while stepping down only if needed for extreme values.
    let values = [x, y, z];
    let mut decimals = 2;
    let mut factor = 100.;
    while decimals > 0
        && values
            .iter()
            .any(|value| (value * factor).abs() > f64::from(i32::MAX))
    {
        decimals -= 1;
        factor /= 10.;
    }
    pb::Vector3 {
        x: (x * factor).round() as i32,
        y: (y * factor).round() as i32,
        z: (z * factor).round() as i32,
        decimal_places: decimals,
    }
}

pub(super) struct WorldContext<'a> {
    pub store: &'a SqliteStore,
    pub mode: &'a Mode,
    pub clock: &'a dyn Clock,
    pub player: PlayerId,
    pub connection: u64,
    pub packet: u32,
}

impl WorldContext<'_> {
    pub(super) fn saved_room(
        player: &lh_application::state::Player,
        catalog: &lh_catalog::Catalog,
    ) -> Result<SceneRoom> {
        let (channel_id, channel_label) = m1::channel(player, catalog)?;
        Ok(SceneRoom {
            scene_id: player.scene,
            channel_id,
            channel_label,
            garden_owner: (player.scene == GardenChannel::SCENE.0
                && channel_id >= GardenChannel::GARDEN_MIN)
                .then_some(player.id),
        })
    }

    /// Puts a login on the plaza. The original server chose a public channel with free places;
    /// here the first one always has them.
    pub(super) fn start_at_plaza(player: &mut lh_application::state::Player) {
        player.scene = GardenChannel::SCENE.0;
        player.channel_id = GardenChannel::PUBLIC_MIN;
        player.channel_label = GardenChannel::PUBLIC_MIN;
    }

    async fn garden_access(
        &self,
        label: PlayerLabel,
        present_password: bool,
    ) -> Result<Result<SceneRoom, StatusCode>> {
        if GardenChannel::new(label).is_err() {
            return Ok(Err(StatusCode::CfgNotFound));
        }
        let Some(access) = self.store.garden_access(label).await? else {
            return Ok(Err(StatusCode::PlayerNotFound));
        };
        if access.owner != self.player && (!access.is_open || !access.password_hash.is_empty()) {
            return Ok(Err(if present_password {
                StatusCode::SceneChannelWrongPassword
            } else {
                StatusCode::SceneChannelNeedPassword
            }));
        }
        Ok(Ok(SceneRoom {
            scene_id: GardenChannel::SCENE.0,
            channel_id: label.0,
            channel_label: label.0,
            garden_owner: Some(access.owner),
        }))
    }

    async fn target(
        &self,
        request: &pb::ChangeSceneChannelReq,
    ) -> Result<Result<SceneRoom, StatusCode>> {
        let catalog = self.mode.catalog()?;
        if catalog.row("Scene", "scene", request.scene_id).is_none() {
            return Ok(Err(StatusCode::CfgNotFound));
        }
        if request.scene_id == GardenChannel::SCENE.0 {
            let line = request.channel_label;
            match GardenChannel::classify_channel(line) {
                World9999ChannelBand::Public => {
                    if request.target_player_label != 0 || !request.password.is_empty() {
                        return Ok(Err(StatusCode::SceneChannelNotExist));
                    }
                    return Ok(Ok(SceneRoom {
                        scene_id: request.scene_id,
                        channel_id: line,
                        channel_label: line,
                        garden_owner: None,
                    }));
                }
                World9999ChannelBand::Reserved => {
                    return Ok(Err(StatusCode::SceneChannelNotExist));
                }
                World9999ChannelBand::Garden if request.target_player_label == 0 => {
                    if self.mode.world9999_channels.showcase_preset(line).is_some() {
                        if !request.password.is_empty() {
                            return Ok(Err(StatusCode::SceneChannelNotExist));
                        }
                        return Ok(Ok(SceneRoom {
                            scene_id: request.scene_id,
                            channel_id: line,
                            channel_label: line,
                            garden_owner: None,
                        }));
                    }
                    return self
                        .garden_access(PlayerLabel(line), !request.password.is_empty())
                        .await;
                }
                World9999ChannelBand::Invalid if line != 0 => {
                    return Ok(Err(StatusCode::SceneChannelNotExist));
                }
                _ => {}
            }
            let label = if request.target_player_label == 0 {
                self.store.player(self.player).await?.label
            } else {
                PlayerLabel(request.target_player_label)
            };
            if line != 0 && line != label.0 {
                return Ok(Err(StatusCode::SceneChannelNotExist));
            }
            if request.target_player_label != 0
                && self
                    .mode
                    .world9999_channels
                    .showcase_preset(request.target_player_label)
                    .is_some()
            {
                if !request.password.is_empty() {
                    return Ok(Err(StatusCode::SceneChannelNotExist));
                }
                return Ok(Ok(SceneRoom {
                    scene_id: request.scene_id,
                    channel_id: request.target_player_label,
                    channel_label: request.target_player_label,
                    garden_owner: None,
                }));
            }
            self.garden_access(label, !request.password.is_empty())
                .await
        } else if catalog.is_public_scene(request.scene_id) {
            if (request.target_player_label != 0
                && request.target_player_label != self.store.player(self.player).await?.label.0)
                || (request.channel_label != 0 && request.channel_label != request.scene_id)
            {
                return Ok(Err(StatusCode::SceneChannelNotExist));
            }
            Ok(Ok(SceneRoom {
                scene_id: request.scene_id,
                channel_id: request.scene_id,
                channel_label: request.scene_id,
                garden_owner: None,
            }))
        } else {
            Ok(Err(StatusCode::SceneNotUnlock))
        }
    }

    async fn teleport(
        &self,
        world: &World,
        other: PlayerId,
    ) -> Result<Result<SceneRoom, StatusCode>> {
        let Some(room) = world.directory.location(other).await? else {
            return Ok(Err(StatusCode::PlayerNotFound));
        };
        if self
            .mode
            .catalog()?
            .row("Scene", "scene", room.scene_id)
            .is_none()
        {
            return Ok(Err(StatusCode::CfgNotFound));
        }
        if let Some(owner) = room.garden_owner {
            let access = self
                .garden_access(PlayerLabel(room.channel_label), false)
                .await?;
            return Ok(match access {
                Ok(target) if target.garden_owner == Some(owner) => Ok(target),
                _ => Err(StatusCode::CantJoinPlayerCurrentSceneChannel),
            });
        }
        if !room.is_registry_home() && !self.mode.catalog()?.is_public_scene(room.scene_id) {
            return Ok(Err(StatusCode::SceneNotUnlock));
        }
        if self
            .mode
            .catalog()?
            .rows("TeleportKey", "teleport_key")
            .is_empty()
        {
            return Ok(Err(StatusCode::CfgNotFound));
        }
        Ok(Ok(room))
    }
}

pub(super) async fn install(
    world: &World,
    store: &SqliteStore,
    conn: u64,
    current: &mut Option<Presence>,
    next: Presence,
) -> Result<()> {
    if let Some(old) = current {
        world.entity(conn, &old.member, pb::SceneActionType::Leave);
        if old.member.room != next.member.room {
            if let Some(seat) = old.member.seat {
                world.push(
                    conn,
                    old.member.room,
                    cmd::SCENE_SIT_CHAIR_RSP,
                    &pb::SceneSitChairRsp {
                        status: OK,
                        player_id: old.member.player.0,
                        chair_id: seat.furniture_id,
                        seat_id: seat.seat_id,
                        is_sit: false,
                    },
                );
            }
            let removed = store
                .remove_player_campfires_in_room(
                    old.member.player,
                    old.member.room.scene_id,
                    old.member.room.channel_id,
                )
                .await?;
            if !removed.is_empty() {
                world.push(
                    conn,
                    old.member.room,
                    cmd::REMOVE_CAMP_FIRE_NOTICE,
                    &pb::RemoveCampFireNotice {
                        status: OK,
                        camp_fire_id: removed,
                    },
                );
            }
        }
    }
    world.directory.enter(conn, next.member.clone()).await?;
    world.hub.enter(conn, &next.member, next.in_dungeon);
    if !next.in_dungeon {
        world.entity(conn, &next.member, pb::SceneActionType::Enter);
    }
    *current = Some(next);
    Ok(())
}

pub(super) async fn project_active_dungeon(
    ctx: &WorldContext<'_>,
    presence: &mut Presence,
    scene: &mut pb::SceneData,
    snapshot: &lh_application::state::Snapshot,
    inventory: &lh_application::state::Inventory,
    schemes: &lh_application::state::FashionDyeSchemes,
) -> Result<bool> {
    let Some(active) = ctx.store.active_dungeon_state(ctx.player).await? else {
        return Ok(false);
    };
    let catalog = ctx.mode.catalog()?;
    let mut team = active.team_wire(catalog);
    m1::enrich_dungeon_team(&mut team, snapshot, inventory, schemes);
    let mut players = Vec::new();
    if let Some(mut actor) = presence.member.avatar.clone() {
        actor.team = Some(team);
        players.push(actor);
    }
    *scene = pb::SceneData {
        scene_id: catalog
            .dungeon_row(active.dungeon_id)
            .and_then(|r| r["scene_i_d"].as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(scene.scene_id),
        channel_id: scene.channel_id,
        channel_label: scene.channel_label,
        players,
        ..Default::default()
    };
    presence.enter_dungeon();
    Ok(true)
}

pub(super) fn check_and_log_scene_notice(
    notice: &mut pb::SceneDataNotice,
    registry: &super::world9999_channels::World9999ChannelRegistry,
) {
    let mut encoded_bytes = notice.encoded_len();
    if encoded_bytes >= lh_net::BODY_CAP
        && let Some(scene) = notice.data.as_mut()
    {
        tracing::warn!(
            scene_id = scene.scene_id,
            channel_id = scene.channel_id,
            channel_label = scene.channel_label,
            encoded_bytes,
            "1016 SceneDataNotice exceeded BODY_CAP; trimming furniture to stay under cap"
        );
        while notice.encoded_len() >= lh_net::BODY_CAP {
            let Some(scene_mut) = notice.data.as_mut() else {
                break;
            };
            let Some(garden_mut) = scene_mut.scene_garden_data.as_mut() else {
                break;
            };
            let Some(&last_key) = garden_mut.garden_furniture_info_map.keys().next_back() else {
                break;
            };
            garden_mut.garden_furniture_info_map.remove(&last_key);
        }
        encoded_bytes = notice.encoded_len();
    }
    if let Some(scene) = notice.data.as_ref()
        && scene.scene_id == GardenChannel::SCENE.0
    {
        let preset = (scene.channel_label != 0)
            .then(|| registry.preset(scene.channel_label))
            .flatten();
        let furniture_count = scene.scene_garden_data.as_ref().map_or(0, |g| {
            g.garden_furniture_info_map.len() + g.other_player_furniture_info_map.len()
        });
        tracing::info!(
            channel_id = scene.channel_id,
            channel_label = scene.channel_label,
            preset_id = preset.map_or("personal_or_unlisted", |p| p.seed_id.as_str()),
            scene_clusters = preset.map_or("none", |p| p.scene_clusters),
            furniture_count,
            room_decor_count = scene.room_decor_list.len(),
            encoded_bytes,
            "world9999 scene enter/switch"
        );
    }
}

pub(super) fn scene_frames(
    reply: &mut Replies<'_>,
    scene: pb::SceneData,
    registry: &super::world9999_channels::World9999ChannelRegistry,
) -> Vec<Frame> {
    let sync = m1::initial_scene_sync(&scene);
    let mut notice = pb::SceneDataNotice {
        status: OK,
        data: Some(scene),
    };
    check_and_log_scene_notice(&mut notice, registry);
    let mut frames = vec![reply.message(cmd::SCENE_DATA_NOTICE, OK, &notice, false)];
    if let Some(sync) = sync {
        frames.push(reply.message(cmd::SERVER_SCENE_SYNC_DATA_NOTICE, OK, &sync, false));
    }
    frames
}

pub(super) fn append_scene_frames_with_weather(
    reply: &mut Replies<'_>,
    scene: pb::SceneData,
    registry: &super::world9999_channels::World9999ChannelRegistry,
    out: &mut Vec<Frame>,
) {
    let scene_id = scene.scene_id;
    let weather_type = scene.weather_type;
    out.extend(scene_frames(reply, scene, registry));
    if scene_id == GardenChannel::SCENE.0 {
        let mut push_reply = Replies {
            packet: 0,
            seq: reply.seq,
        };
        out.push(push_reply.message(
            cmd::SCENE_WEATHER_CHANGE_NOTICE,
            OK,
            &pb::SceneWeatherChangeNotice {
                status: OK,
                weather_type,
            },
            false,
        ));
    }
}

pub(super) async fn reenter_saved_scene(
    world: &World,
    ctx: &WorldContext<'_>,
    current: &mut Option<Presence>,
    reply: &mut Replies<'_>,
    point: Option<lh_application::handlers::combat_and_dungeon::DungeonReturnPoint>,
) -> Result<Vec<Frame>> {
    if let Some(old) = current.as_mut() {
        old.pending = None;
        old.in_dungeon = false;
    }
    let snapshot = ctx.store.snapshot(ctx.player).await?;
    let catalog = ctx.mode.catalog()?;
    let room = point
        .map(|point| point.room())
        .map_or_else(|| WorldContext::saved_room(&snapshot.player, catalog), Ok)?;
    let pose = point.map_or_else(ScenePose::default, |point| point.pose());
    let (mut scene_data, notices) = join(ctx, world, current, room, pose).await?;
    if let Some(character) = point.and_then(|point| point.active_character) {
        if let Some(person) = current.as_mut() {
            restore_scene_lead(person.member.avatar.as_mut(), character, pose);
            person.lead = Some(character);
        }
        restore_scene_lead(scene_data.players.first_mut(), character, pose);
    }
    let mut frames = vec![reply.message(
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        OK,
        &pb::ChangeSceneChannelRsp {
            status: OK,
            scene_id: room.scene_id,
            channel_id: room.channel_id,
            channel_label: room.channel_label,
            target_player_id: room.garden_owner.map_or(0, |owner| owner.0),
            ..Default::default()
        },
        false,
    )];
    push_notices(reply, notices, &mut frames);
    append_home_temp_pack_flush(ctx, reply, room, &mut frames).await?;
    append_scene_frames_with_weather(reply, scene_data, &ctx.mode.world9999_channels, &mut frames);
    Ok(frames)
}

fn push_notices(reply: &mut Replies<'_>, notices: Vec<OutboundCommand>, frames: &mut Vec<Frame>) {
    for notice in notices {
        frames.push(reply.encoded(notice.msg_id, notice.status, notice.payload));
    }
}

async fn append_home_temp_pack_flush(
    ctx: &WorldContext<'_>,
    reply: &mut Replies<'_>,
    room: SceneRoom,
    frames: &mut Vec<Frame>,
) -> Result<()> {
    if room.scene_id != GardenChannel::SCENE.0 {
        return Ok(());
    }
    let grant = lh_application::handlers::economy_and_inventory::flush_temp_pack_to_inventory(
        ctx.store,
        ctx.mode.catalog()?,
        ctx.player,
    )
    .await?;
    if grant.pack_items.is_empty() && !grant.clear_temp_pack {
        return Ok(());
    }
    let mut out = lh_application::ports::HandlerOutput::reply(
        lh_application::ports::OutboundCommand::message(
            cmd::PACK_NOTICE,
            OK,
            &pb::PackNotice::default(),
        ),
    );
    lh_application::handlers::item_ops::push_grant_notices(&mut out, &grant);
    push_notices(reply, out.notices, frames);
    Ok(())
}

async fn append_scene_transition_effects(
    ctx: &WorldContext<'_>,
    reply: &mut Replies<'_>,
    key: &str,
    prev_room: Option<SceneRoom>,
    room: SceneRoom,
    frames: &mut Vec<Frame>,
) -> Result<()> {
    let catalog = ctx.mode.catalog()?;
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        OK,
        &pb::ChangeSceneChannelRsp::default(),
    ));
    if prev_room.map(|prev| prev.scene_id) == Some(lh_application::newcomer::GUIDE_SCENE_ID)
        && room.scene_id == GardenChannel::SCENE.0
    {
        let mut tx = ctx.store.begin().await?;
        let transition = lh_application::onboarding::apply_open_space_transition_tx(
            &mut tx, catalog, ctx.player, 9,
        )
        .await?;
        tx.commit().await?;
        if let Some(open) = transition {
            lh_application::handlers::item_ops::push_grant_notices(&mut out, &open.grant);
            if let Some(quest) = open.quest {
                out.push_notice(
                    cmd::QUEST_NOTICE,
                    pb::QuestNotice {
                        status: OK,
                        quests: vec![quest],
                        ..Default::default()
                    }
                    .encode_to_vec(),
                );
            }
            if !open.flags.is_empty() {
                out.push_notice(
                    cmd::FLAG_UNLOCK_ADD_NOTICE,
                    pb::FlagUnlockAddNotice {
                        status: OK,
                        flag_ids: open.flags,
                    }
                    .encode_to_vec(),
                );
            }
        }
    }
    let cmd_ctx = CommandContext {
        player: ctx.player,
        room,
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::resolve(ctx.player, Some(room)),
        request_key: key,
        dungeon_return: None,
        catalog,
        clock: ctx.clock,
        store: ctx.store,
    };
    let action_key = format!("scene_enter:{key}:{}", room.scene_id);
    let mut events = vec![lh_domain::progress_fact::ProgressEvent::SceneEntered {
        scene_id: room.scene_id,
    }];
    if prev_room.is_some_and(|prev| {
        prev.scene_id == room.scene_id
            && (prev.channel_id, prev.channel_label) != (room.channel_id, room.channel_label)
    }) {
        events.push(lh_domain::progress_fact::ProgressEvent::ChannelSwitched);
    }
    let mut tx = ctx.store.begin().await?;
    let delta =
        lh_application::progress_engine::consume(&mut tx, &cmd_ctx, &action_key, events).await?;
    tx.commit().await?;
    lh_application::progress_engine::publish(&mut out, delta);
    push_notices(reply, out.notices, frames);
    Ok(())
}

fn restore_scene_lead(avatar: Option<&mut pb::ScenePlayer>, lead: u32, pose: ScenePose) {
    let Some(avatar) = avatar else {
        return;
    };
    if let Some(team) = avatar.team.as_mut() {
        if team.char2.as_ref().is_some_and(|c| c.char_id == lead) {
            std::mem::swap(&mut team.char1, &mut team.char2);
        } else if team.char3.as_ref().is_some_and(|c| c.char_id == lead) {
            std::mem::swap(&mut team.char1, &mut team.char3);
        }
    }
    apply_pose(Some(avatar), pose);
}

/// See `exploration::pay_unclaimed_documents`. The rewards stay claimable if this
/// fails, so a failure must not keep the player out of the scene.
pub(super) async fn pay_unclaimed_documents(
    ctx: &WorldContext<'_>,
    room: SceneRoom,
) -> Result<Option<HandlerOutput>> {
    let paid = lh_application::handlers::exploration::pay_unclaimed_documents(&CommandContext {
        player: ctx.player,
        room,
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::resolve(ctx.player, Some(room)),
        request_key: "",
        dungeon_return: None,
        catalog: ctx.mode.catalog()?,
        clock: ctx.clock,
        store: ctx.store,
    })
    .await;
    Ok(paid
        .inspect_err(|error| tracing::warn!(%error, "unclaimed reading rewards were not paid"))
        .ok())
}

async fn join(
    ctx: &WorldContext<'_>,
    world: &World,
    current: &mut Option<Presence>,
    room: SceneRoom,
    requested: ScenePose,
) -> Result<(pb::SceneData, Vec<OutboundCommand>)> {
    let prev_scene_id = current.as_ref().map(|p| p.member.room.scene_id);
    if let Some(old) = current.as_mut() {
        old.flush(ctx.store).await?;
    }
    let paid = pay_unclaimed_documents(ctx, room).await?;
    let notices = paid.map(|out| out.notices).unwrap_or_default();
    let snapshot = ctx.store.snapshot(ctx.player).await?;
    let catalog = ctx.mode.catalog()?;
    let saved_pose = ctx.store.scene_pose(ctx.player, room.scene_id).await?;
    let spawn = if room.garden_owner.is_none() {
        catalog
            .public_scene_spawn(room.scene_id)
            .and_then(|(position, yaw)| ScenePose::new(Some(position), Some(yaw)))
            .unwrap_or_default()
    } else if prev_scene_id == Some(lh_application::newcomer::GUIDE_SCENE_ID)
        && room.scene_id == GardenChannel::SCENE.0
        && saved_pose.position().is_none()
    {
        catalog
            .public_scene_spawn(GardenChannel::SCENE.0)
            .and_then(|(position, yaw)| ScenePose::new(Some(position), Some(yaw)))
            .unwrap_or_default()
    } else {
        ScenePose::default()
    };
    let pose = if room.is_registry_home() {
        spawn.merge(requested)
    } else {
        spawn.merge(saved_pose).merge(requested)
    };
    let schemes = ctx.store.fashion_dye_schemes(ctx.player).await?;
    let (presence, scene_data) = world.prepare(ctx, room, pose, &snapshot, &schemes).await?;
    scene::enter(ctx.store, ctx.player, room, pose).await?;
    install(world, ctx.store, ctx.connection, current, presence).await?;
    Ok((scene_data, notices))
}

pub(super) async fn dispatch(
    world: &World,
    ctx: &WorldContext<'_>,
    current: &mut Option<Presence>,
    key: &str,
    input: &Frame,
    reply: &mut Replies<'_>,
) -> Result<Option<Vec<Frame>>> {
    let Some(presence) = current.as_mut() else {
        return Ok(None);
    };
    let room = presence.member.room;
    if room.is_public_home()
        && !presence.in_dungeon
        && matches!(
            input.msg_id(),
            cmd::HANDING_FURNITURE_REQ
                | cmd::TAKE_OUT_HANDING_FURNITURE_REQ
                | cmd::PLACE_FURNITURE_REQ
                | cmd::TAKE_OUT_FURNITURE_REQ
        )
        && let Some(frame) = world.hub.plaza(ctx, input, reply).await?
    {
        return Ok(Some(vec![frame]));
    }
    if room.is_showcase_home()
        && !presence.in_dungeon
        && input.msg_id() == cmd::GET_GARDEN_INFO_REQ
        && let Some(preset) = ctx
            .mode
            .world9999_channels
            .showcase_preset(room.channel_label)
    {
        let _: pb::GetGardenInfoReq = input.decode_message()?;
        let catalog = ctx.mode.catalog()?;
        let furniture_num = ctx.mode.world9999_channels.showcase_points(preset, catalog);
        let response = pb::GetGardenInfoRsp {
            status: OK,
            garden_info: Some(pb::GardenBaseInfo {
                furniture_num,
                furniture_limit_num: 200_000,
                is_open: true,
                ..Default::default()
            }),
        };
        return Ok(Some(vec![reply.message(
            cmd::GET_GARDEN_INFO_RSP,
            OK,
            &response,
            false,
        )]));
    }
    // A live seat belongs to the directory, not the saved character-seat table.
    // Never remove/replace an occupied layout under a seated session.
    if room.garden_owner == Some(ctx.player)
        && matches!(
            input.msg_id(),
            cmd::TAKE_OUT_FURNITURE_REQ
                | cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ
                | cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ
        )
    {
        let target = if input.msg_id() == cmd::TAKE_OUT_FURNITURE_REQ {
            Some(
                input
                    .decode_message::<pb::TakeOutFurnitureReq>()?
                    .furniture_id,
            )
        } else {
            None
        };
        let occupied = |s: SceneSeat| target.is_none_or(|id| id == s.furniture_id);
        if presence.member.seat.is_some_and(occupied)
            || world
                .directory
                .peers(ctx.connection, room)
                .await?
                .iter()
                .any(|p| p.seat.is_some_and(occupied))
        {
            let status = StatusCode::ChairSeatTaken as i32;
            let frame = match input.msg_id() {
                cmd::TAKE_OUT_FURNITURE_REQ => reply.message(
                    cmd::TAKE_OUT_FURNITURE_RSP,
                    status,
                    &pb::TakeOutFurnitureRsp {
                        status,
                        furniture_id: target.unwrap_or_default(),
                    },
                    false,
                ),
                cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ => reply.message(
                    cmd::GARDEN_FURNITURE_APPLY_SCHEME_RSP,
                    status,
                    &pb::GardenFurnitureApplySchemeRsp {
                        status,
                        scheme_id: input
                            .decode_message::<pb::GardenFurnitureApplySchemeReq>()?
                            .scheme_id,
                    },
                    false,
                ),
                _ => reply.message(
                    cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
                    status,
                    &pb::GardenFurnitureRemoveAllRsp { status },
                    false,
                ),
            };
            return Ok(Some(vec![frame]));
        }
    }
    if super::dispatch::subsystem(input.msg_id()) == Some(Subsystem::WorldAndScene)
        && <WorldArchive as SubsystemHandler<SqliteStore>>::REQUESTS.contains(&input.msg_id())
    {
        let context = CommandContext {
            dungeon_return: None,
            scene_entered_at: Some(presence.entered_at_secs),
            garden_access: lh_application::layout::GardenAccessContext::resolve(
                ctx.player,
                (!presence.in_dungeon).then_some(room),
            ),
            player: ctx.player,
            room,
            request_key: key,
            catalog: ctx.mode.catalog()?,
            clock: ctx.clock,
            store: ctx.store,
        };
        let command = InboundCommand {
            msg_id: input.msg_id(),
            packet_id: input.head.packet_id,
            cs_seq_id: input.head.seq_id,
            payload: &input.body,
        };
        let out = match WorldArchive.handle(&context, &command).await {
            Ok(result) => {
                if input.msg_id() == cmd::THROW_DICE_REQ && !presence.in_dungeon {
                    report_dice(ctx, world, presence, &input.decode_message()?)?;
                }
                let mut frames = vec![reply.encoded(
                    result.reply.msg_id,
                    result.reply.status,
                    result.reply.payload,
                )];
                for notice in result.notices {
                    let is_room_broadcast = matches!(
                        notice.msg_id,
                        cmd::POP_EMOJI_NOTICE
                            | cmd::SCENE_INTER_ACTION_PLAY_STATUS_NOTICE
                            | cmd::SEND_ACTION_NOTICE
                            | cmd::CLAP_RESULT_NOTICE
                            | cmd::THROW_DICE_NOTICE
                            | cmd::ACTION_STUDY_NOTICE
                            | cmd::PLACE_CAMP_FIRE_NOTICE
                            | cmd::REMOVE_CAMP_FIRE_NOTICE
                    );
                    if !is_room_broadcast {
                        frames.push(reply.encoded(notice.msg_id, notice.status, notice.payload));
                        continue;
                    }
                    let echo_to_caller = matches!(
                        notice.msg_id,
                        cmd::PLACE_CAMP_FIRE_NOTICE | cmd::REMOVE_CAMP_FIRE_NOTICE
                    );
                    if echo_to_caller {
                        frames.push(reply.encoded(
                            notice.msg_id,
                            notice.status,
                            notice.payload.clone(),
                        ));
                    }
                    let _ = world.events.send(SceneEvent {
                        origin: ctx.connection,
                        room,
                        message: notice.msg_id,
                        body: notice.payload,
                        exclude_player: None,
                    });
                }
                frames
            }
            Err(ServiceError::Store(StoreError::InvalidSceneRequest)) => {
                vec![archive_error(reply, input.msg_id(), BAD_REQ)]
            }
            Err(error) => vec![archive_error(
                reply,
                input.msg_id(),
                status(Err::<(), _>(error)),
            )],
        };
        return Ok(Some(out));
    }

    let frames = match input.msg_id() {
        cmd::CHANGE_SCENE_CHANNEL_REQ => {
            let mut request: pb::ChangeSceneChannelReq = input.decode_message()?;
            for vector in request.pos.iter_mut().chain(&mut request.rot) {
                if vector.decimal_places == 0 {
                    // Native channel jumps send hundredths and omit the precision field.
                    vector.decimal_places = 2;
                }
            }
            let prev_room = current.as_ref().map(|p| p.member.room);
            let was_home = prev_room.is_some_and(|prev| prev.scene_id == GardenChannel::SCENE.0);
            let requested = scene::pose(request.pos.as_ref(), request.rot.as_ref());
            let target = match requested {
                Ok(pose) => ctx.target(&request).await?.map(|room| (room, pose)),
                Err(_) => Err(StatusCode::BadReq),
            };
            let mut response = pb::ChangeSceneChannelRsp {
                scene_id: request.scene_id,
                ..Default::default()
            };
            let data = match target {
                Ok((room, pose)) => {
                    let (data, notices) = join(ctx, world, current, room, pose).await?;
                    response.status = OK;
                    response.channel_id = room.channel_id;
                    response.channel_label = room.channel_label;
                    response.target_player_id = room.garden_owner.map_or(0, |owner| owner.0);
                    Some((data, notices))
                }
                Err(error) => {
                    response.status = error as i32;
                    None
                }
            };
            let mut out = vec![reply.message(
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                response.status,
                &response,
                false,
            )];
            if let Some((data, notices)) = data {
                push_notices(reply, notices, &mut out);
                let target_room = SceneRoom {
                    scene_id: data.scene_id,
                    channel_id: data.channel_id,
                    channel_label: data.channel_label,
                    garden_owner: (response.target_player_id != 0)
                        .then_some(PlayerId(response.target_player_id)),
                };
                append_home_temp_pack_flush(ctx, reply, target_room, &mut out).await?;
                append_scene_frames_with_weather(
                    reply,
                    data,
                    &ctx.mode.world9999_channels,
                    &mut out,
                );
                append_scene_transition_effects(ctx, reply, key, prev_room, target_room, &mut out)
                    .await?;
                if ctx.mode.should_push_recommend_channels()
                    && !was_home
                    && target_room.scene_id == GardenChannel::SCENE.0
                    && let Some(rec) = ctx
                        .mode
                        .world9999_channels
                        .recommend_channels_if_non_empty()
                {
                    let mut push_reply = Replies {
                        packet: 0,
                        seq: reply.seq,
                    };
                    out.push(push_reply.message(cmd::GM_RECOMMEND_CHANNEL_NOTICE, OK, &rec, false));
                }
            }
            out
        }
        cmd::TRANSMIT_SCENE_REQ | cmd::SCENE_TRANSMIT_REQ => {
            let friend = input.msg_id() == cmd::TRANSMIT_SCENE_REQ;
            let target = PlayerId(if friend {
                input.decode_message::<pb::TransmitSceneReq>()?.friend_id
            } else {
                input.decode_message::<pb::SceneTransmitReq>()?.player_id
            });
            let prev_room = current.as_ref().map(|p| p.member.room);
            let resolved = ctx.teleport(world, target).await?;
            let (code, data) = match resolved {
                Ok(room) => (
                    OK,
                    Some((
                        room,
                        join(ctx, world, current, room, ScenePose::default()).await?,
                    )),
                ),
                Err(error) => (error as i32, None),
            };
            let scene_id = data.as_ref().map_or(0, |(_, (scene, _))| scene.scene_id);
            let channel_id = data.as_ref().map_or(0, |(_, (scene, _))| scene.channel_id);
            let channel_label = data
                .as_ref()
                .map_or(0, |(_, (scene, _))| scene.channel_label);
            let response = if friend {
                reply.message(
                    cmd::TRANSMIT_SCENE_RSP,
                    code,
                    &pb::TransmitSceneRsp {
                        status: code,
                        scene_id,
                        channel_id,
                    },
                    false,
                )
            } else {
                reply.message(
                    cmd::SCENE_TRANSMIT_RSP,
                    code,
                    &pb::SceneTransmitRsp {
                        status: code,
                        scene_id,
                        channel_id,
                        channel_label,
                    },
                    false,
                )
            };
            let mut out = vec![response];
            if let Some((target_room, (data, notices))) = data {
                push_notices(reply, notices, &mut out);
                append_home_temp_pack_flush(ctx, reply, target_room, &mut out).await?;
                append_scene_frames_with_weather(
                    reply,
                    data,
                    &ctx.mode.world9999_channels,
                    &mut out,
                );
                append_scene_transition_effects(ctx, reply, key, prev_room, target_room, &mut out)
                    .await?;
            }
            out
        }
        cmd::PLAYER_SCENE_RECORD_REQ => {
            let request: pb::PlayerSceneRecordReq = input.decode_message()?;
            let valid = request
                .data
                .filter(|_| {
                    input.head.seq_id == 0 && input.head.packet_id > presence.last_record_packet
                })
                .and_then(|data| {
                    scene::recording(room, data, &presence.roster, presence.lead).ok()
                });
            let mut code = BAD_REQ;
            if let Some(record) = valid {
                let notice = pb::PlayerSceneSyncDataNotice {
                    status: OK,
                    data: vec![pb::SceneSyncData {
                        player_id: ctx.player.0,
                        data: vec![record.recorder.clone()],
                    }],
                };
                if notice.encoded_len() <= lh_net::BODY_CAP {
                    if presence.in_dungeon {
                        // Dungeon movement must never overwrite the saved return pose.
                        world.hub.dungeon_record(ctx.connection, record.recorder);
                    } else {
                        presence.record(ctx.store, record).await?;
                        world
                            .directory
                            .enter(ctx.connection, presence.member.clone())
                            .await?;
                        world.push(
                            ctx.connection,
                            room,
                            cmd::PLAYER_SCENE_SYNC_DATA_NOTICE,
                            &notice,
                        );
                    }
                    presence.last_record_packet = input.head.packet_id;
                    code = OK;
                }
            }
            vec![reply.message(
                cmd::PLAYER_SCENE_RECORD_RSP,
                code,
                &pb::PlayerSceneRecordRsp { status: code },
                false,
            )]
        }
        cmd::PLAYER_SCENE_SYNC_DATA_NOTICE => {
            anyhow::bail!("1206 is a server-to-client scene notice")
        }
        cmd::SCENE_SIT_CHAIR_REQ => {
            let req: pb::SceneSitChairReq = input.decode_message()?;
            let seat = SceneSeat {
                furniture_id: req.chair_id,
                seat_id: req.seat_id,
            };
            let catalog = ctx.mode.catalog()?;
            let active_theme = catalog
                .active_home_stage_theme(ctx.clock.unix_seconds())
                .and_then(lh_domain::scene::HomeStageTheme::from_asset_path);
            let validation = if req.is_sit {
                let mut extra_placed = std::collections::BTreeMap::new();
                if room.is_registry_home() {
                    if let Some(preset) = ctx.mode.world9999_channels.preset(room.channel_label) {
                        for item in &preset.furniture {
                            extra_placed.insert(item.instance_id, item.item_id);
                        }
                    }
                    if room.is_public_home() {
                        extra_placed.extend(world.hub.plaza_chairs(room));
                    }
                }
                scene::validate_seat(
                    ctx.store,
                    catalog,
                    ctx.player,
                    room,
                    seat,
                    scene::SeatValidationContext {
                        require_furniture: false,
                        active_theme,
                        extra_placed: &extra_placed,
                    },
                )
                .await
            } else if req.chair_id == 0 || req.seat_id < 0 || req.seat_id >= 16 {
                Err(StoreError::InvalidSceneRequest)
            } else {
                Ok(())
            };
            let code = match validation {
                Err(error) => {
                    tracing::warn!(
                        player_id = ctx.player.0,
                        scene_id = room.scene_id,
                        channel_id = room.channel_id,
                        chair_id = req.chair_id,
                        seat_id = req.seat_id,
                        ?active_theme,
                        reason = %error,
                        "1801 sit chair validation rejected"
                    );
                    status(Err::<(), _>(error.into()))
                }
                Ok(()) => {
                    let occupied = if let Some(owner) = room.garden_owner {
                        ctx.store
                            .character_seats(owner)
                            .await?
                            .iter()
                            .any(|(_, placed)| *placed == seat)
                    } else {
                        false
                    };
                    if req.is_sit && occupied {
                        StatusCode::ChairSeatTaken as i32
                    } else {
                        match world
                            .directory
                            .sit(ctx.connection, seat, req.is_sit)
                            .await?
                        {
                            SeatResult::Taken => StatusCode::ChairSeatTaken as i32,
                            SeatResult::OtherSeat => StatusCode::PlayerSitOtherChair as i32,
                            SeatResult::Lost => StatusCode::PlayerNotInChannel as i32,
                            SeatResult::Applied => OK,
                        }
                    }
                }
            };
            tracing::info!(
                scene = room.scene_id,
                channel = room.channel_id,
                chair = req.chair_id,
                seat = req.seat_id,
                sit = req.is_sit,
                status = code,
                "1801 seat result"
            );
            let rsp = pb::SceneSitChairRsp {
                status: code,
                player_id: ctx.player.0,
                chair_id: req.chair_id,
                seat_id: req.seat_id,
                is_sit: req.is_sit,
            };
            if code == OK {
                presence.member.seat = req.is_sit.then_some(seat);
                world.push(ctx.connection, room, cmd::SCENE_SIT_CHAIR_RSP, &rsp);
            }
            vec![reply.message(cmd::SCENE_SIT_CHAIR_RSP, code, &rsp, false)]
        }
        cmd::GARDEN_PLACE_CHARACTER_REQ => {
            let req: pb::GardenPlaceCharacterReq = input.decode_message()?;
            let seat = SceneSeat {
                furniture_id: req.furniture_id,
                seat_id: req.seat_id,
            };
            let catalog = ctx.mode.catalog()?;
            let active_theme = catalog
                .active_home_stage_theme(ctx.clock.unix_seconds())
                .and_then(lh_domain::scene::HomeStageTheme::from_asset_path);
            let validate = if presence.in_dungeon
                || lh_application::layout::GardenAccessContext::resolve(ctx.player, Some(room))
                    .write_owner()
                    .is_err()
            {
                Err(StoreError::InvalidSceneRequest)
            } else if req.is_remove {
                Ok(())
            } else {
                let no_extra = std::collections::BTreeMap::new();
                scene::validate_seat(
                    ctx.store,
                    catalog,
                    ctx.player,
                    room,
                    seat,
                    scene::SeatValidationContext {
                        require_furniture: true,
                        active_theme,
                        extra_placed: &no_extra,
                    },
                )
                .await
            };
            let outcome = match validate {
                Err(error) => {
                    tracing::warn!(
                        player_id = ctx.player.0,
                        scene_id = room.scene_id,
                        channel_id = room.channel_id,
                        chair_id = req.furniture_id,
                        seat_id = req.seat_id,
                        ?active_theme,
                        reason = %error,
                        "2625 garden place character validation rejected"
                    );
                    Err(error.into())
                }
                Ok(()) => {
                    let taken = !req.is_remove
                        && (presence.member.seat == Some(seat)
                            || world
                                .directory
                                .peers(ctx.connection, room)
                                .await?
                                .iter()
                                .any(|peer| peer.seat == Some(seat)));
                    if taken {
                        Err(StoreError::SeatTaken.into())
                    } else {
                        scene::seat_character(
                            ctx.store,
                            ctx.player,
                            req.character_id,
                            seat,
                            req.is_remove,
                            key,
                        )
                        .await
                    }
                }
            };
            let code = status(outcome);
            tracing::info!(
                scene = room.scene_id,
                channel = room.channel_id,
                chair = req.furniture_id,
                seat = req.seat_id,
                character = req.character_id,
                remove = req.is_remove,
                status = code,
                "2625 placement result"
            );
            let mut out = vec![reply.message(
                cmd::GARDEN_PLACE_CHARACTER_RSP,
                code,
                &pb::GardenPlaceCharacterRsp {
                    status: code,
                    character_id: req.character_id,
                    furniture_id: req.furniture_id,
                    seat_id: req.seat_id,
                    is_remove: req.is_remove,
                },
                false,
            )];
            if code == OK {
                let mut notice = pb::GardenPlaceCharacterNotice {
                    status: OK,
                    ..Default::default()
                };
                if req.is_remove {
                    notice.remove_character_id = req.character_id;
                } else {
                    let snapshot = ctx.store.snapshot(ctx.player).await?;
                    let schemes = ctx.store.fashion_dye_schemes(ctx.player).await?;
                    notice.character = snapshot
                        .characters
                        .iter()
                        .find(|character| character.character_id == req.character_id)
                        .map(|character| m1::placed_character(character, seat, &schemes));
                }
                out.push(reply.message(cmd::GARDEN_PLACE_CHARACTER_NOTICE, OK, &notice, false));
                world.push(
                    ctx.connection,
                    room,
                    cmd::GARDEN_PLACE_CHARACTER_NOTICE,
                    &notice,
                );
            }
            out
        }
        _ => return Ok(None),
    };
    Ok(Some(frames))
}

fn archive_error(reply: &mut Replies<'_>, request: MsgId, code: i32) -> Frame {
    if request == cmd::GET_ARCHIVE_INFO_REQ {
        reply.message(
            cmd::GET_ARCHIVE_INFO_RSP,
            code,
            &pb::GetArchiveInfoRsp {
                status: code,
                ..Default::default()
            },
            false,
        )
    } else {
        reply.message(
            cmd::SET_ARCHIVE_INFO_RSP,
            code,
            &pb::SetArchiveInfoRsp {
                status: code,
                ..Default::default()
            },
            false,
        )
    }
}
