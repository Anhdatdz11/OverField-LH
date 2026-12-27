use lh_domain::scene::{SceneRoom, SceneSeat};
use lh_proto::pb;
use lh_types::PlayerId;
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::{mpsc, oneshot},
    time::Instant,
};
use tokio_util::sync::CancellationToken;

const RECONNECT_GRACE: Duration = Duration::from_secs(15);
const MAX_TICKETS: usize = 256;

#[derive(Clone, Copy, Default)]
pub(super) struct Counters {
    pub packet: u32,
    pub cs: u32,
    pub sc: u32,
}

#[derive(Clone)]
pub(super) struct Member {
    pub player: PlayerId,
    pub room: SceneRoom,
    pub avatar: Option<pb::ScenePlayer>,
    pub seat: Option<SceneSeat>,
}

pub(super) struct Resume {
    pub member: Member,
    pub counters: Counters,
    pub namespace: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum SeatResult {
    Applied,
    Taken,
    OtherSeat,
    Lost,
}

enum Operation {
    Enter(u64, Box<Member>, oneshot::Sender<()>),
    Claim(u64, PlayerId, CancellationToken, oneshot::Sender<()>),
    Peers(u64, SceneRoom, oneshot::Sender<Vec<Member>>),
    Location(PlayerId, oneshot::Sender<Option<SceneRoom>>),
    Sit(u64, SceneSeat, bool, oneshot::Sender<SeatResult>),
    Leave(u64, Option<(Counters, String)>, oneshot::Sender<()>),
    Resume(
        u64,
        PlayerId,
        u32,
        CancellationToken,
        oneshot::Sender<Option<Resume>>,
    ),
}

#[derive(Clone)]
pub(super) struct Directory(mpsc::Sender<Operation>);

impl Directory {
    pub(super) fn start() -> (Self, tokio::task::JoinHandle<()>) {
        let (send, mut receive) = mpsc::channel(256);
        let task = tokio::spawn(async move {
            let mut live = BTreeMap::<u64, Member>::new();
            // Login owns the account even before the first scene is installed.
            let mut owners = BTreeMap::<PlayerId, (u64, CancellationToken)>::new();
            let mut handoffs = BTreeMap::<u64, oneshot::Sender<()>>::new();
            let mut tickets = BTreeMap::<PlayerId, (Instant, Resume)>::new();
            while let Some(op) = receive.recv().await {
                let now = Instant::now();
                tickets.retain(|_, (until, _)| *until > now);
                match op {
                    Operation::Enter(id, member, reply) => {
                        tickets.remove(&member.player);
                        live.insert(id, *member);
                        let _ = reply.send(());
                    }
                    Operation::Claim(id, player, kick, reply) => {
                        tickets.remove(&player);
                        if let Some((old, cancel)) = owners.insert(player, (id, kick))
                            && old != id
                        {
                            // Never await cleanup in the actor. Concurrent claims form a
                            // chain, each released only by the predecessor's Leave.
                            cancel.cancel();
                            handoffs.insert(old, reply);
                        } else {
                            let _ = reply.send(());
                        }
                    }
                    Operation::Peers(id, room, reply) => {
                        let peers = live
                            .iter()
                            .filter(|(other, member)| **other != id && member.room == room)
                            .map(|(_, member)| member.clone())
                            .collect();
                        let _ = reply.send(peers);
                    }
                    Operation::Location(player, reply) => {
                        let room = live
                            .values()
                            .rev()
                            .find(|member| member.player == player)
                            .map(|member| member.room);
                        let _ = reply.send(room);
                    }
                    Operation::Sit(id, seat, sit, reply) => {
                        let result = match live.get(&id) {
                            None => SeatResult::Lost,
                            Some(session)
                                if session.seat.is_some() && session.seat != Some(seat) =>
                            {
                                SeatResult::OtherSeat
                            }
                            Some(session)
                                if sit
                                    && live.iter().any(|(other, peer)| {
                                        *other != id
                                            && peer.room == session.room
                                            && peer.seat == Some(seat)
                                    }) =>
                            {
                                SeatResult::Taken
                            }
                            Some(_) => {
                                live.get_mut(&id).expect("session exists").seat =
                                    sit.then_some(seat);
                                SeatResult::Applied
                            }
                        };
                        let _ = reply.send(result);
                    }
                    Operation::Leave(id, counters, reply) => {
                        owners.retain(|_, (owner, _)| *owner != id);
                        let successor = handoffs.remove(&id);
                        if let Some(mut member) = live.remove(&id)
                            && successor.is_none()
                            && let Some((counters, namespace)) = counters
                        {
                            member.seat = None;
                            if tickets.len() >= MAX_TICKETS
                                && let Some(oldest) = tickets
                                    .iter()
                                    .min_by_key(|(_, entry)| entry.0)
                                    .map(|(player, _)| *player)
                            {
                                tickets.remove(&oldest);
                            }
                            tickets.insert(
                                member.player,
                                (
                                    now + RECONNECT_GRACE,
                                    Resume {
                                        member,
                                        counters,
                                        namespace,
                                    },
                                ),
                            );
                        }
                        if let Some(ready) = successor {
                            let _ = ready.send(());
                        }
                        let _ = reply.send(());
                    }
                    Operation::Resume(id, player, packet, kick, reply) => {
                        let allowed = !owners.contains_key(&player)
                            && tickets.get(&player).is_some_and(|(_, saved)| {
                                saved.counters.packet.checked_add(1) == Some(packet)
                            });
                        let resumed = if allowed {
                            tickets.remove(&player).map(|(_, saved)| {
                                owners.insert(player, (id, kick));
                                live.insert(id, saved.member.clone());
                                saved
                            })
                        } else {
                            None
                        };
                        let _ = reply.send(resumed);
                    }
                }
            }
        });
        (Self(send), task)
    }

    async fn call<T>(
        &self,
        request: impl FnOnce(oneshot::Sender<T>) -> Operation,
    ) -> anyhow::Result<T> {
        let (send, receive) = oneshot::channel();
        self.0
            .send(request(send))
            .await
            .map_err(|_| anyhow::anyhow!("scene directory stopped"))?;
        Ok(receive.await?)
    }

    pub(super) async fn enter(&self, id: u64, member: Member) -> anyhow::Result<()> {
        self.call(|reply| Operation::Enter(id, Box::new(member), reply))
            .await
    }

    pub(super) async fn claim(
        &self,
        id: u64,
        player: PlayerId,
        kick: CancellationToken,
    ) -> anyhow::Result<()> {
        self.call(|reply| Operation::Claim(id, player, kick, reply))
            .await
    }

    pub(super) async fn peers(&self, id: u64, room: SceneRoom) -> anyhow::Result<Vec<Member>> {
        self.call(|reply| Operation::Peers(id, room, reply)).await
    }

    pub(super) async fn location(&self, player: PlayerId) -> anyhow::Result<Option<SceneRoom>> {
        self.call(|reply| Operation::Location(player, reply)).await
    }

    pub(super) async fn sit(
        &self,
        id: u64,
        seat: SceneSeat,
        sit: bool,
    ) -> anyhow::Result<SeatResult> {
        self.call(|reply| Operation::Sit(id, seat, sit, reply))
            .await
    }

    pub(super) async fn leave(
        &self,
        id: u64,
        counters: Option<(Counters, String)>,
    ) -> anyhow::Result<()> {
        self.call(|reply| Operation::Leave(id, counters, reply))
            .await
    }

    pub(super) async fn resume(
        &self,
        id: u64,
        player: PlayerId,
        packet: u32,
        kick: CancellationToken,
    ) -> anyhow::Result<Option<Resume>> {
        self.call(|reply| Operation::Resume(id, player, packet, kick, reply))
            .await
    }
}
