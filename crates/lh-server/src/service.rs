mod boot;
mod dice;
mod directory;
mod dispatch;
mod multiplayer;
mod rpc;
mod timeline;
mod world;
mod world9999_channels;

use world9999_channels::World9999ChannelRegistry;

use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use lh_application::{
    ProvisionPlayer, ServiceError,
    ports::{CatalogProvider, Clock, StoreError},
    provision,
};
use lh_catalog::Catalog;
use lh_domain::{DomainError, GardenChannel, Profile};
use lh_net::{FLAG_COMPRESS, Frame, framed, trace_outcome};
use lh_proto::{commands as cmd, pb};
use lh_store_sqlite::SqliteStore;
use lh_types::{MsgId, PlayerId, PlayerLabel, UidTier};
use prost::Message;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::broadcast,
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;
use tracing::instrument::WithSubscriber;

use crate::fixture::{self, OK};
use crate::m1;
use directory::Counters;
use lh_application::{
    handlers::{
        economy_and_inventory::{EconomyReader, shop_grids},
        events_and_activities::{
            build_activity_change_notice_for, build_activity_gift_notice,
            build_activity_quest_notice, build_activity_regular_notice, build_battle_pass_notice,
            build_turntable_data_notice, resolve_active_battle_pass,
        },
        world_and_scene::SceneReader,
    },
    ports::{CommandContext, InboundCommand},
};
use rpc::{active_frames, garden_info};
use world::{Presence, World, WorldContext};

pub const ECHO: MsgId = MsgId(u32::MAX - 1);
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

pub struct VerifiedCatalog(pub Catalog);
impl CatalogProvider for VerifiedCatalog {
    fn forbidden_labels(&self) -> &BTreeSet<PlayerLabel> {
        self.0.forbidden_labels()
    }
}

struct SystemClock;
impl Clock for SystemClock {
    fn unix_millis(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|value| i64::try_from(value.as_millis()).ok())
            .unwrap_or(0)
    }
}

pub struct Harness {
    profiles: BTreeMap<String, Profile>,
    inventory: Vec<pb::PackNotice>,
}

impl Harness {
    pub async fn prepare(
        store: &SqliteStore,
        catalog: &VerifiedCatalog,
        count: u32,
    ) -> Result<Self> {
        let mut profiles = BTreeMap::new();
        let mut rng = fixture::FixtureRandom(fixture::SEED);
        for index in 0..count {
            let sdk_uid = identity(index);
            let player = provision(
                store,
                catalog,
                &mut rng,
                ProvisionPlayer {
                    account_type: 0,
                    sdk_uid: sdk_uid.clone(),
                    player: lh_types::PlayerId(index + 1),
                    name: format!("Synthetic profile {index:03}"),
                    tier: if (1..=9).contains(&index) {
                        UidTier::DevTest
                    } else {
                        UidTier::Standard
                    },
                    world_level: 5.try_into()?,
                    scene: GardenChannel::SCENE,
                    utc: "2026-01-01T00:00:00Z".into(),
                },
            )
            .await?;
            store
                .fixture_garden(
                    player.id(),
                    "Synthetic garden",
                    fixture::FURNITURE_ITEM,
                    20_000,
                    fixture::FURNITURE,
                )
                .await?;
            profiles.insert(sdk_uid, player);
        }
        Ok(Self {
            profiles,
            inventory: fixture::inventory()?,
        })
    }
}

pub fn identity(index: u32) -> String {
    format!("m0-profile-{index:03}")
}

#[derive(Default)]
pub struct Mode {
    pub harness: Option<Harness>,
    pub credential: Option<Credential>,
    pub local_accounts: Vec<Credential>,
    pub min_players_override: Option<u32>,
    pub catalog: Option<VerifiedCatalog>,
    pub default_player: Option<PlayerId>,
    pub default_player_name: Option<String>,
    pub benchmark: bool,
    pub local_gm_status: bool,
    pub push_recommend_channels: bool,
    #[allow(dead_code)]
    pub world_theme: lh_domain::scene::GlobalWorldThemeConfig,
    pub world9999_channels: World9999ChannelRegistry,
    #[cfg(test)]
    pub test_namespace: Option<&'static str>,
    #[cfg(test)]
    pub started_requests: Option<tokio::sync::mpsc::UnboundedSender<MsgId>>,
    #[cfg(test)]
    pub host_clock: Option<std::sync::Arc<dyn Clock + Send>>,
    #[cfg(test)]
    pub fishing_delay_override_ms: Option<u64>,
}

impl Mode {
    fn host_millis(&self) -> i64 {
        #[cfg(test)]
        if let Some(clock) = &self.host_clock {
            return clock.unix_millis();
        }
        SystemClock.unix_millis()
    }

    fn combat_tick(&self) -> lh_types::CombatTick {
        #[cfg(test)]
        if let Some(clock) = &self.host_clock {
            return clock.combat_tick();
        }
        static START: std::sync::OnceLock<(u64, std::time::Instant)> = std::sync::OnceLock::new();
        let (session, start) = START.get_or_init(|| {
            let epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            (
                epoch.as_nanos() as u64 ^ u64::from(std::process::id()),
                std::time::Instant::now(),
            )
        });
        lh_types::CombatTick {
            clock_id: *session,
            millis: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
        }
    }

    fn inherits_saved_login(&self) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|c| c.0.manifest_sha256() == lh_catalog::CN_NOV25_MANIFEST_SHA256)
    }

    pub(super) fn should_push_recommend_channels(&self) -> bool {
        self.push_recommend_channels || self.inherits_saved_login()
    }

    fn catalog(&self) -> Result<&Catalog> {
        Ok(&self.catalog.as_ref().context("missing verified catalog")?.0)
    }
}

pub struct Credential {
    account_type: u32,
    sdk_uid: String,
    digest: [u8; 32],
}

impl Credential {
    pub fn new(account_type: u32, sdk_uid: String, token: &str) -> Result<Self> {
        ensure!(
            !sdk_uid.is_empty() && !token.is_empty(),
            "local credential fields cannot be empty"
        );
        Ok(Self {
            account_type,
            sdk_uid,
            digest: Sha256::digest(token).into(),
        })
    }

    fn matches(&self, request: &pb::VerifyLoginTokenReq) -> bool {
        let presented = Sha256::digest(&request.login_token);
        let difference = self
            .digest
            .iter()
            .zip(presented.iter())
            .fold(0, |acc, (lhs, rhs)| acc | (lhs ^ rhs));
        request.account_type == self.account_type
            && request.sdk_uid == self.sdk_uid
            && difference == 0
    }
}

struct SessionProgress {
    namespace: String,
    session_id: u64,
    kick: CancellationToken,
    stage: Stage,
    request: Option<pb::PacketHead>,
    presence: Option<Presence>,
    counters: Counters,
    offline: bool,
    pending_fishing: Option<(
        tokio::time::Instant,
        lh_application::handlers::life_and_crafting::PreparedFishingCast,
    )>,
    last_home_weather: Option<i32>,
    /// Decided at login: the last visit was too long ago to go back to the last place.
    starts_at_plaza: bool,
}

pub async fn run(
    listener: TcpListener,
    store: &SqliteStore,
    mode: Mode,
    shutdown: CancellationToken,
) -> Result<()> {
    let mut jobs = JoinSet::new();
    let mode = std::sync::Arc::new(mode);
    let (directory, directory_task) = directory::Directory::start();
    let world = World {
        hub: multiplayer::ChannelHub::default(),
        directory,
        events: broadcast::channel(64).0,
        dice: dice::DiceTable::default(),
    };
    let pool = store.shared();
    let serial = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut session_id = 0u64;
    let intake = loop {
        tokio::select! {
            biased;
            () = shutdown.cancelled() => break Ok(()),
            finished = jobs.join_next(), if !jobs.is_empty() => {
                if let Some(Err(error)) = finished { tracing::error!(%error, "session task failed"); }
            }
            accepted = listener.accept(), if jobs.len() < 256 => {
                let (socket, peer) = match accepted {
                    Ok(pair) => pair,
                    Err(error) => {
                        tracing::error!(%error, "listener failed");
                        shutdown.cancel();
                        break Err(error);
                    }
                };
                let mode = mode.clone();
                let pool = pool.shared();
                let shutdown = shutdown.clone();
                session_id += 1;
                let mut progress = SessionProgress {
                    namespace: format!("{}-{serial}-{session_id}", std::process::id()),
                    session_id,
                    kick: CancellationToken::new(),
                    stage: Stage::Connected,
                    request: None,
                    presence: None,
                    counters: Counters::default(),
                    offline: false,
                    pending_fishing: None,
                    last_home_weather: None,
                    starts_at_plaza: false,
                };
                #[cfg(test)]
                if let Some(prefix) = mode.test_namespace {
                    progress.namespace = format!("{prefix}-{session_id}");
                }
                let world = world.clone();
                jobs.spawn(async move {
                    let result=session(socket, &pool, &mode, &mut progress, &world, &shutdown).await;
                    world.hub.leave(progress.session_id);
                    let flushed=if let Some(presence)=progress.presence.as_mut(){presence.flush(&pool).await}else{Ok(())};
                    let reconnect=(!shutdown.is_cancelled() && !progress.offline && flushed.is_ok()
                        && result.as_ref().err().is_none_or(connection_lost))
                        .then(||(progress.counters,progress.namespace.clone()));
                    if let Some(presence)=progress.presence.as_ref() {
                        if let Some(seat) = presence.member.seat {
                            world.push(
                                progress.session_id,
                                presence.member.room,
                                cmd::SCENE_SIT_CHAIR_RSP,
                                &pb::SceneSitChairRsp {
                                    status: OK,
                                    player_id: presence.member.player.0,
                                    chair_id: seat.furniture_id,
                                    seat_id: seat.seat_id,
                                    is_sit: false,
                                },
                            );
                        }
                        if let Ok(removed) = pool
                            .remove_player_campfires_in_room(
                                presence.member.player,
                                presence.member.room.scene_id,
                                presence.member.room.channel_id,
                            )
                            .await
                            && !removed.is_empty()
                        {
                            world.push(
                                progress.session_id,
                                presence.member.room,
                                cmd::REMOVE_CAMP_FIRE_NOTICE,
                                &pb::RemoveCampFireNotice {
                                    status: OK,
                                    camp_fire_id: removed,
                                },
                            );
                        }
                        world.entity(progress.session_id,&presence.member,pb::SceneActionType::Leave);
                    }
                    if let Stage::Active(player) = progress.stage
                        && mode.catalog().is_ok_and(|catalog| {
                            catalog
                                .global_config_u32(lh_application::newcomer::RETURN_LAST_SCENE)
                                .is_some()
                        })
                        && let Err(error) = pool.mark_seen(player, mode.host_millis()).await
                    {
                        tracing::warn!(%error, "the end of the session was not saved");
                    }
                    // Release a waiting login only after all old scene effects are finished.
                    if let Err(error)=world.directory.leave(progress.session_id,reconnect).await{
                        tracing::warn!(%error,"scene directory cleanup failed");
                    }
                    if let Err(error) = result.and(flushed) {
                        tracing::warn!(
                            %peer, %error,
                            stage = progress.stage.label(),
                            msg_id = progress.request.map(|head| head.msg_id),
                            packet_id = progress.request.map(|head| head.packet_id),
                            cs_seq_id = progress.request.map(|head| head.seq_id),
                            "session closed"
                        );
                    }
                }.with_current_subscriber());
            }
        }
    };
    drop(listener);
    while let Some(result) = jobs.join_next().await {
        if let Err(error) = result {
            tracing::error!(%error, "session task failed during shutdown");
        }
    }
    drop(world);
    directory_task.await?;
    intake.map_err(Into::into)
}

fn connection_lost(error: &anyhow::Error) -> bool {
    error.downcast_ref::<std::io::Error>().is_some_and(|error| {
        matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::BrokenPipe
        )
    })
}

async fn authenticate(
    store: &SqliteStore,
    mode: &Mode,
    request: &pb::VerifyLoginTokenReq,
) -> (i32, Option<PlayerId>) {
    use pb::StatusCode::{AccountBanned, AccountUnauth, InvalidToken};
    if let Some(harness) = &mode.harness {
        let player = harness
            .profiles
            .get(&request.sdk_uid)
            .filter(|_| request.login_token == fixture::SESSION_TOKEN)
            .map(Profile::id);
        return (
            if player.is_some() {
                OK
            } else {
                InvalidToken as i32
            },
            player,
        );
    }
    let additional = mode.local_accounts.iter().any(|c| c.matches(request));
    if !additional
        && !mode
            .credential
            .as_ref()
            .is_some_and(|credential| credential.matches(request))
    {
        return (InvalidToken as i32, Option::None);
    }
    match store.account(request.account_type, &request.sdk_uid).await {
        Ok(Some(account)) if account.banned => (AccountBanned as i32, Option::None),
        Ok(Some(account))
            if !additional
                && mode
                    .default_player
                    .is_some_and(|player| player != account.player) =>
        {
            (AccountUnauth as i32, Option::None)
        }
        Ok(Some(account)) => (OK, Some(account.player)),
        Ok(Option::None) => {
            if mode.default_player.is_some() {
                return (AccountUnauth as i32, Option::None);
            }
            let Ok(catalog) = mode.catalog() else {
                return (AccountUnauth as i32, Option::None);
            };
            let pid_raw = match store.next_standard_player_id().await {
                Ok(id) => id,
                Err(error) => return (status(Err::<(), _>(error.into())), Option::None),
            };
            let utc = match store.utc_now().await {
                Ok(utc) => utc,
                Err(error) => return (status(Err::<(), _>(error.into())), Option::None),
            };
            let name = mode
                .default_player_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Explorer_{pid_raw}"));
            let mut rng = lh_application::ports::OsUidRandom;
            match lh_application::onboarding::provision_blank_slot(
                store,
                catalog,
                &mut rng,
                lh_application::onboarding::BlankSlotSpec {
                    account_type: request.account_type,
                    sdk_uid: request.sdk_uid.clone(),
                    player: PlayerId(pid_raw),
                    name,
                    utc,
                },
            )
            .await
            {
                Ok(profile) => (OK, Some(profile.id())),
                Err(error) => (status(Err::<(), _>(error)), Option::None),
            }
        }
        Err(error) => (status(Err::<(), _>(error.into())), Option::None),
    }
}

#[allow(clippy::too_many_arguments)]
async fn resync_after_lag(
    socket: &mut tokio_util::codec::Framed<TcpStream, lh_net::FrameCodec>,
    store: &SqliteStore,
    mode: &Mode,
    world: &World,
    player: PlayerId,
    active_room: lh_domain::scene::SceneRoom,
    session_id: u64,
    seq: &mut u32,
    include_social: bool,
) -> Result<()> {
    let time = timeline::RequestTime::new(mode.host_millis(), mode.inherits_saved_login())
        .with_combat(mode.combat_tick());
    let wctx = WorldContext {
        store,
        mode,
        clock: &time,
        player,
        connection: session_id,
        packet: 0,
    };
    let paid = world::pay_unclaimed_documents(&wctx, active_room).await?;
    let snapshot = store.snapshot(player).await?;
    let extras = store.main_data_extras(player).await?;
    let pose = store.scene_pose(player, active_room.scene_id).await?;
    let (_, scene_data) = world
        .prepare(
            &wctx,
            active_room,
            pose,
            &snapshot,
            &extras.fashion_dye_schemes,
        )
        .await?;
    let mut push_reply = Replies { packet: 0, seq };
    for notice in paid.map(|out| out.notices).unwrap_or_default() {
        send(
            socket,
            push_reply.encoded(notice.msg_id, notice.status, notice.payload),
        )
        .await?;
    }
    for frame in world::scene_frames(&mut push_reply, scene_data, &mode.world9999_channels) {
        send(socket, frame).await?;
    }
    if include_social {
        for frame in world.hub.party_resync_frames(player, &mut push_reply) {
            send(socket, frame).await?;
        }
    }
    Ok(())
}

async fn session(
    socket: TcpStream,
    store: &SqliteStore,
    mode: &Mode,
    progress: &mut SessionProgress,
    world: &World,
    shutdown: &CancellationToken,
) -> Result<()> {
    let mut socket = framed(socket)?;
    let mut peer_events = world.events.subscribe();
    let mut social = world.hub.subscribe();
    let mut benchmark_garden = None;
    let mut weather_tick = tokio::time::interval(Duration::from_secs(1));
    weather_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut idle_deadline = tokio::time::Instant::now() + IDLE_TIMEOUT;
    let mut timeline = timeline::Schedule::default();
    loop {
        progress.request = None;
        let room = progress.presence.as_ref().map(|entry| entry.member.room);
        let in_dungeon = progress.presence.as_ref().is_some_and(|p| p.in_dungeon);
        let on_home_scene =
            room.is_some_and(|r| r.scene_id == GardenChannel::SCENE.0) && !in_dungeon;
        let scene_player = progress.presence.as_ref().map(|entry| entry.member.player);
        let pending = progress
            .presence
            .as_ref()
            .and_then(Presence::flush_deadline);
        let fishing_deadline = progress
            .pending_fishing
            .as_ref()
            .map(|(deadline, _)| *deadline);
        let input = tokio::select! {
            biased;
            () = shutdown.cancelled() => break,
            () = progress.kick.cancelled() => {
                progress.offline = true;
                let mut reply = Replies { packet: 0, seq: &mut progress.counters.sc };
                let _ = send(&mut socket, reply.message(
                    cmd::PLAYER_OFFLINE_RSP, OK,
                    &pb::PlayerOfflineRsp {
                        status: OK,
                        reason: pb::PlayerOfflineReason::AnotherLogin as i32,
                        ..Default::default()
                    }, false,
                )).await;
                break;
            }
            () = tokio::time::sleep_until(idle_deadline) => {
                progress.offline = true;
                tracing::info!(session_id = progress.session_id, "session idle timeout");
                break;
            }
            () = async {if let Some(deadline)=pending{tokio::time::sleep_until(deadline).await;}}, if pending.is_some() => {
                if let Some(presence)=progress.presence.as_mut(){presence.flush(store).await?;}
                continue;
            }
            () = async { if let Some(deadline) = fishing_deadline { tokio::time::sleep_until(deadline).await; } }, if fishing_deadline.is_some() => {
                if let Some((_, cast)) = progress.pending_fishing.take()
                    && let Stage::Active(player) = progress.stage
                    && let Some(room) = progress.presence.as_ref().map(|entry| entry.member.room)
                {
                    let time = timeline::RequestTime::new(mode.host_millis(), mode.inherits_saved_login())
                        .with_combat(mode.combat_tick());
                    let cast_key = cast.request_key.clone();
                    let ctx = CommandContext {
                        dungeon_return: None,
                        scene_entered_at: progress.presence.as_ref().map(|p| p.entered_at_secs),
                        garden_access: lh_application::layout::GardenAccessContext::resolve(
                            player,
                            (!progress.presence.as_ref().is_some_and(|p| p.in_dungeon))
                                .then_some(room),
                        ),
                        store,
                        player,
                        room,
                        request_key: &cast_key,
                        catalog: mode.catalog()?,
                        clock: &time,
                    };
                    match lh_application::handlers::life_and_crafting::complete_fishing_cast(
                        &ctx, cast,
                    )
                    .await
                    {
                        Ok(notices) => {
                            let mut push_reply = Replies {
                                packet: 0,
                                seq: &mut progress.counters.sc,
                            };
                            for notice in notices {
                                send(
                                    &mut socket,
                                    push_reply.encoded(
                                        notice.msg_id,
                                        notice.status,
                                        notice.payload,
                                    ),
                                )
                                .await?;
                            }
                        }
                        Err(error) => {
                            tracing::warn!(%error, "deferred fishing completion failed");
                        }
                    }
                }
                continue;
            }
            _ = weather_tick.tick(), if on_home_scene => {
                let time = timeline::RequestTime::new(mode.host_millis(), mode.inherits_saved_login())
                    .with_combat(mode.combat_tick());
                let weather = lh_domain::world_clock::HostCivilTime::from_unix_millis(
                    time.client_millis(),
                    i64::from(m1::SERVER_TIME_ZONE),
                )
                .current_weather_type();
                if progress.last_home_weather != Some(weather) {
                    progress.last_home_weather = Some(weather);
                    let mut push_reply = Replies {
                        packet: 0,
                        seq: &mut progress.counters.sc,
                    };
                    send(
                        &mut socket,
                        push_reply.message(
                            cmd::SCENE_WEATHER_CHANGE_NOTICE,
                            OK,
                            &pb::SceneWeatherChangeNotice {
                                status: OK,
                                weather_type: weather,
                            },
                            false,
                        ),
                    )
                    .await?;
                }
                continue;
            }
            notice = social.recv(), if room.is_some() => {
                match notice {
                    Ok(n) if n.targets.contains(&progress.session_id)
                        && n.room.is_none_or(|scope| Some(scope)==room && !in_dungeon) => {
                        let mut reply = Replies {packet:0,seq:&mut progress.counters.sc};
                        send(&mut socket,reply.encoded(n.id,OK,n.bytes)).await?;
                    }
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        tracing::warn!(count, session_id = progress.session_id, "social notices lagged; resyncing room and party snapshot");
                        if !in_dungeon
                            && let (Some(player), Some(active_room)) = (scene_player, room)
                        {
                            let _ = resync_after_lag(
                                &mut socket,
                                store,
                                mode,
                                world,
                                player,
                                active_room,
                                progress.session_id,
                                &mut progress.counters.sc,
                                true,
                            )
                            .await;
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Closed) => {}
                }
                continue;
            }
            input = socket.next() => input,
            event = peer_events.recv(), if room.is_some() => {
                match event {
                    Ok(event) if !in_dungeon && event.origin != progress.session_id && Some(event.room) == room
                        && event.exclude_player.is_none_or(|player| Some(player)!=scene_player) => {
                        let mut reply = Replies { packet: 0, seq: &mut progress.counters.sc };
                        send(&mut socket, reply.encoded(event.message,OK,event.body)).await?;
                    }
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        tracing::warn!(count, session_id = progress.session_id, "scene notices lagged; resyncing room snapshot");
                        if !in_dungeon
                            && let (Some(player), Some(active_room)) = (scene_player, room)
                        {
                            let _ = resync_after_lag(
                                &mut socket,
                                store,
                                mode,
                                world,
                                player,
                                active_room,
                                progress.session_id,
                                &mut progress.counters.sc,
                                false,
                            )
                            .await;
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Closed) => {}
                }
                continue;
            }
        };
        let Some(input) = input else { break };
        if shutdown.is_cancelled() {
            break;
        }
        let mut input = input?;
        idle_deadline = tokio::time::Instant::now() + IDLE_TIMEOUT;
        progress.request = Some(input.head);
        #[cfg(test)]
        if let Some(started) = &mode.started_requests {
            let _ = started.send(input.msg_id());
        }
        let request = input.head.packet_id;
        let mut time = timeline::RequestTime::new(mode.host_millis(), mode.inherits_saved_login())
            .with_combat(mode.combat_tick());
        if let Stage::Active(player) = progress.stage
            && mode.harness.is_none()
            && timeline.due(&mut time, input.msg_id())
        {
            let changes = timeline.advance(store, mode, player, &mut time).await?;
            timeline::notify(&mut socket, &mut progress.counters.sc, changes).await?;
        }
        let mut reply = Replies {
            packet: request,
            seq: &mut progress.counters.sc,
        };
        match input.msg_id() {
            cmd::PLAYER_PING_REQ => {
                ensure!(
                    !matches!(progress.stage, Stage::Verified(_)),
                    "login must follow the verify reset"
                );
                let message: pb::PlayerPingReq = input.decode_message()?;
                if matches!(progress.stage, Stage::Active(_)) && input.head.seq_id == 0 {
                    progress.counters.packet = progress.counters.packet.max(request);
                }
                send(
                    &mut socket,
                    reply.message(
                        cmd::PLAYER_PING_RSP,
                        OK,
                        &pb::PlayerPingRsp {
                            status: OK,
                            client_time_ms: message.client_time_ms,
                            server_time_ms: time.client_millis(),
                        },
                        false,
                    ),
                )
                .await?;
            }
            ECHO if mode.benchmark => {
                *reply.seq = reply.seq.wrapping_add(1);
                input.head.seq_id = *reply.seq;
                send(&mut socket, input).await?;
            }
            cmd::VERIFY_LOGIN_TOKEN_REQ => {
                progress.stage.verify(request, input.head.seq_id)?;
                let message: pb::VerifyLoginTokenReq = input.decode_message()?;
                let (code, player) = authenticate(store, mode, &message).await;
                send(
                    &mut socket,
                    reply.message(
                        cmd::VERIFY_LOGIN_TOKEN_RSP,
                        code,
                        &pb::VerifyLoginTokenRsp {
                            status: code,
                            user_id: player.map_or(0, |id| id.0),
                            is_server_open: true,
                            ..Default::default()
                        },
                        false,
                    ),
                )
                .await?;
                if let Some(id) = player {
                    progress.stage = Stage::Verified(id);
                }
            }
            cmd::PLAYER_LOGIN_REQ => {
                let message: pb::PlayerLoginReq = input.decode_message()?;
                if message.is_reconnect {
                    let mut response = pb::PlayerLoginRsp {
                        status: pb::StatusCode::AccountUnauth as i32,
                        is_reconnect: true,
                        ..Default::default()
                    };
                    let mut resumed = None;
                    match progress.stage {
                        Stage::Verified(player) if input.head.seq_id == 0 && !mode.benchmark => {
                            response.status = pb::StatusCode::Fail as i32;
                            if let Some(saved) = world
                                .directory
                                .resume(progress.session_id, player, request, progress.kick.clone())
                                .await?
                            {
                                let changes =
                                    timeline.advance(store, mode, player, &mut time).await?;
                                let ctx = WorldContext {
                                    store,
                                    mode,
                                    clock: &time,
                                    player,
                                    connection: progress.session_id,
                                    packet: request,
                                };
                                let snapshot = store.snapshot(player).await?;
                                let pose =
                                    store.scene_pose(player, saved.member.room.scene_id).await?;
                                let schemes = store.fashion_dye_schemes(player).await?;
                                let (mut presence, mut scene) = world
                                    .prepare(&ctx, saved.member.room, pose, &snapshot, &schemes)
                                    .await?;
                                progress.last_home_weather = (scene.scene_id
                                    == GardenChannel::SCENE.0)
                                    .then_some(scene.weather_type);
                                let battle_scene =
                                    if store.active_dungeon_state(player).await?.is_some() {
                                        let inventory = store.inventory(player).await?;
                                        world::project_active_dungeon(
                                            &ctx,
                                            &mut presence,
                                            &mut scene,
                                            &snapshot,
                                            &inventory,
                                            &schemes,
                                        )
                                        .await?
                                        .then_some(scene)
                                    } else {
                                        None
                                    };
                                response.status = OK;
                                response.reconnect_success = true;
                                response.client_seq_id = saved.counters.cs;
                                response.server_seq_id = saved.counters.sc;
                                response.server_time_ms = time.client_millis();
                                response.scene_id = battle_scene
                                    .as_ref()
                                    .map_or(saved.member.room.scene_id, |scene| scene.scene_id);
                                response.channel_id = saved.member.room.channel_id;
                                response.server_time_zone = m1::SERVER_TIME_ZONE;
                                response.tags = snapshot.player.tags.bits();
                                response.player_name = snapshot.player.name;
                                *reply.seq = (*reply.seq).max(saved.counters.sc);
                                progress.counters.packet = request;
                                progress.counters.cs = saved.counters.cs;
                                progress.namespace = saved.namespace;
                                resumed = Some((player, presence, changes, battle_scene));
                            }
                        }
                        Stage::Verified(_) => response.status = pb::StatusCode::BadReq as i32,
                        Stage::Connected => {}
                        _ => bail!("reconnect must follow verification on a new socket"),
                    }
                    if response.status != OK {
                        tracing::info!(
                            stage = progress.stage.label(),
                            msg_id = input.head.msg_id,
                            packet_id = request,
                            cs_seq_id = input.head.seq_id,
                            status = response.status,
                            "reconnect rejected"
                        );
                    }
                    send(
                        &mut socket,
                        reply.message(cmd::PLAYER_LOGIN_RSP, response.status, &response, false),
                    )
                    .await?;
                    if let Some((player, presence, mut changes, battle_scene)) = resumed {
                        store.clear_stale_dungeon_multi_if_idle(player).await?;
                        // A day change can already carry sign-in data. Reconnect
                        // publishes the full sign snapshot once below.
                        changes.sign = None;
                        // The client asks for the moons itself when it enters the scene.
                        changes.new_miracles = false;
                        let need_change = changes.activity_change.is_none();
                        let need_quest = changes.activity_quest.is_none();
                        let need_regular = changes.activity_regular.is_none();
                        let need_bp = changes.battle_pass.is_none();
                        timeline::notify(&mut socket, &mut progress.counters.sc, changes).await?;
                        world::install(
                            world,
                            store,
                            progress.session_id,
                            &mut progress.presence,
                            presence,
                        )
                        .await?;
                        progress.stage = Stage::Active(player);
                        if let Some(scene) = battle_scene {
                            let mut battle_reply = Replies {
                                packet: request,
                                seq: &mut progress.counters.sc,
                            };
                            for frame in world::scene_frames(
                                &mut battle_reply,
                                scene,
                                &mode.world9999_channels,
                            ) {
                                send(&mut socket, frame).await?;
                            }
                        }
                        let catalog = mode.catalog()?;
                        let mut activity_reply = Replies {
                            packet: 0,
                            seq: &mut progress.counters.sc,
                        };
                        push_activity_notices(
                            &mut socket,
                            &mut activity_reply,
                            store,
                            catalog,
                            player,
                            &time,
                            (need_change, need_quest, need_regular, need_bp),
                        )
                        .await?;
                        if let Some(bless_notice) =
                            lh_application::handlers::ability_systems::build_bless_tree_boot_notice(
                                store,
                                catalog,
                                player,
                                time.client_millis().div_euclid(1_000),
                            )
                            .await?
                        {
                            send(
                                &mut socket,
                                activity_reply.message(
                                    cmd::BLESS_TREE_NOTICE,
                                    OK,
                                    &bless_notice,
                                    false,
                                ),
                            )
                            .await?;
                        }
                        if mode.should_push_recommend_channels()
                            && let Some(rec) =
                                mode.world9999_channels.recommend_channels_if_non_empty()
                        {
                            send(
                                &mut socket,
                                activity_reply.message(
                                    cmd::GM_RECOMMEND_CHANNEL_NOTICE,
                                    OK,
                                    &rec,
                                    false,
                                ),
                            )
                            .await?;
                        }
                    }
                    continue;
                }
                let player_id =
                    progress
                        .stage
                        .login(request, input.head.seq_id, message.is_reconnect)?;
                if !mode.benchmark {
                    world
                        .directory
                        .claim(progress.session_id, player_id, progress.kick.clone())
                        .await?;
                    if progress.kick.is_cancelled() || shutdown.is_cancelled() {
                        continue;
                    }
                }
                let mut response = pb::PlayerLoginRsp {
                    status: OK,
                    ..Default::default()
                };
                if let Ok(catalog) = mode.catalog() {
                    if !catalog.gacha_all_banners().is_empty() {
                        lh_application::handlers::gacha::reconcile_gacha(store, catalog, player_id)
                            .await?;
                    }
                    let initial_name = store.player(player_id).await.map(|p| p.name).ok();
                    if let Some(garden_name) = initial_name {
                        use lh_application::ports::{Repository, UnitOfWork};
                        let mut tx = store.begin().await?;
                        let now_epoch_u32 = u32::try_from(time.unix_seconds().max(0)).unwrap_or(0);
                        let res = async {
                            lh_application::onboarding::ensure_day0_initialized_tx(
                                &mut tx,
                                catalog,
                                player_id,
                                &garden_name,
                                now_epoch_u32,
                            )
                            .await?;
                            lh_application::onboarding::reconcile_v2_deferred_state_tx(
                                &mut tx, catalog, player_id,
                            )
                            .await?;
                            lh_application::onboarding::reconcile_v2_treasure_boxes_tx(
                                &mut tx, catalog, player_id,
                            )
                            .await?;
                            Ok::<_, lh_application::ServiceError>(())
                        }
                        .await;
                        match res {
                            Ok(()) => tx.commit().await?,
                            Err(error) => {
                                tx.rollback().await?;
                                return Err(error.into());
                            }
                        }
                    }
                }
                // A client that logs in again starts in the world, so a run that was still open
                // when the game closed is over. Sending its scene would leave the map without any
                // markers, gates or chests. Only a reconnect goes back into the run.
                {
                    use lh_application::handlers::combat_and_dungeon::leave_active_dungeon_tx;
                    use lh_application::ports::{Repository, UnitOfWork};
                    let mut tx = store.begin().await?;
                    if let Some(run) = leave_active_dungeon_tx(&mut tx, player_id).await? {
                        tracing::info!(
                            player_id = player_id.0,
                            dungeon_id = run.dungeon_id,
                            "left the dungeon that was open when the game closed"
                        );
                    }
                    tx.commit().await?;
                }
                progress.starts_at_plaza = starts_at_plaza(store, mode, player_id).await?;
                match store.player(player_id).await {
                    Ok(mut player) => {
                        if progress.starts_at_plaza {
                            WorldContext::start_at_plaza(&mut player);
                        }
                        store.clear_stale_dungeon_multi_if_idle(player_id).await?;
                        response.server_time_ms = time.client_millis();
                        response.scene_id = player.scene;
                        response.channel_id = m1::channel(&player, mode.catalog()?)?.0;
                        response.server_time_zone = m1::SERVER_TIME_ZONE;
                        response.tags = player.tags.bits();
                        response.player_name = player.name;
                    }
                    Err(error) => response.status = status(Err::<(), _>(error.into())),
                }
                send(
                    &mut socket,
                    reply.message(cmd::PLAYER_LOGIN_RSP, response.status, &response, false),
                )
                .await?;
                if response.status == OK {
                    progress.stage = Stage::LoggedIn(player_id);
                    progress.counters.packet = 1;
                    progress.counters.cs = 1;
                }
            }
            cmd::PLAYER_OFFLINE_REQ => {
                let _: pb::PlayerOfflineReq = input.decode_message()?;
                let code = if matches!(progress.stage, Stage::LoggedIn(_) | Stage::Active(_))
                    && input.head.seq_id == 0
                {
                    if let Some(presence) = progress.presence.as_mut() {
                        presence.flush(store).await?;
                    }
                    progress.offline = true;
                    OK
                } else {
                    pb::StatusCode::BadReq as i32
                };
                let response = pb::PlayerOfflineRsp {
                    status: code,
                    reason: if code == OK {
                        pb::PlayerOfflineReason::Logout as i32
                    } else {
                        0
                    },
                    ..Default::default()
                };
                send(
                    &mut socket,
                    reply.message(cmd::PLAYER_OFFLINE_RSP, code, &response, false),
                )
                .await?;
                if code == OK {
                    break;
                }
            }
            cmd::PLAYER_MAIN_DATA_REQ => {
                let player = progress.stage.main_data(request, input.head.seq_id)?;
                let _: pb::PlayerMainDataReq = input.decode_message()?;
                progress.counters.packet = request;
                if let Some(harness) = &mode.harness {
                    let p = store.player(player).await?;
                    let data = fixture::main_data(p.id.0, p.name, p.label.0, p.sign);
                    send(
                        &mut socket,
                        reply.message(cmd::PLAYER_MAIN_DATA_RSP, OK, &data, false),
                    )
                    .await?;
                    for notice in &harness.inventory {
                        send(
                            &mut socket,
                            reply.message(cmd::PACK_NOTICE, OK, notice, true),
                        )
                        .await?;
                    }
                    let furniture = store.read_fixture_garden(player).await?;
                    let scene = pb::SceneData {
                        scene_id: p.scene,
                        channel_id: p.label.0,
                        channel_label: p.label.0,
                        scene_garden_data: Some(pb::SceneGardenData {
                            garden_name: "Synthetic garden".into(),
                            garden_furniture_info_map: furniture
                                .into_iter()
                                .map(|(id, item)| {
                                    (
                                        id,
                                        pb::FurnitureDetailsInfo {
                                            furniture_id: id,
                                            furniture_item_id: item,
                                            ..Default::default()
                                        },
                                    )
                                })
                                .collect(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    send(
                        &mut socket,
                        reply.message(
                            cmd::SCENE_DATA_NOTICE,
                            OK,
                            &pb::SceneDataNotice {
                                status: OK,
                                data: Some(scene),
                            },
                            false,
                        ),
                    )
                    .await?;
                    benchmark_garden = Some(player);
                    progress.stage = Stage::Active(player);
                } else {
                    let catalog = mode.catalog()?;
                    if let Ok(mut saved) = store.player(player).await {
                        if progress.starts_at_plaza {
                            WorldContext::start_at_plaza(&mut saved);
                            // Entering the home world empties the adventure bag. The main data
                            // below already shows the result.
                            lh_application::handlers::economy_and_inventory::flush_temp_pack_to_inventory(
                                store, catalog, player,
                            )
                            .await?;
                        }
                        // The main data below already includes what this pays.
                        world::pay_unclaimed_documents(
                            &WorldContext {
                                store,
                                mode,
                                clock: &time,
                                player,
                                connection: progress.session_id,
                                packet: request,
                            },
                            WorldContext::saved_room(&saved, catalog)?,
                        )
                        .await?;
                    }
                    // Before the snapshot, so the bag already shows the repaired stats.
                    if let Err(error) = restore_gear(store, catalog, player).await {
                        tracing::warn!(%error, "strengthened gear was not repaired");
                    }
                    if let Err(error) = place_treasure_maps(store, catalog, player).await {
                        tracing::warn!(%error, "treasure maps were not given a place");
                    }
                    if let Err(error) = give_missing_photos(store, catalog, player).await {
                        tracing::warn!(%error, "photos of scenic spots were not given");
                    }
                    if let Err(error) = give_owed_star_rewards(store, catalog, player).await {
                        tracing::warn!(%error, "rewards of the star tree were not given");
                    }
                    let mut snapshot = match store.snapshot(player).await {
                        Ok(snapshot) => snapshot,
                        Err(error) => {
                            let code = status(Err::<(), _>(error.into()));
                            let response = pb::PlayerMainDataRsp {
                                status: code,
                                ..Default::default()
                            };
                            send(
                                &mut socket,
                                reply.message(cmd::PLAYER_MAIN_DATA_RSP, code, &response, false),
                            )
                            .await?;
                            continue;
                        }
                    };
                    if progress.starts_at_plaza {
                        WorldContext::start_at_plaza(&mut snapshot.player);
                    }
                    timeline.advance(store, mode, player, &mut time).await?;
                    {
                        use lh_application::ports::{Repository, UnitOfWork};
                        let mut tx = store.begin().await?;
                        lh_application::handlers::account_and_social::send_birthday_mail_tx(
                            &mut tx,
                            catalog,
                            player,
                            &snapshot.player.birthday,
                            time.unix_seconds(),
                        )
                        .await?;
                        lh_application::handlers::combat_and_dungeon::send_season_rewards_tx(
                            &mut tx,
                            catalog,
                            player,
                            time.unix_seconds(),
                        )
                        .await?;
                        tx.commit().await?;
                    }
                    if !catalog.rows("BattlePass", "battle_pass").is_empty()
                        || !catalog.rows("Activity", "activity").is_empty()
                    {
                        store
                            .record_login_day(
                                player,
                                lh_domain::economy::cn_day_number(time.unix_seconds()),
                            )
                            .await?;
                    }
                    let ctx = WorldContext {
                        store,
                        mode,
                        clock: &time,
                        player,
                        connection: progress.session_id,
                        packet: request,
                    };
                    let is_day0_origin = store.load_onboarding(player).await?.is_some_and(|row| {
                        row.origin == lh_application::onboarding::ORIGIN_NEW_DAY0
                    });
                    if !is_day0_origin {
                        let exploration_plan =
                            lh_application::boot::provable_exploration_plan(catalog);
                        store
                            .backfill_provable_exploration(player, &exploration_plan)
                            .await?;
                    } else {
                        // Accounts that passed a story before it opened its functions.
                        use lh_application::ports::{Repository, UnitOfWork};
                        let mut tx = store.begin().await?;
                        lh_application::newcomer::settle_story_unlocks_tx(&mut tx, catalog, player)
                            .await?;
                        tx.commit().await?;
                    }
                    {
                        use lh_application::ports::{Repository, UnitOfWork};
                        let mut tx = store.begin().await?;
                        lh_application::progress_engine::settle_world_progress_tx(
                            &mut tx,
                            catalog,
                            player,
                            time.unix_seconds(),
                        )
                        .await?;
                        tx.commit().await?;
                    }
                    let mut daily_task_visible = !is_day0_origin;
                    let dessert_achieves = if !catalog.random_event_quest_ids().is_empty()
                        || !catalog.rows("Activity", "activity").is_empty()
                    {
                        use lh_application::handlers::progression::ProgressionRepository;
                        use lh_application::ports::{Repository, UnitOfWork};
                        let today = lh_domain::economy::cn_day_number(time.unix_seconds());
                        let mut tx = store.begin().await?;
                        let daily_unlocked = lh_application::newcomer::daily_tasks_open_tx(
                            &mut tx,
                            catalog,
                            player,
                            is_day0_origin,
                        )
                        .await?;
                        daily_task_visible = daily_unlocked;
                        if daily_unlocked {
                            let (daily, _, daily_changed) =
                                lh_application::handlers::progression::ensure_daily_tasks_tx(
                                    &mut tx, catalog, player, today,
                                )
                                .await?;
                            if daily_changed {
                                tx.save_daily_task(player, &daily).await?;
                            }
                        }
                        let ready_dessert =
                            lh_application::handlers::events_and_activities::collect_activity_achieves_tx(
                                &mut tx,
                                catalog,
                                player,
                                time.client_millis().div_euclid(1_000),
                                time.unix_seconds(),
                            )
                            .await?;
                        tx.commit().await?;
                        ready_dessert
                    } else {
                        Vec::new()
                    };
                    let room = WorldContext::saved_room(&snapshot.player, catalog)?;
                    let level = snapshot.player.level;
                    let spawn = if room.garden_owner.is_none() {
                        catalog
                            .public_scene_spawn(room.scene_id)
                            .and_then(|(position, yaw)| {
                                lh_domain::scene::ScenePose::new(Some(position), Some(yaw))
                            })
                            .unwrap_or_default()
                    } else {
                        lh_domain::scene::ScenePose::default()
                    };
                    // The saved pose of this scene belongs to the player's own garden.
                    let pose = if room.is_registry_home() {
                        spawn
                    } else {
                        spawn.merge(store.scene_pose(player, room.scene_id).await?)
                    };
                    let inventory = store.inventory(player).await?;
                    let owned_stackable_ids: Vec<u32> = inventory
                        .stackables
                        .iter()
                        .filter(|s| s.count > 0)
                        .map(|s| s.item_id)
                        .collect();
                    let extras = store.main_data_extras(player).await?;
                    let (mut presence, mut scene) = world
                        .prepare(&ctx, room, pose, &snapshot, &extras.fashion_dye_schemes)
                        .await?;
                    world::project_active_dungeon(
                        &ctx,
                        &mut presence,
                        &mut scene,
                        &snapshot,
                        &inventory,
                        &extras.fashion_dye_schemes,
                    )
                    .await?;
                    let mut data = m1::main_data(snapshot, catalog, &inventory, &extras)?;
                    if !daily_task_visible {
                        // C02: Hide pre-existing daily_task rows on already-tainted pre-101011 Day-0 saves
                        // without deleting any persisted history.
                        data.daily_task = None;
                    }
                    data.month_card_over_due_time =
                        time.client_deadline(data.month_card_over_due_time);
                    match store.food_effects(player, time.unix_seconds()).await {
                        Ok(effects) => {
                            data.player_buffs =
                                lh_application::handlers::life_and_crafting::food_effects_wire(
                                    &time, &effects,
                                );
                        }
                        Err(error) => tracing::warn!(%error, "food effects were not read"),
                    }
                    match store.potion_effects(player, time.unix_seconds()).await {
                        Ok(effects) => data.player_buffs.extend(
                            lh_application::handlers::life_and_crafting::potion_effects_wire(
                                &time, &effects,
                            ),
                        ),
                        Err(error) => tracing::warn!(%error, "potion effects were not read"),
                    }
                    let mut travel = store
                        .is_seeded_standard_profile(player)
                        .await?
                        .then(|| m1::seeded_play_access(catalog, &mut data));
                    if let Some(notice) = travel.as_mut().filter(|notice| !notice.quests.is_empty())
                    {
                        let detail = data.quest_detail.get_or_insert_with(Default::default);
                        for quest in &mut notice.quests {
                            if let Some(saved) = detail
                                .quests
                                .iter_mut()
                                .find(|saved| saved.quest_id == quest.quest_id)
                            {
                                saved.status = saved.status.max(quest.status);
                                saved.complete_count =
                                    saved.complete_count.max(quest.complete_count);
                                *quest = saved.clone();
                            } else {
                                detail.quests.push(quest.clone());
                            }
                        }
                    }
                    let bag = m1::pack_inventory(inventory, catalog, &extras)?;
                    send(
                        &mut socket,
                        reply.message(cmd::PLAYER_MAIN_DATA_RSP, OK, &data, false),
                    )
                    .await?;
                    for notice in &bag.packs {
                        send(
                            &mut socket,
                            reply.message(cmd::PACK_NOTICE, OK, notice, false),
                        )
                        .await?;
                    }
                    for page in &bag.posters {
                        send(
                            &mut socket,
                            reply.message(cmd::GET_POSTER_RSP, OK, page, false),
                        )
                        .await?;
                    }
                    let home_weather =
                        (scene.scene_id == GardenChannel::SCENE.0).then_some(scene.weather_type);
                    let sync = m1::initial_scene_sync(&scene);
                    let mut notice = pb::SceneDataNotice {
                        status: OK,
                        data: Some(scene),
                    };
                    world::check_and_log_scene_notice(&mut notice, &mode.world9999_channels);
                    send(
                        &mut socket,
                        reply.message(cmd::SCENE_DATA_NOTICE, OK, &notice, false),
                    )
                    .await?;
                    if let Some(sync) = sync {
                        send(
                            &mut socket,
                            reply.message(cmd::SERVER_SCENE_SYNC_DATA_NOTICE, OK, &sync, false),
                        )
                        .await?;
                    }
                    if let Some(weather_type) = home_weather {
                        progress.last_home_weather = Some(weather_type);
                        let mut push_reply = Replies {
                            packet: 0,
                            seq: reply.seq,
                        };
                        send(
                            &mut socket,
                            push_reply.message(
                                cmd::SCENE_WEATHER_CHANGE_NOTICE,
                                OK,
                                &pb::SceneWeatherChangeNotice {
                                    status: OK,
                                    weather_type,
                                },
                                false,
                            ),
                        )
                        .await?;
                    }
                    // The client has no other source for the limit, and with none it reports a full
                    // pet bag before the first catch (`UIEmotionSystem.OnCatcher`).
                    let pets = pb::PetWarehouseLimitNotice {
                        status: OK,
                        warehouse_limit: catalog.pet_bag_capacity().try_into()?,
                    };
                    send(
                        &mut socket,
                        reply.message(cmd::PET_WAREHOUSE_LIMIT_NOTICE, OK, &pets, false),
                    )
                    .await?;
                    // The client shows its own title only after this notice.
                    let title = presence.member.avatar.as_ref().map_or(0, |a| a.abyss_rank);
                    if title != 0 {
                        send(&mut socket, abyss_title_notice(&mut reply, title)).await?;
                    }
                    if let Some(travel) = travel.filter(|notice| !notice.quests.is_empty()) {
                        send(
                            &mut socket,
                            reply.message(cmd::QUEST_NOTICE, OK, &travel, false),
                        )
                        .await?;
                    }
                    let mut player_shop = Vec::new();
                    let now = time.unix_seconds();
                    let client_sec =
                        lh_application::ports::Clock::client_millis(&time).div_euclid(1_000);
                    let mut shop_ids = store.restored_shop_ids(player).await?;
                    let active_bp =
                        resolve_active_battle_pass(store, catalog, player, client_sec).await?;
                    let active_bp_shop = active_bp.as_ref().map(|bp| bp.shop_id);
                    shop_ids.retain(|&sid| {
                        let is_bp_shop = catalog.row("Shop", "info", sid).and_then(|r| {
                            r.get("new_shop_type").and_then(serde_json::Value::as_u64)
                        }) == Some(5);
                        !is_bp_shop || Some(sid) == active_bp_shop
                    });
                    if let Some(bp_shop_id) = active_bp_shop
                        && !shop_ids.contains(&bp_shop_id)
                    {
                        shop_ids.push(bp_shop_id);
                    }
                    for shop_id in shop_ids {
                        let purchases = store.shop_purchases(player, shop_id).await?;
                        if let Some(mut grids) =
                            shop_grids(catalog, shop_id, level, &purchases, now)
                        {
                            for grid in &mut grids {
                                grid.update_time = time.client_deadline_ms(grid.update_time);
                            }
                            player_shop.push(pb::PlayerShopInfo { shop_id, grids });
                        }
                    }
                    if !player_shop.is_empty() {
                        send(
                            &mut socket,
                            reply.message(
                                cmd::SHOP_INIT_NOTICE,
                                OK,
                                &pb::ShopInitNotice {
                                    status: OK,
                                    player_shop,
                                },
                                false,
                            ),
                        )
                        .await?;
                    }
                    let mut unlocked_actions = extras.unlocked_actions;
                    unlocked_actions.extend(
                        catalog.derive_unlocked_actions_from_items(
                            owned_stackable_ids.iter().copied(),
                        ),
                    );
                    unlocked_actions.sort_unstable();
                    unlocked_actions.dedup();
                    if !unlocked_actions.is_empty() {
                        send(
                            &mut socket,
                            reply.message(
                                cmd::ACHIEVE_ACTION_UN_LOCK_NOTICE,
                                OK,
                                &pb::AchieveActionUnLockNotice {
                                    status: OK,
                                    action_id_lst: unlocked_actions,
                                    ..Default::default()
                                },
                                false,
                            ),
                        )
                        .await?;
                    }
                    let mut chat_emotions = extras.chat_emotions;
                    chat_emotions.extend(
                        owned_stackable_ids
                            .iter()
                            .copied()
                            .filter(|&id| catalog.is_chat_emotion_item(id)),
                    );
                    chat_emotions.sort_unstable();
                    chat_emotions.dedup();
                    if !chat_emotions.is_empty() {
                        send(
                            &mut socket,
                            reply.message(
                                cmd::CHAT_UN_LOCK_EXPRESSION_NOTICE,
                                OK,
                                &pb::ChatUnLockExpressionNotice {
                                    status: OK,
                                    expression_id: chat_emotions,
                                },
                                false,
                            ),
                        )
                        .await?;
                    }
                    let mut activity_reply = Replies {
                        packet: 0,
                        seq: &mut progress.counters.sc,
                    };
                    // Counts first, claimed marks after: the client takes a task it gets a count for as
                    // not claimed yet.
                    if !dessert_achieves.is_empty() {
                        send(
                            &mut socket,
                            activity_reply.message(
                                cmd::ACHIEVE_NOTICE,
                                OK,
                                &pb::AchieveNotice {
                                    status: OK,
                                    achieves: dessert_achieves,
                                },
                                false,
                            ),
                        )
                        .await?;
                    }
                    push_activity_notices(
                        &mut socket,
                        &mut activity_reply,
                        store,
                        catalog,
                        player,
                        &time,
                        (true, true, true, true),
                    )
                    .await?;
                    if let Some(bless_notice) =
                        lh_application::handlers::ability_systems::build_bless_tree_boot_notice(
                            store,
                            catalog,
                            player,
                            time.client_millis().div_euclid(1_000),
                        )
                        .await?
                    {
                        send(
                            &mut socket,
                            activity_reply.message(
                                cmd::BLESS_TREE_NOTICE,
                                OK,
                                &bless_notice,
                                false,
                            ),
                        )
                        .await?;
                    }
                    if mode.should_push_recommend_channels()
                        && let Some(rec) = mode.world9999_channels.recommend_channels_if_non_empty()
                    {
                        send(
                            &mut socket,
                            activity_reply.message(
                                cmd::GM_RECOMMEND_CHANNEL_NOTICE,
                                OK,
                                &rec,
                                false,
                            ),
                        )
                        .await?;
                    }
                    world::install(
                        world,
                        store,
                        progress.session_id,
                        &mut progress.presence,
                        presence,
                    )
                    .await?;
                    progress.stage = Stage::Active(player);
                }
            }
            _ => {
                let player = progress.stage.active()?;
                if input.msg_id() == cmd::GM_CODE_REQ {
                    let diagnostic: pb::GmCodeReq = input.decode_message()?;
                    let allowed = mode.local_gm_status
                        && diagnostic.param == "status"
                        && store.player(player).await?.tags.bits() & 4 != 0;
                    let code = if allowed {
                        OK
                    } else {
                        pb::StatusCode::Fail as i32
                    };
                    let response = pb::GmCodeRsp {
                        status: code,
                        result: if allowed {
                            "local server ready".into()
                        } else {
                            String::new()
                        },
                        ..Default::default()
                    };
                    send(
                        &mut socket,
                        reply.message(cmd::GM_CODE_RSP, code, &response, false),
                    )
                    .await?;
                    progress.counters.packet = progress.counters.packet.max(request);
                    progress.counters.cs = progress.counters.cs.max(input.head.seq_id);
                    continue;
                }
                progress.counters.packet = progress.counters.packet.max(request);
                progress.counters.cs = progress.counters.cs.max(input.head.seq_id);
                let key = format!("{}-{request}", progress.namespace);
                let world_context = WorldContext {
                    store,
                    mode,
                    clock: &time,
                    player,
                    connection: progress.session_id,
                    packet: request,
                };
                if let Some(frames) = world::dispatch(
                    world,
                    &world_context,
                    &mut progress.presence,
                    &key,
                    &input,
                    &mut reply,
                )
                .await?
                {
                    if matches!(
                        input.msg_id(),
                        cmd::CHANGE_SCENE_CHANNEL_REQ
                            | cmd::TRANSMIT_SCENE_REQ
                            | cmd::SCENE_TRANSMIT_REQ
                    ) {
                        progress.pending_fishing = None;
                        progress.last_home_weather = progress.presence.as_ref().and_then(|p| {
                            (p.member.room.scene_id == GardenChannel::SCENE.0 && !p.in_dungeon)
                                .then(|| {
                                    lh_domain::world_clock::HostCivilTime::from_unix_millis(
                                        time.client_millis(),
                                        i64::from(m1::SERVER_TIME_ZONE),
                                    )
                                    .current_weather_type()
                                })
                        });
                    }
                    for frame in frames {
                        send(&mut socket, frame).await?;
                    }
                    continue;
                }
                if let Some(frame) = world
                    .hub
                    .dispatch(&world_context, &input, &key, &mut reply)
                    .await?
                {
                    send(&mut socket, frame).await?;
                    continue;
                }
                if let Some(frame) = dispatch::local_unavailable(input.msg_id(), &mut reply) {
                    send(&mut socket, frame).await?;
                    continue;
                }
                let in_dungeon = progress.presence.as_ref().is_some_and(|p| p.in_dungeon);
                let access = benchmark_garden
                    .map(lh_application::layout::GardenAccessContext::Own)
                    .unwrap_or_else(|| {
                        lh_application::layout::GardenAccessContext::resolve(
                            player,
                            room.filter(|_| !in_dungeon),
                        )
                    });
                if let Some(room) = room {
                    if matches!(
                        input.msg_id(),
                        cmd::DUNGEON_ENTER_REQ | cmd::DUNGEON_REPEAT_ENTER_REQ
                    ) && let Some(presence) = progress.presence.as_mut()
                    {
                        presence.flush(store).await?;
                    }
                    let ctx = CommandContext {
                        dungeon_return: progress
                            .presence
                            .as_ref()
                            .map(world::Presence::dungeon_return_point),
                        scene_entered_at: progress.presence.as_ref().map(|p| p.entered_at_secs),
                        garden_access: access,
                        store,
                        player,
                        room,
                        request_key: &key,
                        catalog: mode.catalog()?,
                        clock: &time,
                    };
                    let command = InboundCommand {
                        msg_id: input.msg_id(),
                        packet_id: request,
                        cs_seq_id: input.head.seq_id,
                        payload: &input.body,
                    };
                    if input.msg_id() == cmd::FISHING_REQ {
                        progress.pending_fishing = None;
                        match lh_application::handlers::life_and_crafting::prepare_fishing_cast(
                            &ctx, &command,
                        )
                        .await
                        {
                            Ok(lh_application::handlers::life_and_crafting::FishingStartOutcome::Immediate(output)) => {
                                send(
                                    &mut socket,
                                    reply.encoded(
                                        output.reply.msg_id,
                                        output.reply.status,
                                        output.reply.payload,
                                    ),
                                )
                                .await?;
                                for notice in output.notices {
                                    send(
                                        &mut socket,
                                        reply.encoded(notice.msg_id, notice.status, notice.payload),
                                    )
                                    .await?;
                                }
                            }
                            Ok(lh_application::handlers::life_and_crafting::FishingStartOutcome::Pending(cast)) => {
                                #[allow(unused_mut)]
                                let mut delay = Duration::from_secs(u64::from(cast.cost_time_secs));
                                #[cfg(test)]
                                if let Some(override_ms) = mode.fishing_delay_override_ms {
                                    delay = Duration::from_millis(override_ms);
                                }
                                send(
                                    &mut socket,
                                    reply.message(cmd::FISHING_RSP, OK, &cast.rsp, false),
                                )
                                .await?;
                                progress.pending_fishing =
                                    Some((tokio::time::Instant::now() + delay, cast));
                            }
                            Err(error) => {
                                let code = status::<()>(Err(error));
                                send(
                                    &mut socket,
                                    reply.message(
                                        cmd::FISHING_RSP,
                                        code,
                                        &pb::FishingRsp {
                                            status: code,
                                            ..Default::default()
                                        },
                                        false,
                                    ),
                                )
                                .await?;
                            }
                        }
                        continue;
                    }
                    if matches!(
                        command.msg_id,
                        cmd::DUNGEON_ENTER_REQ
                            | cmd::DUNGEON_REPEAT_ENTER_REQ
                            | cmd::DUNGEON_EXIT_REQ
                    ) {
                        progress.pending_fishing = None;
                    }
                    if let Some(mut output) = dispatch::module_rpc(&ctx, &command).await? {
                        if command.msg_id == cmd::LIFE_SKILL_LEVEL_UP_REQ
                            && output.reply.status == OK
                        {
                            timeline.refresh_study(store, player).await?;
                        }
                        if output.reply.status == OK
                            && matches!(
                                command.msg_id,
                                cmd::DUNGEON_ENTER_REQ
                                    | cmd::DUNGEON_REPEAT_ENTER_REQ
                                    | cmd::ABYSS_TEAM_SWITCH_REQ
                            )
                        {
                            let snapshot = store.snapshot(player).await?;
                            let inventory = store.inventory(player).await?;
                            let schemes = store.fashion_dye_schemes(player).await?;
                            match command.msg_id {
                                cmd::DUNGEON_ENTER_REQ => {
                                    if let Ok(mut rsp) =
                                        pb::DungeonEnterRsp::decode(output.reply.payload.as_slice())
                                        && let Some(team) = rsp.team.as_mut()
                                    {
                                        m1::enrich_dungeon_team(
                                            team, &snapshot, &inventory, &schemes,
                                        );
                                        output.reply.payload = rsp.encode_to_vec();
                                    }
                                    if let Some(presence) = progress.presence.as_mut() {
                                        if let Some(mut actor) = presence.member.avatar.clone() {
                                            actor.team = pb::DungeonEnterRsp::decode(
                                                output.reply.payload.as_slice(),
                                            )?
                                            .team;
                                            let dungeon =
                                                pb::DungeonEnterReq::decode(command.payload)?
                                                    .dungeon_id;
                                            world.hub.dungeon(progress.session_id, dungeon, actor);
                                        }
                                        presence.enter_dungeon();
                                        world.entity(
                                            progress.session_id,
                                            &presence.member,
                                            pb::SceneActionType::Leave,
                                        );
                                    }
                                }
                                cmd::DUNGEON_REPEAT_ENTER_REQ => {
                                    if let Ok(mut rsp) = pb::DungeonRepeatEnterRsp::decode(
                                        output.reply.payload.as_slice(),
                                    ) && let Some(team) = rsp.team.as_mut()
                                    {
                                        m1::enrich_dungeon_team(
                                            team, &snapshot, &inventory, &schemes,
                                        );
                                        output.reply.payload = rsp.encode_to_vec();
                                    }
                                }
                                cmd::ABYSS_TEAM_SWITCH_REQ => {
                                    if let Ok(mut rsp) = pb::AbyssTeamSwitchRsp::decode(
                                        output.reply.payload.as_slice(),
                                    ) && let Some(team) = rsp.team.as_mut()
                                    {
                                        m1::enrich_dungeon_team(
                                            team, &snapshot, &inventory, &schemes,
                                        );
                                        output.reply.payload = rsp.encode_to_vec();
                                    }
                                }
                                _ => {}
                            }
                        }
                        // Only a committed save or dye copy emits PackNotice. Receipt replays don't
                        // republish stale outfit updates to the current scene.
                        let saved_dye_req = match command.msg_id {
                            cmd::OUT_FIT_DYE_SAVE_REQ
                                if output.notices.iter().any(|n| n.msg_id == cmd::PACK_NOTICE) =>
                            {
                                Some(pb::OutFitDyeSaveReq::decode(command.payload)?)
                            }
                            cmd::PHOTO_SHARE_COPY_FASHION_DYE_REQ
                                if output.notices.iter().any(|n| n.msg_id == cmd::PACK_NOTICE) =>
                            {
                                let copied =
                                    pb::PhotoShareCopyFashionDyeReq::decode(command.payload)?;
                                copied.outfit.and_then(|o| {
                                    o.dye_schemes.map(|s| pb::OutFitDyeSaveReq {
                                        outfit_id: o.outfit_id,
                                        scheme_index: s.scheme_index,
                                        ..Default::default()
                                    })
                                })
                            }
                            _ => None,
                        };
                        if let Some(saved) = saved_dye_req {
                            use lh_application::ports::NoticeSink;
                            let (chars, changed) = m1::refresh_dyed_outfit(
                                store.snapshot(player).await?,
                                &store.inventory(player).await?,
                                &store.main_data_extras(player).await?,
                                ctx.catalog,
                                &store.fashion_dye_schemes(player).await?,
                                &saved,
                                progress
                                    .presence
                                    .as_mut()
                                    .and_then(|p| p.member.avatar.as_mut()),
                            )?;
                            if !chars.is_empty() {
                                output.push_notice(
                                    cmd::OUTFIT_PRESET_UPDATE_NOTICE,
                                    pb::OutfitPresetUpdateNotice { status: OK, chars }
                                        .encode_to_vec(),
                                );
                            }
                            if changed
                                && let Some(presence) = progress.presence.as_ref()
                                && let Some(avatar) = &presence.member.avatar
                            {
                                world
                                    .directory
                                    .enter(progress.session_id, presence.member.clone())
                                    .await?;
                                output.push_notice(
                                    cmd::SERVER_SCENE_SYNC_DATA_NOTICE,
                                    m1::scene_entity(avatar, pb::SceneActionType::UpdateFashion)
                                        .encode_to_vec(),
                                );
                            }
                        }
                        // A scheme may restore saved character seats. Project those actors
                        // from the same owner as the furniture, after the batch notice.
                        if command.msg_id == cmd::GARDEN_FURNITURE_APPLY_SCHEME_REQ
                            && output
                                .notices
                                .iter()
                                .any(|n| n.msg_id == cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE)
                        {
                            use lh_application::handlers::world_and_scene::SceneReader;
                            use lh_application::ports::NoticeSink;
                            let seats = store.character_seats(player).await?;
                            if !seats.is_empty() {
                                let snap = store.snapshot(player).await?;
                                let dyes = store.fashion_dye_schemes(player).await?;
                                for (id, seat) in seats {
                                    if let Some(actor) =
                                        snap.characters.iter().find(|c| c.character_id == id)
                                    {
                                        output.push_notice(
                                            cmd::GARDEN_PLACE_CHARACTER_NOTICE,
                                            pb::GardenPlaceCharacterNotice {
                                                status: OK,
                                                character: Some(m1::placed_character(
                                                    actor, seat, &dyes,
                                                )),
                                                remove_character_id: 0,
                                            }
                                            .encode_to_vec(),
                                        );
                                    }
                                }
                            }
                        }
                        if output.reply.status == OK
                            && matches!(
                                command.msg_id,
                                cmd::CHANGE_PET_REQ | cmd::PET_RENAME_REQ | cmd::PET_DECOMPOSE_REQ
                            )
                            && let Some(presence) = progress.presence.as_mut()
                        {
                            let (pet_item_id, pet_name) =
                                store.active_pet(player).await?.unwrap_or_default();
                            if let Some(avatar) = presence.member.avatar.as_mut() {
                                avatar.pet_item_id = pet_item_id;
                                avatar.pet_name = pet_name;
                            }
                            world
                                .directory
                                .enter(progress.session_id, presence.member.clone())
                                .await?;
                            world.entity(
                                progress.session_id,
                                &presence.member,
                                pb::SceneActionType::UpdataPet,
                            );
                        }
                        let dungeon_exit = output.dungeon_exit.take();
                        let reply_status = output.reply.status;
                        send(
                            &mut socket,
                            reply.encoded(
                                output.reply.msg_id,
                                output.reply.status,
                                output.reply.payload,
                            ),
                        )
                        .await?;
                        for notice in output.notices {
                            if is_scene_broadcast_notice(notice.msg_id) {
                                if (command.msg_id == cmd::OUT_FIT_DYE_SAVE_REQ
                                    && notice.msg_id == cmd::SERVER_SCENE_SYNC_DATA_NOTICE)
                                    || matches!(
                                        notice.msg_id,
                                        cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE
                                            | cmd::GARDEN_PLACE_CHARACTER_NOTICE
                                            | cmd::PLACE_CAMP_FIRE_NOTICE
                                            | cmd::REMOVE_CAMP_FIRE_NOTICE
                                            | cmd::PLACE_MOON_SPOT_NOTICE
                                    )
                                {
                                    send(
                                        &mut socket,
                                        reply.encoded(
                                            notice.msg_id,
                                            notice.status,
                                            notice.payload.clone(),
                                        ),
                                    )
                                    .await?;
                                }
                                let _ = world.events.send(world::SceneEvent {
                                    origin: progress.session_id,
                                    room,
                                    message: notice.msg_id,
                                    body: notice.payload,
                                    exclude_player: None,
                                });
                            } else {
                                send(
                                    &mut socket,
                                    reply.encoded(notice.msg_id, notice.status, notice.payload),
                                )
                                .await?;
                            }
                        }
                        if command.msg_id == cmd::DUNGEON_FINISH_REQ
                            && reply_status == OK
                            && let Some(presence) = progress.presence.as_mut()
                            && let Some(title) = world
                                .refresh_abyss_title(
                                    store,
                                    ctx.catalog,
                                    ctx.clock.unix_seconds(),
                                    progress.session_id,
                                    presence,
                                )
                                .await?
                        {
                            send(&mut socket, abyss_title_notice(&mut reply, title)).await?;
                        }
                        // The client asks for these numbers after placing or lifting a piece, but
                        // not after taking one from the bag or returning it.
                        if matches!(
                            command.msg_id,
                            cmd::HANDING_FURNITURE_REQ | cmd::TAKE_OUT_HANDING_FURNITURE_REQ
                        ) && reply_status == OK
                        {
                            let info = garden_info(store, mode.catalog()?, player, access).await?;
                            if info.status == OK {
                                send(
                                    &mut socket,
                                    reply.message(cmd::GET_GARDEN_INFO_RSP, OK, &info, false),
                                )
                                .await?;
                            }
                        }
                        if let Some(exit) = dungeon_exit {
                            progress.pending_fishing = None;
                            for frame in world::reenter_saved_scene(
                                world,
                                &world_context,
                                &mut progress.presence,
                                &mut reply,
                                exit.point,
                            )
                            .await?
                            {
                                send(&mut socket, frame).await?;
                            }
                            progress.last_home_weather = progress.presence.as_ref().and_then(|p| {
                                (p.member.room.scene_id == GardenChannel::SCENE.0 && !p.in_dungeon)
                                    .then(|| {
                                        lh_domain::world_clock::HostCivilTime::from_unix_millis(
                                            time.client_millis(),
                                            i64::from(m1::SERVER_TIME_ZONE),
                                        )
                                        .current_weather_type()
                                    })
                            });
                        }
                        continue;
                    }
                }
                if let Some(frame) =
                    boot::dispatch(store, mode, player, &time, &input, &mut reply).await?
                {
                    let closed = if frame.msg_id() == cmd::GACHA_LIST_RSP {
                        let list: pb::GachaListRsp = frame.decode_message()?;
                        boot::closed_banners(mode.catalog()?, &list, time.unix_seconds())
                    } else {
                        Vec::new()
                    };
                    send(&mut socket, frame).await?;
                    if !closed.is_empty() {
                        let notice = pb::ModuleCloseNotice {
                            status: OK,
                            data: vec![pb::CloseModuleData {
                                module_id: pb::ModuleCode::Gacha as u32,
                                event_id: closed,
                            }],
                        };
                        send(
                            &mut socket,
                            reply.message(cmd::MODULE_CLOSE_NOTICE, OK, &notice, false),
                        )
                        .await?;
                    }
                    continue;
                }
                let batch =
                    active_frames(store, mode, player, access, &key, &input, &mut reply).await?;
                if let Some(room) = room {
                    for (message, body) in batch.room_notices {
                        let _ = world.events.send(world::SceneEvent {
                            origin: progress.session_id,
                            room,
                            message,
                            body,
                            exclude_player: None,
                        });
                    }
                }
                for frame in batch.frames {
                    if let Some(room) = room
                        && matches!(
                            frame.msg_id(),
                            cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE
                                | cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE
                                | cmd::GARDEN_PLACE_CHARACTER_NOTICE
                        )
                    {
                        let _ = world.events.send(world::SceneEvent {
                            origin: progress.session_id,
                            room,
                            message: frame.msg_id(),
                            body: frame.body.to_vec(),
                            exclude_player: None,
                        });
                    }
                    send(&mut socket, frame).await?;
                }
                // The answer alone makes the client show the title again, also when it is now hidden.
                if input.msg_id() == cmd::CHANGE_HIDE_TYPE_REQ
                    && let Some(presence) = progress.presence.as_mut()
                    && let Some(title) = world
                        .refresh_abyss_title(
                            store,
                            mode.catalog()?,
                            time.unix_seconds(),
                            progress.session_id,
                            presence,
                        )
                        .await?
                {
                    send(&mut socket, abyss_title_notice(&mut reply, title)).await?;
                }
                if let (Some(room), Some(appearance)) = (room, batch.appearance) {
                    let notice = pb::CharacterAppearanceUpdateNotice {
                        status: OK,
                        appearance: Some(appearance),
                    };
                    world.push(
                        progress.session_id,
                        room,
                        cmd::CHARACTER_APPEARANCE_UPDATE_NOTICE,
                        &notice,
                    );
                }
                if let Some(room) = room
                    && !batch.progress_events.is_empty()
                {
                    use lh_application::ports::{Repository, UnitOfWork};
                    let cmd_ctx = CommandContext {
                        dungeon_return: progress
                            .presence
                            .as_ref()
                            .map(world::Presence::dungeon_return_point),
                        scene_entered_at: progress.presence.as_ref().map(|p| p.entered_at_secs),
                        garden_access: access,
                        store,
                        player,
                        room,
                        request_key: &key,
                        catalog: mode.catalog()?,
                        clock: &time,
                    };
                    let mut tx = store.begin().await?;
                    let delta = lh_application::progress_engine::consume(
                        &mut tx,
                        &cmd_ctx,
                        &key,
                        batch.progress_events,
                    )
                    .await?;
                    tx.commit().await?;
                    let mut dummy = lh_application::ports::HandlerOutput::reply(
                        lh_application::ports::OutboundCommand::message(
                            input.msg_id(),
                            OK,
                            &lh_proto::StatusOnly { status: OK },
                        ),
                    );
                    lh_application::progress_engine::publish(&mut dummy, delta);
                    for notice in dummy.notices {
                        send(
                            &mut socket,
                            reply.encoded(notice.msg_id, notice.status, notice.payload),
                        )
                        .await?;
                    }
                }
            }
        }
    }
    if shutdown.is_cancelled() || progress.kick.is_cancelled() {
        // Send FIN after the last response, and discard pipelined bytes so Windows does
        // not reset the connection with an unread request in its receive buffer.
        let _ = tokio::time::timeout(Duration::from_millis(250), socket.close()).await;
        let mut tcp = socket.into_inner();
        let _ = tokio::time::timeout(
            Duration::from_millis(250),
            tokio::io::copy(&mut tcp, &mut tokio::io::sink()),
        )
        .await;
    }
    Ok(())
}

async fn starts_at_plaza(store: &SqliteStore, mode: &Mode, player: PlayerId) -> Result<bool> {
    use lh_application::ports::{Repository, UnitOfWork};
    let Ok(catalog) = mode.catalog() else {
        return Ok(false);
    };
    let Some(last_seen) = store.last_seen_ms(player).await? else {
        return Ok(false);
    };
    let is_new_account = store
        .load_onboarding(player)
        .await?
        .is_some_and(|row| row.origin == lh_application::onboarding::ORIGIN_NEW_DAY0);
    let mut tx = store.begin().await?;
    let result = lh_application::newcomer::starts_at_plaza_tx(
        &mut tx,
        catalog,
        player,
        mode.host_millis().saturating_sub(last_seen),
        is_new_account,
    )
    .await?;
    tx.rollback().await?;
    Ok(result)
}

async fn restore_gear(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<()> {
    use lh_application::ports::{Repository, UnitOfWork};
    let mut tx = store.begin().await?;
    lh_application::gear_repair::restore_base_stats_tx(&mut tx, catalog, player).await?;
    tx.commit().await?;
    Ok(())
}

fn abyss_title_notice(reply: &mut Replies<'_>, rank: u32) -> Frame {
    let notice = pb::AbyssServerRankNotice { status: OK, rank };
    reply.message(cmd::ABYSS_SERVER_RANK_NOTICE, OK, &notice, false)
}

async fn place_treasure_maps(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<()> {
    use lh_application::ports::{Repository, UnitOfWork};
    let mut tx = store.begin().await?;
    lh_application::treasure_maps::place_all_maps(&mut tx, catalog, player).await?;
    tx.commit().await?;
    Ok(())
}

async fn give_owed_star_rewards(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<()> {
    use lh_application::ports::{Repository, UnitOfWork};
    let mut tx = store.begin().await?;
    lh_application::star_tree::give_owed_rewards(&mut tx, catalog, player).await?;
    tx.commit().await?;
    Ok(())
}

async fn give_missing_photos(
    store: &SqliteStore,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
) -> Result<()> {
    use lh_application::ports::{Repository, UnitOfWork};
    let mut tx = store.begin().await?;
    lh_application::scenic::give_missing_photos(&mut tx, catalog, player).await?;
    tx.commit().await?;
    Ok(())
}

async fn send(
    socket: &mut tokio_util::codec::Framed<TcpStream, lh_net::FrameCodec>,
    frame: Frame,
) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), socket.send(frame)).await??;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Connected,
    Verified(PlayerId),
    LoggedIn(PlayerId),
    Active(PlayerId),
}

impl Stage {
    const fn label(&self) -> &'static str {
        match self {
            Self::Connected => "Connected",
            Self::Verified(_) => "Verified",
            Self::LoggedIn(_) => "LoggedIn",
            Self::Active(_) => "Active",
        }
    }

    fn verify(&self, packet: u32, cs_seq_id: u32) -> Result<()> {
        ensure!(
            *self == Self::Connected,
            "verify is only valid on a fresh session"
        );
        ensure!(
            packet == 0 && cs_seq_id == 0,
            "invalid VerifyLoginTokenReq counters"
        );
        Ok(())
    }

    fn login(&self, packet: u32, cs_seq_id: u32, is_reconnect: bool) -> Result<PlayerId> {
        let Self::Verified(player) = self else {
            bail!("verify must precede login");
        };
        ensure!(!is_reconnect, "reconnect not supported in M1");
        ensure!(
            packet == 2 && cs_seq_id == 0,
            "invalid fresh PlayerLoginReq counters"
        );
        Ok(*player)
    }

    fn main_data(&self, packet: u32, cs_seq_id: u32) -> Result<PlayerId> {
        let Self::LoggedIn(player) = self else {
            bail!("login must precede main data");
        };
        ensure!(
            packet >= 2 && cs_seq_id == 0,
            "invalid PlayerMainDataReq counters"
        );
        Ok(*player)
    }

    fn active(&self) -> Result<PlayerId> {
        let Self::Active(player) = self else {
            bail!("boot must precede gameplay requests");
        };
        Ok(*player)
    }
}

struct Replies<'a> {
    packet: u32,
    seq: &'a mut u32,
}

impl Replies<'_> {
    fn encoded(&mut self, id: MsgId, status: i32, bytes: Vec<u8>) -> Frame {
        *self.seq = self.seq.wrapping_add(1);
        trace_outcome(id, self.packet, status);
        Frame {
            head: pb::PacketHead {
                packet_id: self.packet,
                msg_id: id.0,
                seq_id: *self.seq,
                ..Default::default()
            },
            body: bytes.into(),
        }
    }

    fn message(
        &mut self,
        id: MsgId,
        status: i32,
        message: &impl Message,
        compressed: bool,
    ) -> Frame {
        *self.seq = self.seq.wrapping_add(1);
        trace_outcome(id, self.packet, status);
        let mut frame = Frame::message(id, self.packet, *self.seq, message);
        if compressed {
            frame.head.flag |= FLAG_COMPRESS;
        }
        frame
    }
}

fn is_scene_broadcast_notice(id: MsgId) -> bool {
    matches!(
        id,
        cmd::CHARACTER_APPEARANCE_UPDATE_NOTICE
            | cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE
            | cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE
            | cmd::GARDEN_FURNITURE_BATCH_UPDATE_NOTICE
            | cmd::GARDEN_PLACE_CHARACTER_NOTICE
            | cmd::PLACE_CAMP_FIRE_NOTICE
            | cmd::REMOVE_CAMP_FIRE_NOTICE
            | cmd::PLACE_MOON_SPOT_NOTICE
            | cmd::PLAYER_SCENE_SYNC_DATA_NOTICE
            | cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    )
}

fn status<T>(result: Result<T, ServiceError>) -> i32 {
    use pb::StatusCode::{
        BadReq, CfgNotFound, ChairSeatTaken, Fail, FurnitureNumLimit, IllegalChar, IllegalLen,
        ItemNotEnough, PlayerNotFound, SysErr,
    };
    (match result {
        Ok(_) => return OK,
        Err(ServiceError::Domain(DomainError::SignLength | DomainError::EmptyNickname)) => {
            IllegalLen
        }
        Err(ServiceError::Domain(DomainError::InvalidBirthday)) => IllegalChar,
        Err(
            ServiceError::Domain(
                DomainError::Placement
                | DomainError::WorldLevelLocked
                | DomainError::InvalidHideFlag
                | DomainError::AppearanceIneligible,
            )
            | ServiceError::Store(StoreError::PlacementConflict | StoreError::InvalidSceneRequest),
        ) => BadReq,
        Err(ServiceError::Domain(
            DomainError::WorldLevelStep | DomainError::WorldEligibilityUnverified,
        )) => Fail,
        Err(ServiceError::Store(StoreError::InsufficientFurniture)) => ItemNotEnough,
        Err(ServiceError::Store(StoreError::FurnitureLimit)) => FurnitureNumLimit,
        Err(ServiceError::Store(StoreError::MissingPlayer)) => PlayerNotFound,
        Err(ServiceError::Store(StoreError::MissingConfig)) => CfgNotFound,
        Err(ServiceError::Store(StoreError::SeatTaken)) => ChairSeatTaken,
        Err(error) => {
            tracing::error!(%error, outcome = "server_error", "application service failed");
            SysErr
        }
    }) as i32
}

async fn push_activity_notices(
    socket: &mut tokio_util::codec::Framed<TcpStream, lh_net::FrameCodec>,
    reply: &mut Replies<'_>,
    store: &SqliteStore,
    catalog: &Catalog,
    player: PlayerId,
    clock: &dyn Clock,
    which: (bool, bool, bool, bool),
) -> Result<()> {
    let client_sec = clock.client_millis().div_euclid(1_000);
    let now = clock.unix_seconds();
    if let Some(notice) = lh_application::handlers::events_and_activities::build_sign_notice(
        store, catalog, player, client_sec, now,
    )
    .await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_SIGN_IN_DATA_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if which.0
        && let Some(notice) =
            build_activity_change_notice_for(store, catalog, player, client_sec).await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_CHANGE_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if which.1
        && let Some(notice) =
            build_activity_quest_notice(store, catalog, player, client_sec).await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_QUEST_DATA_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if which.2
        && let Some(notice) =
            build_activity_regular_notice(store, catalog, player, client_sec, now).await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_REGULAR_DATA_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if which.3
        && let Some(notice) =
            build_battle_pass_notice(store, catalog, player, client_sec, now).await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if let Some(notice) = build_turntable_data_notice(store, catalog, player, client_sec).await? {
        send(
            socket,
            reply.message(cmd::ACTIVITY_TURNTABLE_DATA_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    if let Some(notice) =
        build_activity_gift_notice(store, catalog, player, client_sec, now).await?
    {
        send(
            socket,
            reply.message(cmd::ACTIVITY_GIFT_DATA_NOTICE, OK, &notice, false),
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
