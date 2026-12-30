use super::{Replies, directory::Member, world::WorldContext};
use anyhow::{Context, Result};
use lh_domain::scene::SceneRoom;
use lh_net::Frame;
use lh_proto::{commands as cmd, pb::*};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::sync::broadcast;

const OK: i32 = 1;
const FAIL: i32 = 2;

#[derive(Clone)]
pub(super) struct Notice {
    pub targets: Vec<u64>,
    pub room: Option<SceneRoom>,
    pub id: MsgId,
    pub bytes: Vec<u8>,
}
#[derive(Clone)]
pub(super) struct ChannelHub {
    state: Arc<Mutex<State>>,
    tx: broadcast::Sender<Notice>,
}
impl Default for ChannelHub {
    fn default() -> Self {
        Self::with_capacity(256)
    }
}
impl ChannelHub {
    pub(super) fn with_capacity(capacity: usize) -> Self {
        Self {
            state: Default::default(),
            tx: broadcast::channel(capacity.max(1)).0,
        }
    }

    /// N02: Rebuilds the player's current party roster & beacon notices after a social broadcast lag.
    pub(super) fn party_resync_frames(
        &self,
        player: PlayerId,
        reply: &mut Replies<'_>,
    ) -> Vec<Frame> {
        let s = self.lock();
        let Some(team_id) = s.party(player.0) else {
            return Vec::new();
        };
        let Some(t) = s.parties.get(&team_id) else {
            return Vec::new();
        };
        let mut frames = vec![reply.message(
            cmd::MP_TEAM_MEMBER_NOTICE,
            OK,
            &MpTeamMemberNotice {
                status: OK,
                team_id: t.id,
                members: Some(t.roster()),
            },
            false,
        )];
        if let Some(b) = t.projected() {
            frames.push(reply.message(
                cmd::MP_TEAM_BEACON_NOTICE,
                OK,
                &MpTeamBeaconNotice {
                    status: OK,
                    team_id: t.id,
                    beacon: Some(b),
                },
                false,
            ));
        }
        frames
    }
}
#[derive(Default)]
struct State {
    sessions: BTreeMap<u64, (u32, Option<SceneRoom>)>,
    channels: BTreeMap<u64, u32>,
    decorations: BTreeMap<u64, (SceneRoom, FurnitureDetailsInfo, bool)>,
    dungeons: BTreeMap<u64, (u32, u32, ScenePlayer)>,
    parties: BTreeMap<u32, Party>,
    next: u32,
}
#[derive(Clone, Default)]
struct Party {
    cost: (u32, u32),
    id: u32,
    leader: u32,
    name: String,
    mode: MpGameModeInfo,
    min: usize,
    max: u32,
    members: BTreeMap<u32, MpPlayer>,
    invited: BTreeSet<u32>,
    ready: BTreeSet<u32>,
    beacon: Option<MpBeacon>,
    room: Option<SceneRoom>,
    start: Option<i64>,
    run_key: String,
    scores: BTreeMap<u32, u32>,
    objects: BTreeSet<i32>,
    finished: bool,
}
impl Party {
    fn base(&self) -> MpTeamBase {
        MpTeamBase {
            mode_info: Some(self.mode),
            team_id: self.id,
            team_name: self.name.clone(),
            current_members: self.members.len() as u32,
            max_members: self.max,
        }
    }
    fn roster(&self) -> MpTeamMembers {
        MpTeamMembers {
            leader: self.leader,
            members: self.members.clone().into_iter().collect(),
        }
    }
    fn detail(&self) -> MpTeamDetail {
        MpTeamDetail {
            base: Some(self.base()),
            members: Some(self.roster()),
        }
    }
    fn can_start(&self) -> bool {
        self.members.len() >= self.min && self.members.keys().all(|id| self.ready.contains(id))
    }
    fn projected(&self) -> Option<MpBeacon> {
        let mut b = self.beacon.clone()?;
        b.members = self
            .members
            .keys()
            .map(|id| (*id, self.ready.contains(id)))
            .collect();
        b.can_start = self.can_start() && self.start.is_none();
        Some(b)
    }
}
impl State {
    fn targets(&self, allow: impl Fn(u32) -> bool) -> Vec<u64> {
        self.sessions
            .iter()
            .filter_map(|(&sid, &(p, _))| allow(p).then_some(sid))
            .collect()
    }
    fn party(&self, p: u32) -> Option<u32> {
        self.parties
            .iter()
            .find_map(|(&id, t)| t.members.contains_key(&p).then_some(id))
    }
    fn room(&self, sid: u64) -> Option<SceneRoom> {
        self.sessions.get(&sid)?.1
    }
}
impl ChannelHub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|err| err.into_inner())
    }
    pub(super) fn subscribe(&self) -> broadcast::Receiver<Notice> {
        self.tx.subscribe()
    }
    #[cfg(test)]
    pub(super) fn emit_for_test(&self, target: u64, room: Option<SceneRoom>, id: MsgId) {
        self.emit(vec![target], room, id, MpTeamMemberNotice::default());
    }
    #[cfg(test)]
    pub(super) fn seed_party_for_test(&self, player: u32, team_id: u32, leader: u32) {
        let mut s = self.lock();
        let mut members = BTreeMap::new();
        members.insert(player, MpPlayer::default());
        s.parties.insert(
            team_id,
            Party {
                id: team_id,
                leader,
                members,
                ..Party::default()
            },
        );
    }
    fn emit(&self, targets: Vec<u64>, room: Option<SceneRoom>, id: MsgId, msg: impl Message) {
        if !targets.is_empty() {
            let _ = self.tx.send(Notice {
                targets,
                room,
                id,
                bytes: msg.encode_to_vec(),
            });
        }
    }
    fn clear_decoration(&self, s: &mut State, sid: u64) {
        if let Some((scope, item, true)) = s.decorations.remove(&sid) {
            self.emit(
                s.targets(|_| true),
                Some(scope),
                cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE,
                SceneGardenFurnitureRemoveNotice {
                    status: OK,
                    furniture_id: item.furniture_id,
                    item_id: item.furniture_item_id,
                    ..Default::default()
                },
            );
        }
    }

    pub(super) fn plaza_chairs(&self, room: SceneRoom) -> std::collections::BTreeMap<i64, u32> {
        let s = self.lock();
        let mut chairs = std::collections::BTreeMap::new();
        for &(scope, item, placed) in s.decorations.values() {
            if scope == room && placed {
                chairs.insert(item.furniture_id, item.furniture_item_id);
            }
        }
        chairs
    }

    pub(super) fn plaza_snapshot(&self, room: SceneRoom) -> Option<SceneGardenData> {
        let s = self.lock();
        let mut data = SceneGardenData::default();
        for (sid, (scope, item, placed)) in &s.decorations {
            if *scope == room
                && *placed
                && let Some((player_id, _)) = s.sessions.get(sid)
            {
                data.other_player_furniture_info_map.insert(
                    item.furniture_id,
                    SceneGardenOtherPlayerData {
                        player_id: *player_id,
                        furniture_info: Some(*item),
                    },
                );
            }
        }
        (!data.other_player_furniture_info_map.is_empty()).then_some(data)
    }

    pub(super) async fn plaza(
        &self,
        ctx: &WorldContext<'_>,
        input: &Frame,
        reply: &mut Replies<'_>,
    ) -> Result<Option<Frame>> {
        let sid = ctx.connection;
        let Some(room) = self.lock().room(sid).filter(|room| room.is_public_home()) else {
            return Ok(None);
        };
        let id = input.msg_id();
        if id == cmd::HANDING_FURNITURE_REQ {
            let item = input.decode_message::<HandingFurnitureReq>()?.item_id;
            let cat = ctx.mode.catalog()?;
            let valid = cat
                .home_item_row(item)
                .is_some_and(|row| row["is_show"] == true)
                && cat.home_item_type(item).unwrap_or(0) == 0
                && ctx
                    .store
                    .inventory(ctx.player)
                    .await?
                    .stackables
                    .iter()
                    .any(|x| x.item_id == item && x.count > 0);
            let mut s = self.lock();
            let mut rsp = HandingFurnitureRsp {
                status: 3,
                furniture_id: 0,
            };
            if valid && !s.decorations.values().any(|(scope, _, _)| *scope == room) {
                let furniture_id = (1_i64 << 52) + sid as i64;
                s.decorations.insert(
                    sid,
                    (
                        room,
                        FurnitureDetailsInfo {
                            furniture_id,
                            furniture_item_id: item,
                            ..Default::default()
                        },
                        false,
                    ),
                );
                rsp = HandingFurnitureRsp {
                    status: OK,
                    furniture_id,
                };
            }
            return Ok(Some(reply.message(
                cmd::HANDING_FURNITURE_RSP,
                rsp.status,
                &rsp,
                false,
            )));
        }
        let mut s = self.lock();
        let Some((_, held, placed)) = s.decorations.get(&sid).copied() else {
            return Ok(None);
        };
        if id == cmd::PLACE_FURNITURE_REQ {
            let req: PlaceFurnitureReq = input.decode_message()?;
            if req.furniture_id != held.furniture_id
                || req.furniture_item_id != held.furniture_item_id
                || crate::m1::placement(&req).is_err()
            {
                return Ok(None);
            }
            let item = crate::m1::placed(req);
            s.decorations.insert(sid, (room, item, true));
            let details = Some(item);
            self.emit(
                s.targets(|_| true),
                Some(room),
                cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE,
                SceneGardenFurnitureUpdateNotice {
                    status: OK,
                    furniture_info: details,
                },
            );
            return Ok(Some(reply.message(
                cmd::PLACE_FURNITURE_RSP,
                OK,
                &PlaceFurnitureRsp {
                    status: OK,
                    furniture_details_info: details,
                },
                false,
            )));
        }
        if id == cmd::TAKE_OUT_FURNITURE_REQ
            && placed
            && let request = input.decode_message::<TakeOutFurnitureReq>()?
            && request.furniture_id == held.furniture_id
        {
            if request.is_put_in_package {
                self.clear_decoration(&mut s, sid);
            } else {
                // The piece is now in the player's hand. The notice would destroy it there, so
                // only the others get it.
                s.decorations.insert(sid, (room, held, false));
                let mut others = s.targets(|_| true);
                others.retain(|&target| target != sid);
                self.emit(
                    others,
                    Some(room),
                    cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE,
                    SceneGardenFurnitureRemoveNotice {
                        status: OK,
                        furniture_id: held.furniture_id,
                        item_id: held.furniture_item_id,
                        ..Default::default()
                    },
                );
            }
            return Ok(Some(reply.message(
                cmd::TAKE_OUT_FURNITURE_RSP,
                OK,
                &TakeOutFurnitureRsp {
                    status: OK,
                    furniture_id: held.furniture_id,
                },
                false,
            )));
        }
        if id == cmd::TAKE_OUT_HANDING_FURNITURE_REQ
            && !placed
            && input
                .decode_message::<TakeOutHandingFurnitureReq>()?
                .furniture_id
                == held.furniture_id
        {
            self.clear_decoration(&mut s, sid);
            return Ok(Some(reply.message(
                cmd::TAKE_OUT_HANDING_FURNITURE_RSP,
                OK,
                &TakeOutHandingFurnitureRsp {
                    status: OK,
                    furniture_id: held.furniture_id,
                },
                false,
            )));
        }
        Ok(None)
    }

    pub(super) fn beacons(&self, room: SceneRoom) -> Vec<MpBeacon> {
        self.lock()
            .parties
            .values()
            .filter(|t| t.room == Some(room))
            .filter_map(Party::projected)
            .collect()
    }
    fn publish(&self, s: &State, t: &Party) {
        let members = s.targets(|p| t.members.contains_key(&p));
        self.emit(
            members.clone(),
            None,
            cmd::MP_TEAM_MEMBER_NOTICE,
            MpTeamMemberNotice {
                status: OK,
                team_id: t.id,
                members: Some(t.roster()),
            },
        );
        if let Some(b) = t.projected() {
            self.emit(
                members.clone(),
                None,
                cmd::MP_TEAM_BEACON_NOTICE,
                MpTeamBeaconNotice {
                    status: OK,
                    team_id: t.id,
                    beacon: Some(b.clone()),
                },
            );
            self.emit(
                members,
                None,
                cmd::MP_BEACON_CAN_START_NOTICE,
                MpBeaconCanStartNotice {
                    status: OK,
                    team_id: t.id,
                    can_start: b.can_start,
                },
            );
            self.scene_beacon(s, t, b);
        }
    }
    fn scene_beacon(&self, s: &State, t: &Party, b: MpBeacon) {
        if t.room.is_some() {
            let key = b.owner_id;
            self.emit(
                s.targets(|_| true),
                t.room,
                cmd::SCENE_MP_BEACON_NOTICE,
                SceneMpBeaconNotice {
                    status: OK,
                    beacons: [(key, b)].into_iter().collect(),
                },
            );
        }
    }
    fn retract(&self, s: &State, t: &mut Party) {
        if let Some(mut beacon) = t.beacon.take() {
            beacon.status = 0;
            beacon.can_start = false;
            self.scene_beacon(s, t, beacon);
            let members = s.targets(|p| t.members.contains_key(&p));
            self.emit(
                members.clone(),
                None,
                cmd::MP_TEAM_BEACON_NOTICE,
                MpTeamBeaconNotice {
                    status: OK,
                    team_id: t.id,
                    beacon: None,
                },
            );
            self.emit(
                members,
                None,
                cmd::MP_BEACON_CAN_START_NOTICE,
                MpBeaconCanStartNotice {
                    status: OK,
                    team_id: t.id,
                    can_start: false,
                },
            );
        }
        t.room = None;
    }
    fn remove(&self, s: &mut State, p: u32) {
        for t in s.parties.values_mut() {
            t.invited.remove(&p);
        }
        let Some(id) = s.party(p) else { return };
        let mut t = s.parties.remove(&id).unwrap();
        let leaving: Vec<_> = s
            .dungeons
            .iter()
            .filter_map(|(&sid, (party, _, avatar))| {
                (*party == id && (t.leader == p || avatar.player_id == p)).then_some(sid)
            })
            .collect();
        for sid in leaving {
            self.exit_dungeon(s, sid);
        }
        if t.leader == p {
            if t.start.is_some() {
                self.emit(
                    s.targets(|x| t.members.contains_key(&x)),
                    None,
                    cmd::MP_ROOM_DISMISS_NOTICE,
                    MpRoomDismissNotice {
                        status: OK,
                        team_id: t.id,
                    },
                );
            }
            self.retract(s, &mut t);
            self.emit(
                s.targets(|x| t.members.contains_key(&x)),
                None,
                cmd::MP_TEAM_DISMISS_NOTICE,
                MpTeamDismissNotice {
                    status: OK,
                    team_id: id,
                },
            );
        } else {
            t.members.remove(&p);
            t.ready.remove(&p);
            t.scores.remove(&p);
            self.emit(
                s.targets(|x| x == p),
                None,
                cmd::MP_TEAM_DISMISS_NOTICE,
                MpTeamDismissNotice {
                    status: OK,
                    team_id: id,
                },
            );
            self.publish(s, &t);
            s.parties.insert(id, t);
        }
    }
    pub(super) fn leave(&self, sid: u64) {
        let mut s = self.lock();
        self.clear_decoration(&mut s, sid);
        s.channels.remove(&sid);
        self.exit_dungeon(&mut s, sid);
        if let Some((p, _)) = s.sessions.remove(&sid)
            && !s.sessions.values().any(|v| v.0 == p)
        {
            self.remove(&mut s, p);
        }
    }
    fn exit_dungeon(&self, state: &mut State, sid: u64) {
        if let Some((party, dungeon, avatar)) = state.dungeons.remove(&sid) {
            let targets = state
                .dungeons
                .iter()
                .filter_map(|(&other, (p, d, _))| (*p == party && *d == dungeon).then_some(other))
                .collect();
            self.emit(
                targets,
                None,
                cmd::SERVER_SCENE_SYNC_DATA_NOTICE,
                crate::m1::scene_entity(&avatar, SceneActionType::Leave),
            );
        }
    }

    pub(super) fn in_dungeon(&self, p: u32) -> bool {
        self.lock()
            .dungeons
            .values()
            .any(|(_, _, actor)| actor.player_id == p)
    }

    pub(super) fn dungeon(&self, sid: u64, dungeon: u32, avatar: ScenePlayer) {
        self.move_to(sid, None);
        let mut s = self.lock();
        self.exit_dungeon(&mut s, sid);
        let Some(party) = s.party(avatar.player_id) else {
            return;
        };
        for (&other, (p, d, peer)) in &s.dungeons {
            if *p == party && *d == dungeon {
                self.emit(
                    vec![sid],
                    None,
                    cmd::SERVER_SCENE_SYNC_DATA_NOTICE,
                    crate::m1::scene_entity(peer, SceneActionType::Enter),
                );
                self.emit(
                    vec![other],
                    None,
                    cmd::SERVER_SCENE_SYNC_DATA_NOTICE,
                    crate::m1::scene_entity(&avatar, SceneActionType::Enter),
                );
            }
        }
        s.dungeons.insert(sid, (party, dungeon, avatar));
    }

    pub(super) fn dungeon_record(&self, sid: u64, record: PlayerRecorderData) {
        let s = self.lock();
        let Some((party, dungeon, actor)) = s.dungeons.get(&sid) else {
            return;
        };
        if s.party(actor.player_id) != Some(*party) {
            return;
        }
        let targets = s
            .dungeons
            .iter()
            .filter_map(|(&other, (p, d, peer))| {
                (other != sid
                    && p == party
                    && d == dungeon
                    && s.party(peer.player_id) == Some(*party))
                .then_some(other)
            })
            .collect();
        self.emit(
            targets,
            None,
            cmd::PLAYER_SCENE_SYNC_DATA_NOTICE,
            PlayerSceneSyncDataNotice {
                status: OK,
                data: vec![SceneSyncData {
                    player_id: actor.player_id,
                    data: vec![record],
                }],
            },
        );
    }
    fn move_to(&self, sid: u64, room: Option<SceneRoom>) {
        let mut s = self.lock();
        if s.room(sid) != room {
            self.clear_decoration(&mut s, sid);
        }
        if let Some((p, old)) = s.sessions.get_mut(&sid) {
            let id = *p;
            let prev_room = *old;
            *old = room;
            if let Some(team) = s.party(id) {
                let leave_party = prev_room.is_some()
                    && prev_room != room
                    && room.is_some_and(|next| {
                        let t = s.parties.get(&team);
                        t.is_some_and(|party| {
                            party.start.is_none()
                                && (next.scene_id != 9999 || party.room.is_some_and(|r| r != next))
                        })
                    });
                if leave_party {
                    self.remove(&mut s, id);
                } else if let Some(mut t) = s.parties.remove(&team) {
                    if t.room.is_some() && t.room != room {
                        if t.leader == id {
                            self.retract(&s, &mut t);
                        }
                        t.ready.remove(&id);
                        self.publish(&s, &t);
                    }
                    s.parties.insert(team, t);
                }
            }
        }
    }
    pub(super) fn enter(&self, sid: u64, member: &Member, dungeon: bool) {
        self.lock()
            .sessions
            .entry(sid)
            .or_insert((member.player.0, None));
        if !dungeon {
            self.exit_dungeon(&mut self.lock(), sid);
        }
        self.move_to(sid, (!dungeon).then_some(member.room));
    }
    async fn brief(&self, ctx: &WorldContext<'_>, id: u32) -> Result<PlayerBriefInfo> {
        let p = ctx.store.player(PlayerId(id)).await?;
        Ok(PlayerBriefInfo {
            player_id: id,
            player_label: p.label.0,
            nick_name: p.name,
            head: p.head_id,
            level: p.level,
            sign: p.sign,
            sex: p.sex.into(),
            is_online: !self.lock().targets(|x| x == id).is_empty(),
            ..Default::default()
        })
    }
    pub(super) async fn dispatch(
        &self,
        ctx: &WorldContext<'_>,
        input: &Frame,
        key: &str,
        reply: &mut Replies<'_>,
    ) -> Result<Option<Frame>> {
        let id = input.msg_id();
        let response = match id {
            cmd::OTHER_PLAYER_INFO_REQ => cmd::OTHER_PLAYER_INFO_RSP,
            cmd::FRIEND_SEARCH_REQ => cmd::FRIEND_SEARCH_RSP,
            cmd::FRIEND_ADD_REQ => cmd::FRIEND_ADD_RSP,
            cmd::FRIEND_DEL_REQ => cmd::FRIEND_DEL_RSP,
            cmd::FRIEND_BLACK_REQ => cmd::FRIEND_BLACK_RSP,
            cmd::FRIEND_HANDLE_REQ => cmd::FRIEND_HANDLE_RSP,
            cmd::FRIEND_REQ => cmd::FRIEND_RSP,
            cmd::CHANGE_CHAT_CHANNEL_REQ => cmd::CHANGE_CHAT_CHANNEL_RSP,
            cmd::SEND_CHAT_MSG_REQ => cmd::SEND_CHAT_MSG_RSP,
            cmd::PRIVATE_CHAT_MSG_RECORD_REQ => cmd::PRIVATE_CHAT_MSG_RECORD_RSP,
            cmd::UPLOAD_PHOTO_SHARE_REQ => cmd::UPLOAD_PHOTO_SHARE_RSP,
            cmd::OPERATE_PHOTO_SHARE_REQ => cmd::OPERATE_PHOTO_SHARE_RSP,
            cmd::PHOTO_SHARE_SEARCH_REQ => cmd::PHOTO_SHARE_SEARCH_RSP,
            cmd::PHOTO_SHARE_DETAIL_REQ => cmd::PHOTO_SHARE_DETAIL_RSP,
            cmd::MP_TEAM_CREATE_REQ => cmd::MP_TEAM_CREATE_RSP,
            cmd::MP_SWAP_CHARACTER_REQ => cmd::MP_SWAP_CHARACTER_RSP,
            cmd::MP_BEACON_ACTION_REQ => cmd::MP_BEACON_ACTION_RSP,
            cmd::MP_TEAM_GAME_MODE_CHANGE_REQ => cmd::MP_TEAM_GAME_MODE_CHANGE_RSP,
            cmd::MP_TEAM_INFO_REQ => cmd::MP_TEAM_INFO_RSP,
            cmd::MP_GAME_START_REQ => cmd::MP_GAME_START_RSP,
            cmd::MP_TEAM_RENAME_REQ => cmd::MP_TEAM_RENAME_RSP,
            cmd::MP_TEAM_INVITE_REQ => cmd::MP_TEAM_INVITE_RSP,
            cmd::MP_TEAM_JOIN_REQ => cmd::MP_TEAM_JOIN_RSP,
            cmd::MP_TEAM_QUIT_REQ => cmd::MP_TEAM_QUIT_RSP,
            cmd::MP_TEAM_KICK_MEMBER_REQ => cmd::MP_TEAM_KICK_MEMBER_RSP,
            cmd::MP_TEAM_DISMISS_REQ => cmd::MP_TEAM_DISMISS_RSP,
            cmd::MP_BEACON_PLAYER_READY_REQ => cmd::MP_BEACON_PLAYER_READY_RSP,
            cmd::MP_PLAY_ROOM_EVENT_REQ => cmd::MP_PLAY_ROOM_EVENT_RSP,
            cmd::MP_PLAY_ROOM_READY_REQ => cmd::MP_PLAY_ROOM_READY_RSP,
            cmd::MP_PLAY_ROOM_REWARD_INFO_REQ => cmd::MP_PLAY_ROOM_REWARD_INFO_RSP,
            cmd::MP_PLAY_ROOM_EXIT_REQ => cmd::MP_PLAY_ROOM_EXIT_RSP,
            _ => return Ok(None),
        };
        let me = ctx.player.0;
        let now = ctx.clock.unix_millis();
        let db = ctx.store;
        let cat = ctx.mode.catalog()?;
        let fail = |r: &mut Replies<'_>| {
            Some(r.message(
                response,
                FAIL,
                &lh_proto::StatusOnly { status: FAIL },
                false,
            ))
        };
        macro_rules! require {
            ($ok:expr) => {
                if !($ok) {
                    return Ok(fail(reply));
                }
            };
        }
        macro_rules! answer {
            ($msg:expr) => {
                return Ok(Some(reply.message(response, OK, &$msg, false)))
            };
        }
        match id {
            cmd::OTHER_PLAYER_INFO_REQ => {
                let player = input.decode_message::<OtherPlayerInfoReq>()?.player_id;
                if player == 0 || db.player(PlayerId(player)).await.is_err() {
                    return Ok(fail(reply));
                }
                answer!(OtherPlayerInfoRsp {
                    status: OK,
                    other_info: Some(self.brief(ctx, player).await?),
                    friend_status: db.link_status(me, player).await?,
                    ..Default::default()
                });
            }
            cmd::FRIEND_SEARCH_REQ => {
                let r: FriendSearchReq = input.decode_message()?;
                let Some(p) = db.social_search(r.search_args.trim()).await? else {
                    return Ok(fail(reply));
                };
                answer!(FriendSearchRsp {
                    status: OK,
                    data: Some(self.brief(ctx, p).await?),
                    friend_status: db.link_status(me, p).await?
                });
            }
            cmd::FRIEND_ADD_REQ
            | cmd::FRIEND_DEL_REQ
            | cmd::FRIEND_BLACK_REQ
            | cmd::FRIEND_HANDLE_REQ => {
                use lh_store_sqlite::social::FriendAction;
                let (other, op) = match id {
                    cmd::FRIEND_ADD_REQ => (
                        input.decode_message::<FriendAddReq>()?.player_id,
                        FriendAction::Add,
                    ),
                    cmd::FRIEND_DEL_REQ => (
                        input.decode_message::<FriendDelReq>()?.player_id,
                        FriendAction::Delete,
                    ),
                    cmd::FRIEND_BLACK_REQ => {
                        let r: FriendBlackReq = input.decode_message()?;
                        (
                            r.player_id,
                            if r.is_remove {
                                FriendAction::Unblock
                            } else {
                                FriendAction::Block
                            },
                        )
                    }
                    _ => {
                        let r: FriendHandleReq = input.decode_message()?;
                        (
                            r.player_id,
                            if r.is_agree {
                                FriendAction::Accept
                            } else {
                                FriendAction::Decline
                            },
                        )
                    }
                };
                require!(db.friendship(me, other, op).await?);
                let kind = match op {
                    FriendAction::Add => 2,
                    FriendAction::Accept => 1,
                    _ => 3,
                };
                self.emit(
                    self.lock().targets(|p| p == other),
                    None,
                    cmd::FRIEND_HANDLE_NOTICE,
                    FriendHandleNotice {
                        status: OK,
                        r#type: kind,
                        target_player_id: me,
                    },
                );
                let friend_room = self.lock().room(ctx.connection);
                if matches!(op, FriendAction::Accept)
                    && let Some(room) = friend_room
                {
                    use lh_application::ports::{Repository, UnitOfWork};
                    let cmd_ctx = lh_application::ports::CommandContext {
                        dungeon_return: None,
                        scene_entered_at: None,
                        garden_access: lh_application::layout::GardenAccessContext::resolve(
                            ctx.player,
                            Some(room),
                        ),
                        store: db,
                        player: ctx.player,
                        room,
                        request_key: key,
                        catalog: cat,
                        clock: ctx.clock,
                    };
                    let mut tx = db.begin().await?;
                    let delta = lh_application::progress_engine::consume(
                        &mut tx,
                        &cmd_ctx,
                        key,
                        vec![lh_domain::progress_fact::ProgressEvent::FriendAdded],
                    )
                    .await?;
                    tx.commit().await?;
                    let mut dummy = lh_application::ports::HandlerOutput::reply(
                        lh_application::ports::OutboundCommand::message(
                            response,
                            OK,
                            &lh_proto::StatusOnly { status: OK },
                        ),
                    );
                    lh_application::progress_engine::publish(&mut dummy, delta);
                    for notice in dummy.notices {
                        let _ = self.tx.send(Notice {
                            targets: vec![ctx.connection],
                            room: None,
                            id: notice.msg_id,
                            bytes: notice.payload,
                        });
                    }
                }
                answer!(lh_proto::StatusOnly { status: OK });
            }
            cmd::FRIEND_REQ => {
                let kind = input.decode_message::<FriendReq>()?.r#type;
                require!((1..=3).contains(&kind));
                let mut info = Vec::new();
                for p in db.links(me, kind).await? {
                    info.push(FriendBriefInfo {
                        info: Some(self.brief(ctx, p).await?),
                        ..Default::default()
                    });
                }
                answer!(FriendRsp { status: OK, info });
            }
            cmd::CHANGE_CHAT_CHANNEL_REQ => {
                let channel_id = input.decode_message::<ChangeChatChannelReq>()?.channel_id;
                require!(channel_id > 0);
                self.lock().channels.insert(ctx.connection, channel_id);
                answer!(ChangeChatChannelRsp {
                    status: OK,
                    channel_id
                });
            }
            cmd::SEND_CHAT_MSG_REQ => {
                let r: SendChatMsgReq = input.decode_message()?;
                require!(r.text.len() <= 1024 && (!r.text.trim().is_empty() || r.expression != 0));
                let user = db.player(ctx.player).await?;
                let snapshot = db.snapshot(ctx.player).await?;
                let msg = ChatMsgData {
                    player_id: me,
                    name: user.name,
                    head: user.head_id,
                    badge: leader(&snapshot)
                        .and_then(|c| c.appearance.as_ref())
                        .map_or(0, |a| a.badge),
                    avatar_frame: db.main_data_extras(ctx.player).await?.avatar_frame,
                    text: r.text.clone(),
                    expression: r.expression,
                    send_time: now,
                };
                if r.r#type == 2 {
                    require!(
                        db.save_chat(me, r.player_id, msg.encode_to_vec(), key)
                            .await?
                    );
                }
                let s = self.lock();
                let room = s.room(ctx.connection);
                let (mut targets, scope) = match r.r#type {
                    0 if room.is_some() => (s.targets(|_| true), room),
                    1 => {
                        let channel = |sid| s.channels.get(&sid).copied().unwrap_or(1);
                        (
                            s.sessions
                                .keys()
                                .copied()
                                .filter(|sid| channel(*sid) == channel(ctx.connection))
                                .collect(),
                            None,
                        )
                    }
                    2 => (s.targets(|p| p == r.player_id), None),
                    5 => {
                        let Some(team) = s.party(me) else {
                            return Ok(fail(reply));
                        };
                        (s.targets(|p| s.party(p) == Some(team)), None)
                    }
                    7 if user.tags.bits() & lh_domain::PlayerTags::IS_GM != 0 => {
                        (s.targets(|_| true), None)
                    }
                    _ => return Ok(fail(reply)),
                };
                // The notice is for the others. The sender's game draws its own message, with badge,
                // frame and the bubble above the head, as soon as the answer below says OK, and it
                // does not check a notice for its own player id. Sent back, a message would show
                // twice, and a private one would open a talk with oneself.
                // Source: client CN 1.1.12.0, UIChatSystem.SendMessageData (its callback) and
                // UpdateView, ChatSystem.SendEmtion, OnUpdateChatData and ShowChatMessage.
                targets.retain(|&sid| sid != ctx.connection);
                self.emit(
                    targets,
                    scope,
                    cmd::CHAT_MSG_NOTICE,
                    ChatMsgNotice {
                        status: OK,
                        r#type: r.r#type,
                        msg: Some(msg),
                    },
                );
                answer!(SendChatMsgRsp {
                    status: OK,
                    text: r.text
                });
            }
            cmd::PRIVATE_CHAT_MSG_RECORD_REQ => {
                let target = input
                    .decode_message::<PrivateChatMsgRecordReq>()?
                    .target_player_id;
                require!(db.link_status(me, target).await? == 2);
                let msg_record = db
                    .chat_history(me, target)
                    .await?
                    .into_iter()
                    .map(|data| ChatMsgData::decode(data.as_slice()))
                    .collect::<Result<Vec<_>, _>>()?;
                answer!(PrivateChatMsgRecordRsp {
                    status: OK,
                    msg_record
                });
            }
            cmd::UPLOAD_PHOTO_SHARE_REQ => {
                let r: UploadPhotoShareReq = input.decode_message()?;
                let tag_limit = cat
                    .global_config_u32("PhotoWall_Label_Length")
                    .unwrap_or(24) as usize;
                require!(
                    [&r.tag1, &r.tag2, &r.tag3]
                        .iter()
                        .all(|tag| tag.chars().count() <= tag_limit)
                        && !r.file.is_empty()
                        && r.file.len() <= lh_net::INBOUND_PHOTO_UPLOAD_BODY_CAP
                        && r.title.chars().count()
                            <= cat
                                .global_config_u32("PhotoWall_Title_Length")
                                .unwrap_or(60) as usize
                );
                let file_len = r.file.len();
                let recognized_image_header = is_valid_photo_payload(&r.file);
                let user = db.player(ctx.player).await?;
                let snapshot = db.snapshot(ctx.player).await?;
                let inventory = db.inventory(ctx.player).await?;
                let schemes = db.fashion_dye_schemes(ctx.player).await?;
                let (character_id, weapon_id, badge, outfits, outfit_ids) =
                    snapshot_photo_appearance(leader(&snapshot), &inventory, &schemes);
                let mut info = PhotoDetailInfo {
                    character_id,
                    player_id: me,
                    player_label: user.label.0,
                    player_name: user.name,
                    head: user.head_id,
                    upload_time: now / 1000,
                    weapon_id,
                    outfits,
                    badge,
                    title: r.title,
                    tag1: r.tag1,
                    tag2: r.tag2,
                    tag3: r.tag3,
                    camera_param: r.camera_param,
                    outfit_ids,
                    status: 1,
                    ..Default::default()
                };
                let Some(code) = db
                    .upload_photo(
                        me,
                        now,
                        info.encode_to_vec(),
                        r.file.to_vec(),
                        key,
                        cat.global_config_u32("PhotoWall_Share_Num").unwrap_or(10),
                    )
                    .await?
                else {
                    return Ok(fail(reply));
                };
                tracing::info!(
                    code,
                    file_len,
                    recognized_image_header,
                    "photo share uploaded"
                );
                info.code = code;
                answer!(UploadPhotoShareRsp {
                    status: OK,
                    info: Some(info)
                });
            }
            cmd::OPERATE_PHOTO_SHARE_REQ => {
                let r: OperatePhotoShareReq = input.decode_message()?;
                require!(db.mark_photo(me, r.code, r.operate_type, now).await?);
                answer!(OperatePhotoShareRsp {
                    status: OK,
                    code: r.code
                });
            }
            cmd::PHOTO_SHARE_SEARCH_REQ | cmd::PHOTO_SHARE_DETAIL_REQ => {
                let (r, code) = if id == cmd::PHOTO_SHARE_SEARCH_REQ {
                    (input.decode_message::<PhotoShareSearchReq>()?, 0)
                } else {
                    (
                        PhotoShareSearchReq::default(),
                        input.decode_message::<PhotoShareDetailReq>()?.code,
                    )
                };
                require!(id == cmd::PHOTO_SHARE_SEARCH_REQ || code > 0);
                let mut photos = Vec::new();
                for row in db
                    .photos(
                        me,
                        r.search_type,
                        code,
                        now - (now + 28800000).rem_euclid(86400000),
                    )
                    .await?
                {
                    let mut info = PhotoDetailInfo::decode(row.data.as_slice())?;
                    info.code = row.code;
                    info.upload_time = normalize_photo_upload_time_secs(info.upload_time);
                    info.likes_status = row.liked;
                    info.favorite_status = row.saved;
                    info.likes_total = row.likes;
                    info.favorite_total = row.favorites;
                    info.dye_download_total = row.downloads;
                    if (info.player_name.is_empty() || info.player_label == 0)
                        && let Ok(owner) = db.player(PlayerId(info.player_id)).await
                    {
                        if info.player_name.is_empty() {
                            info.player_name = owner.name;
                        }
                        if info.player_label == 0 {
                            info.player_label = owner.label.0;
                        }
                        if info.head == 0 {
                            info.head = owner.head_id;
                        }
                    }
                    if id == cmd::PHOTO_SHARE_DETAIL_REQ {
                        answer!(PhotoShareDetailRsp {
                            status: OK,
                            info: Some(info)
                        });
                    }
                    if !r.text.is_empty()
                        && !match r.text_type {
                            2 => r.text == info.code.to_string(),
                            3 => r.text == info.player_label.to_string(),
                            _ => info.title.contains(&r.text) || info.player_name.contains(&r.text),
                        }
                    {
                        continue;
                    }
                    photos.push(PhotoPreviewInfo {
                        code: row.code,
                        player_label: info.player_label,
                        player_id: info.player_id,
                        player_name: info.player_name,
                        head: info.head,
                        title: info.title,
                        likes_total: row.likes,
                        likes_status: row.liked,
                        status: 1,
                        ..Default::default()
                    });
                }
                require!(id == cmd::PHOTO_SHARE_SEARCH_REQ);
                let total_num = photos.len() as u32;
                let start = r.start_index.saturating_sub(1);
                let end_index = if r.end_index == 0 {
                    total_num
                } else {
                    r.end_index
                }
                .min(start.saturating_add(50))
                .min(total_num);
                let photos = photos
                    .into_iter()
                    .skip(start as usize)
                    .take(end_index.saturating_sub(start) as usize)
                    .collect();
                answer!(PhotoShareSearchRsp {
                    status: OK,
                    photos,
                    total_num,
                    end_index,
                    upload_max_num: cat.global_config_u32("PhotoWall_Share_Num").unwrap_or(10),
                    today_upload_limit: cat
                        .global_config_u32("PhotoWall_Daily_Limit")
                        .unwrap_or(20),
                    ..Default::default()
                });
            }
            _ => {}
        }
        let character_id = match id {
            cmd::MP_TEAM_CREATE_REQ => {
                Some(input.decode_message::<MpTeamCreateReq>()?.character_id)
            }
            cmd::MP_SWAP_CHARACTER_REQ => {
                Some(input.decode_message::<MpSwapCharacterReq>()?.character_id)
            }
            cmd::MP_TEAM_JOIN_REQ => Some(input.decode_message::<MpTeamJoinReq>()?.character_id),
            _ => None,
        };
        if id == cmd::MP_PLAY_ROOM_REWARD_INFO_REQ && !cat.rows("TeamGameplay", "mode").is_empty() {
            // Local policy: count the plays funded by the current GameCoin
            // balance. No separate weekly or multiplier bonus is configured.
            let available = db
                .inventory(ctx.player)
                .await?
                .stackables
                .iter()
                .find(|row| row.item_id == 117)
                .map_or(0, |row| row.count.max(0) as u32);
            answer!(MpPlayRoomRewardInfoRsp {
                status: OK,
                score_day_remain: available,
                score_week_remain: available,
                ..Default::default()
            });
        }
        let mut participant = None;
        if let Some(character_id) = character_id {
            let snap = db.snapshot(ctx.player).await?;
            let actor = snap
                .characters
                .into_iter()
                .find(|c| c.character_id == character_id);
            let Some(actor) = actor else {
                return Ok(fail(reply));
            };
            let gear = db.inventory(ctx.player).await?;
            let refs = gear.gear.iter().map(|g| (g.instance_id, g)).collect();
            let character =
                lh_application::character_projection::project_character(cat, actor, &refs, None)
                    .map_err(|_| anyhow::anyhow!("invalid equipment"))?;
            participant = Some(MpPlayer {
                player_id: me,
                player_info: Some(MpPlayerInfo {
                    character: Some(character),
                }),
                player_brief: Some(self.brief(ctx, me).await?),
            });
        }
        if id == cmd::MP_PLAY_ROOM_EVENT_REQ {
            let events = input.decode_message::<MpPlayRoomEventReq>()?.events;
            let status = if self.play(ctx, events).await? {
                OK
            } else {
                FAIL
            };
            return Ok(Some(reply.message(
                cmd::MP_PLAY_ROOM_EVENT_RSP,
                status,
                &MpPlayRoomEventRsp { status },
                false,
            )));
        }
        let mut s = self.lock();
        let room = s.room(ctx.connection);
        let mine = s.party(me);
        let team_id = match id {
            cmd::MP_TEAM_CREATE_REQ => {
                let r = input.decode_message::<MpTeamCreateReq>()?;
                require!(mine.is_none() && room.is_some() && r.team_name.len() <= 96);
                s.next = s.next.checked_add(1).context("team id overflow")?;
                let mut t = Party {
                    id: s.next,
                    leader: me,
                    name: r.team_name,
                    ..Default::default()
                };
                require!(t.configure(ctx, r.mode_id, r.sub_mode_id));
                t.members.insert(me, participant.take().unwrap());
                t.ready.insert(me);
                let team_detail = Some(t.detail());
                s.parties.insert(t.id, t);
                answer!(MpTeamCreateRsp {
                    status: OK,
                    team_detail
                });
            }
            cmd::MP_TEAM_INFO_REQ => {
                let requested = input.decode_message::<MpTeamInfoReq>()?.team_id;
                if requested == 0 {
                    mine.unwrap_or_default()
                } else {
                    requested
                }
            }
            cmd::MP_TEAM_JOIN_REQ => input.decode_message::<MpTeamJoinReq>()?.team_id,
            cmd::MP_BEACON_PLAYER_READY_REQ => {
                input.decode_message::<MpBeaconPlayerReadyReq>()?.team_id
            }
            _ => mine.unwrap_or_default(),
        };
        let Some(mut team) = s.parties.get(&team_id).cloned() else {
            return Ok(fail(reply));
        };
        let leader = team.leader == me;
        let targets = s.targets(|p| team.members.contains_key(&p));
        let publish = |s: &mut State, t: Party| {
            self.publish(s, &t);
            s.parties.insert(t.id, t);
        };
        match id {
            cmd::MP_TEAM_INFO_REQ => {
                require!(
                    mine == Some(team_id)
                        || team.invited.contains(&me)
                        || team.room.is_some() && team.room == room
                );
                answer!(MpTeamInfoRsp {
                    status: OK,
                    team_detail: Some(team.detail())
                });
            }
            cmd::MP_TEAM_INVITE_REQ => {
                let target = input.decode_message::<MpTeamInviteReq>()?.target_id;
                let recipient = s.targets(|p| p == target);
                require!(
                    leader
                        && team.start.is_none()
                        && !recipient.is_empty()
                        && s.party(target).is_none()
                );
                team.invited.insert(target);
                self.emit(
                    recipient,
                    None,
                    cmd::MP_TEAM_INVITE_NOTICE,
                    MpTeamInviteNotice {
                        status: OK,
                        inviter: me,
                        team_base: Some(team.base()),
                    },
                );
                s.parties.insert(team_id, team);
                answer!(MpTeamInviteRsp { status: OK });
            }
            cmd::MP_TEAM_JOIN_REQ => {
                require!(
                    mine.is_none()
                        && team.start.is_none()
                        && team.members.len() < team.max as usize
                        && (team.invited.remove(&me) || team.room.is_some() && team.room == room)
                );
                team.members.insert(me, participant.unwrap());
                let team_detail = Some(team.detail());
                publish(&mut s, team);
                answer!(MpTeamJoinRsp {
                    status: OK,
                    team_detail
                });
            }
            cmd::MP_TEAM_QUIT_REQ | cmd::MP_TEAM_DISMISS_REQ => {
                require!(id != cmd::MP_TEAM_DISMISS_REQ || leader);
                self.remove(&mut s, me);
                if id == cmd::MP_TEAM_DISMISS_REQ {
                    answer!(MpTeamDismissRsp { status: OK });
                }
                answer!(MpTeamQuitRsp {
                    status: OK,
                    team_id
                });
            }
            cmd::MP_TEAM_KICK_MEMBER_REQ => {
                let target_id = input.decode_message::<MpTeamKickMemberReq>()?.target_id;
                require!(leader && target_id != me && team.members.contains_key(&target_id));
                self.remove(&mut s, target_id);
                self.emit(
                    s.targets(|p| p == target_id),
                    None,
                    cmd::MP_TEAM_PLAYER_KICKED_NOTICE,
                    MpTeamPlayerKickedNotice {
                        status: OK,
                        team_id,
                    },
                );
                answer!(MpTeamKickMemberRsp {
                    status: OK,
                    target_id
                });
            }
            cmd::MP_SWAP_CHARACTER_REQ => {
                require!(team.start.is_none());
                let actor = participant.unwrap();
                let new_info = actor.player_info.clone();
                team.members.insert(me, actor);
                publish(&mut s, team);
                answer!(MpSwapCharacterRsp {
                    status: OK,
                    new_info
                });
            }
            cmd::MP_BEACON_ACTION_REQ => {
                let r = input.decode_message::<MpBeaconActionReq>()?;
                let Some(scope) = room else {
                    tracing::warn!(
                        player_id = me,
                        team_id,
                        beacon_action = r.action,
                        reason = "player not in a room",
                        "mp_beacon_action rejected"
                    );
                    return Ok(fail(reply));
                };
                require!(leader && scope.scene_id == 9999 && team.start.is_none());
                match r.action {
                    1 if r.position.is_some() => {
                        team.room = Some(scope);
                        team.beacon = Some(MpBeacon {
                            owner_id: me,
                            name: team.name.clone(),
                            status: 1,
                            position: r.position,
                            rotation: r.rotation,
                            scene_id: scope.scene_id,
                            channel_label: scope.channel_id,
                            mode_info: Some(team.mode),
                            ..Default::default()
                        });
                    }
                    2 if team.beacon.is_some() && (team.room.is_none() || team.room == room) => {
                        let b = team.beacon.as_mut().unwrap();
                        if r.position.is_some() {
                            b.position = r.position;
                        }
                        if r.rotation.is_some() {
                            b.rotation = r.rotation;
                        }
                        b.status = 2;
                    }
                    3 if team.beacon.is_some() => {
                        self.retract(&s, &mut team);
                        team.ready.retain(|id| *id == me);
                    }
                    4 if team.beacon.is_some() => team.beacon.as_mut().unwrap().status = 3,
                    _ => {
                        tracing::warn!(
                            player_id = me,
                            team_id,
                            beacon_action = r.action,
                            has_beacon = team.beacon.is_some(),
                            has_pos = r.position.is_some(),
                            reason = "invalid beacon action state",
                            "mp_beacon_action rejected"
                        );
                        return Ok(fail(reply));
                    }
                }
                let beacon = team.projected();
                publish(&mut s, team);
                answer!(MpBeaconActionRsp {
                    status: OK,
                    beacon,
                    team_id
                });
            }
            cmd::MP_TEAM_GAME_MODE_CHANGE_REQ => {
                let r = input.decode_message::<MpTeamGameModeChangeReq>()?;
                require!(
                    leader && team.start.is_none() && team.configure(ctx, r.mode_id, r.sub_mode_id)
                );
                if let Some(b) = team.beacon.as_mut() {
                    b.mode_info = Some(team.mode);
                }
                let game_mode = Some(team.mode);
                self.emit(
                    targets,
                    None,
                    cmd::MP_TEAM_GAME_MODE_CHANGE_NOTICE,
                    MpTeamGameModeChangeNotice {
                        status: OK,
                        team_id,
                        game_mode,
                    },
                );
                publish(&mut s, team);
                answer!(MpTeamGameModeChangeRsp {
                    status: OK,
                    team_id,
                    game_mode
                });
            }
            cmd::MP_TEAM_RENAME_REQ => {
                let new_name = input.decode_message::<MpTeamRenameReq>()?.new_name;
                require!(leader && !new_name.trim().is_empty() && new_name.len() <= 96);
                team.name.clone_from(&new_name);
                if let Some(b) = team.beacon.as_mut() {
                    b.name.clone_from(&new_name);
                }
                self.emit(
                    targets,
                    None,
                    cmd::MP_TEAM_RENAME_NOTICE,
                    MpTeamRenameNotice {
                        status: OK,
                        team_id,
                        team_name: new_name.clone(),
                    },
                );
                publish(&mut s, team);
                answer!(MpTeamRenameRsp {
                    status: OK,
                    team_id,
                    new_name
                });
            }
            cmd::MP_BEACON_PLAYER_READY_REQ | cmd::MP_PLAY_ROOM_READY_REQ => {
                require!(
                    mine == Some(team_id)
                        && team.room.is_some()
                        && team.room == room
                        && !team.finished
                );
                let ready = if id == cmd::MP_BEACON_PLAYER_READY_REQ {
                    input.decode_message::<MpBeaconPlayerReadyReq>()?.is_ready
                } else {
                    input.decode_message::<MpPlayRoomReadyReq>()?.ready
                };
                if ready {
                    team.ready.insert(me);
                } else {
                    team.ready.remove(&me);
                }
                publish(&mut s, team);
                if id == cmd::MP_BEACON_PLAYER_READY_REQ {
                    answer!(MpBeaconPlayerReadyRsp { status: OK });
                }
                answer!(MpPlayRoomReadyRsp { status: OK });
            }
            cmd::MP_GAME_START_REQ => {
                require!(
                    leader
                        && team.can_start()
                        && team.room.is_some()
                        && team.room == room
                        && team.start.is_none()
                        && team
                            .members
                            .keys()
                            .all(|p| s.sessions.values().any(|v| v.0 == *p && v.1 == room))
                );
                team.start = Some(now);
                team.run_key = format!("mp:{key}:{team_id}");
                if let Some(b) = team.beacon.as_mut() {
                    b.status = 4;
                }
                self.emit(
                    vec![ctx.connection],
                    room,
                    cmd::MP_ROOM_ASSIGN_HOST_NOTICE,
                    MpRoomAssignHostNotice {
                        status: OK,
                        room_id: team_id,
                    },
                );
                self.emit(
                    targets,
                    room,
                    cmd::MP_ROOM_ENTER_NOTICE,
                    MpRoomEnterNotice {
                        status: OK,
                        game_mode_info: Some(team.mode),
                        room_info: Some(MpPlayRoomInfo {
                            is_ready: true,
                            game_start_time: now,
                            destroy_object: (team.mode.game_mode == 1).then(Default::default),
                            magic_platform: (team.mode.game_mode == 2).then(Default::default),
                            ..Default::default()
                        }),
                    },
                );
                publish(&mut s, team);
                answer!(MpGameStartRsp {
                    status: OK,
                    team_id
                });
            }
            cmd::MP_PLAY_ROOM_EXIT_REQ => {
                require!(team.start.is_some());
                self.emit(
                    targets,
                    None,
                    cmd::MP_PLAY_ROOM_EXIT_NOTICE,
                    MpPlayRoomExitNotice {
                        status: OK,
                        team_id,
                        player_id: me,
                    },
                );
                self.remove(&mut s, me);
                answer!(MpPlayRoomExitRsp {
                    status: OK,
                    team_id
                });
            }
            _ => Ok(fail(reply)),
        }
    }

    async fn play(&self, ctx: &WorldContext<'_>, mut events: Vec<MpPlayRoomEvent>) -> Result<bool> {
        let me = ctx.player.0;
        let now = ctx.clock.unix_millis();
        let (team, targets, previous) = {
            let mut state = self.lock();
            let Some(id) = state.party(me) else {
                return Ok(false);
            };
            let mut team = state.parties[&id].clone();
            if team.finished
                || team.start.is_none()
                || team.room.is_none()
                || team.room != state.room(ctx.connection)
                || events.is_empty()
            {
                return Ok(false);
            }
            let previous = team.clone();
            for event in &mut events {
                if team.finished {
                    return Ok(false);
                }
                if event.player_id != 0 && event.player_id != me {
                    return Ok(false);
                }
                event.player_id = me;
                event.play_mode = team.mode.game_mode;
                event.game_start_time = team.start.unwrap_or_default();
                match event.event_type {
                    1 => {}
                    2 if team.leader == me => {}
                    3 if team.leader == me && !team.objects.is_empty() => team.finished = true,
                    4 if team.mode.game_mode == 1
                        && event.id >= 0
                        && team.objects.insert(event.id) =>
                    {
                        let score = team.scores.entry(me).or_default();
                        *score += 1;
                        event.count = *score;
                    }
                    5..=11 if team.mode.game_mode == 2 => {
                        if event.event_type == 5 && team.objects.insert(event.id) {
                            *team.scores.entry(me).or_default() += 1;
                        }
                    }
                    _ => return Ok(false),
                }
            }
            let targets = state.targets(|p| team.members.contains_key(&p));
            state.parties.insert(id, team.clone());
            (team, targets, previous)
        };
        if team.finished {
            let payouts = lh_application::settlement::finish_party(
                ctx.store,
                ctx.mode.catalog()?,
                &team.members.keys().copied().collect::<Vec<_>>(),
                team.cost,
                &team.run_key,
            )
            .await;
            let Ok(payouts) = payouts else {
                if let Some(t) = self.lock().parties.get_mut(&team.id) {
                    t.finished = false;
                    t.scores = previous.scores;
                    t.objects = previous.objects;
                }
                return Ok(false);
            };
            let mut rank = MpPlayRoomRankInfo::default();
            for &player_id in team.members.keys() {
                let count = team.scores.get(&player_id).copied().unwrap_or_default();
                if team.mode.game_mode == 1 {
                    rank.destroy_object
                        .push(MpPlayRoomRankDestroyObject { player_id, count });
                } else {
                    rank.magic_platform.push(MpPlayRoomRankMagicPlatform {
                        player_id,
                        time: now - team.start.unwrap_or(now),
                    });
                }
            }
            rank.destroy_object
                .sort_by_key(|row| std::cmp::Reverse(row.count));
            for (p, rewards, items) in payouts {
                let dest = self.lock().targets(|x| x == p);
                self.emit(
                    dest.clone(),
                    team.room,
                    cmd::MP_PLAY_ROOM_SETTLEMENT_NOTICE,
                    MpPlayRoomSettlementNotice {
                        status: OK,
                        rank: Some(rank.clone()),
                        gameplay_id: team.mode.gameplay_id,
                        play_mode: team.mode.game_mode,
                        rewards,
                        total_consume_time: now - team.start.unwrap_or(now),
                        ..Default::default()
                    },
                );
                self.emit(
                    dest,
                    None,
                    cmd::PACK_NOTICE,
                    PackNotice {
                        status: OK,
                        items,
                        ..Default::default()
                    },
                );
            }
        }
        self.emit(
            targets,
            team.room,
            cmd::MP_PLAY_ROOM_EVENT_NOTICE,
            MpPlayRoomEventNotice { status: OK, events },
        );
        Ok(true)
    }
}

impl Party {
    fn configure(&mut self, ctx: &WorldContext<'_>, mode_id: u32, sub_mode_id: u32) -> bool {
        let Ok(catalog) = ctx.mode.catalog() else {
            return false;
        };
        let Some(row) = catalog.row("TeamGameplay", "mode", mode_id) else {
            return false;
        };
        let Some(entry) = row["mode_items"]
            .as_array()
            .and_then(|items| items.iter().find(|e| e["sub_mode_id"] == sub_mode_id))
        else {
            return false;
        };
        let Some(map) = catalog.row("TeamGameplay", "sub_mode", sub_mode_id) else {
            return false;
        };
        self.mode = MpGameModeInfo {
            mode_id,
            sub_mode_id,
            game_mode: entry["new_play_mode"].as_i64().unwrap_or_default() as i32,
            gameplay_id: map["sub_mode_items"][0]["index"]
                .as_u64()
                .unwrap_or_default() as u32,
        };
        self.max = entry["player_max"].as_u64().unwrap_or_default() as u32;
        self.min = ctx.mode.min_players_override.map_or_else(
            || entry["player_min"].as_u64().unwrap_or_default() as usize,
            |n| n as usize,
        );
        self.cost = (
            entry["room_cost"][0].as_u64().unwrap_or_default() as u32,
            entry["room_cost"][1].as_u64().unwrap_or_default() as u32,
        );
        self.min > 0
            && self.max as usize >= self.min
            && self.max as usize >= self.members.len()
            && self.mode.gameplay_id != 0
            && self.cost.0 != 0
            && self.cost.1 != 0
    }
}

pub(crate) fn is_valid_photo_payload(bytes: &[u8]) -> bool {
    (bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
}

pub(crate) const fn normalize_photo_upload_time_secs(ts: i64) -> i64 {
    if ts.abs() >= 100_000_000_000 {
        ts / 1000
    } else {
        ts
    }
}

/// The character others see the player as: the first of the team in use.
fn leader(snapshot: &lh_application::state::Snapshot) -> Option<&lh_application::state::Character> {
    snapshot
        .active_team
        .as_ref()
        .and_then(|team| team.character_ids.first())
        .and_then(|cid| snapshot.characters.iter().find(|c| c.character_id == *cid))
        .or_else(|| snapshot.characters.first())
}

fn snapshot_photo_appearance(
    leader: Option<&lh_application::state::Character>,
    inventory: &lh_application::state::Inventory,
    schemes: &lh_application::state::FashionDyeSchemes,
) -> (u32, u32, u32, Vec<PhotoShareOutfit>, Vec<u32>) {
    let Some(c) = leader else {
        return (0, 0, 0, Vec::new(), Vec::new());
    };
    let badge = c.appearance.as_ref().map_or(0, |a| a.badge);
    let weapon_id = c
        .equipment
        .iter()
        .find(|p| p.preset_index == c.in_use_equipment_preset_idx)
        .or_else(|| c.equipment.first())
        .and_then(|p| p.weapon_instance_id)
        .and_then(|wid| inventory.gear.iter().find(|g| g.instance_id == wid))
        .map_or(0, |g| g.config_id);
    let mut outfits = Vec::new();
    let mut outfit_ids = Vec::new();
    if let Some(o) = c
        .outfits
        .iter()
        .find(|o| o.preset_index == c.in_use_outfit_preset_idx)
        .or_else(|| c.outfits.first())
    {
        for (outfit_id, dye_idx) in [
            (o.hat, o.hat_dye),
            (o.hair, o.hair_dye),
            (o.clothes, o.clothes_dye),
            (o.ornament, o.ornament_dye),
            (o.pend_top, o.pend_top_dye),
            (o.pend_chest, o.pend_chest_dye),
            (o.pend_pelvis, o.pend_pelvis_dye),
            (o.pend_up_face, o.pend_up_face_dye),
            (o.pend_down_face, o.pend_down_face_dye),
            (o.pend_left_hand, o.pend_left_hand_dye),
            (o.pend_right_hand, o.pend_right_hand_dye),
            (o.pend_left_foot, o.pend_left_foot_dye),
            (o.pend_right_foot, o.pend_right_foot_dye),
        ] {
            if outfit_id == 0 {
                continue;
            }
            let dye_schemes = schemes.get(&outfit_id).and_then(|rows| {
                rows.iter()
                    .find(|s| s.scheme_index == dye_idx && s.is_unlocked)
                    .map(lh_application::character_projection::dye_scheme_to_wire)
            });
            outfits.push(PhotoShareOutfit {
                outfit_id,
                dye_schemes,
            });
            if !outfit_ids.contains(&outfit_id) {
                outfit_ids.push(outfit_id);
            }
        }
    }
    (c.character_id, weapon_id, badge, outfits, outfit_ids)
}
