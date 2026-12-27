use crate::MutationEffect;
use lh_domain::{Profile, Sign};
use lh_types::{PlayerId, PlayerLabel};
use std::{collections::BTreeSet, future::Future};

pub use lh_types::UidRandom;

pub struct OsUidRandom;

impl UidRandom for OsUidRandom {
    fn next_u32(&mut self) -> Result<u32, lh_types::UidAllocationError> {
        getrandom::u32().map_err(|_| lh_types::UidAllocationError::EntropyUnavailable)
    }
}

pub trait Clock: Sync {
    fn unix_millis(&self) -> i64;
    fn combat_tick(&self) -> lh_types::CombatTick {
        lh_types::CombatTick {
            clock_id: 0,
            millis: self.unix_millis().max(0) as u64,
        }
    }
    fn unix_seconds(&self) -> i64 {
        self.unix_millis().div_euclid(1_000)
    }
    fn client_millis(&self) -> i64 {
        self.unix_millis()
    }
    fn client_deadline_ms(&self, deadline_ms: i64) -> i64 {
        if deadline_ms <= 0 {
            return deadline_ms;
        }
        deadline_ms
            .saturating_add(self.client_millis().saturating_sub(self.unix_millis()))
            .max(0)
    }
    fn client_deadline(&self, deadline_secs: i64) -> i64 {
        self.client_deadline_ms(deadline_secs.saturating_mul(1_000))
            .div_euclid(1_000)
    }
}

pub trait CatalogProvider: Sync {
    fn forbidden_labels(&self) -> &BTreeSet<PlayerLabel>;
}

impl CatalogProvider for lh_catalog::Catalog {
    fn forbidden_labels(&self) -> &BTreeSet<PlayerLabel> {
        self.forbidden_labels()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("player was not found")]
    MissingPlayer,
    #[error("the requested configuration or character was not found")]
    MissingConfig,
    #[error("the canonical account is already present")]
    AlreadyImported,
    #[error("request key was reused with a different command")]
    IdempotencyConflict,
    #[error("the requested furniture inventory is unavailable")]
    InsufficientFurniture,
    #[error("garden placement conflicts with existing state")]
    PlacementConflict,
    #[error("garden decoration limit reached")]
    FurnitureLimit,
    #[error("invalid scene request")]
    InvalidSceneRequest,
    #[error("scene seat is already occupied")]
    SeatTaken,
    #[error("persistence operation failed")]
    Backend(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Adapter-owned request metadata and payload. Identity comes from the verified
/// session through CommandContext, independently of this frame.
pub struct InboundCommand<'a> {
    pub msg_id: lh_types::MsgId,
    pub packet_id: u32,
    pub cs_seq_id: u32,
    pub payload: &'a [u8],
}

pub type CatalogView<'a> = &'a lh_catalog::Catalog;

pub struct CommandContext<'a, S: UnitOfWork> {
    pub player: PlayerId,
    pub room: lh_domain::scene::SceneRoom,
    pub scene_entered_at: Option<i64>,
    pub garden_access: crate::layout::GardenAccessContext,
    pub request_key: &'a str,
    pub dungeon_return: Option<crate::handlers::combat_and_dungeon::DungeonReturnPoint>,
    pub catalog: CatalogView<'a>,
    pub clock: &'a dyn Clock,
    pub store: &'a S,
}

pub struct OutboundCommand {
    pub msg_id: lh_types::MsgId,
    pub status: i32,
    pub payload: Vec<u8>,
}

impl OutboundCommand {
    pub fn message(msg_id: lh_types::MsgId, status: i32, payload: &impl prost::Message) -> Self {
        Self {
            msg_id,
            status,
            payload: payload.encode_to_vec(),
        }
    }
}

pub struct HandlerOutput {
    pub reply: OutboundCommand,
    pub notices: Vec<OutboundCommand>,
    pub progress_facts: Vec<lh_domain::progress_fact::ProgressFact>,
    pub dungeon_exit: Option<DungeonExitProjection>,
}

pub struct DungeonExitProjection {
    pub point: Option<crate::handlers::combat_and_dungeon::DungeonReturnPoint>,
}

impl HandlerOutput {
    pub fn record_progress<S: UnitOfWork>(
        &mut self,
        ctx: &CommandContext<'_, S>,
        event: lh_domain::progress_fact::ProgressEvent,
    ) {
        self.progress_facts
            .push(lh_domain::progress_fact::ProgressFact {
                player: ctx.player,
                action: ctx.request_key.to_owned(),
                event,
            });
    }

    pub fn reply(reply: OutboundCommand) -> Self {
        Self {
            reply,
            notices: Vec::new(),
            progress_facts: Vec::new(),
            dungeon_exit: None,
        }
    }
}

pub trait NoticeSink {
    fn push_notice(&mut self, msg_id: lh_types::MsgId, payload: Vec<u8>);
}

impl NoticeSink for HandlerOutput {
    fn push_notice(&mut self, msg_id: lh_types::MsgId, payload: Vec<u8>) {
        self.notices.push(OutboundCommand {
            msg_id,
            status: lh_proto::pb::StatusCode::Ok as i32,
            payload,
        });
    }
}

pub trait SubsystemHandler<S: UnitOfWork>: Sync {
    const REQUESTS: &'static [lh_types::MsgId];
    fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> impl Future<Output = Result<HandlerOutput, crate::ServiceError>> + Send;
}

pub trait UnitOfWork: Sync {
    type Transaction<'a>: Repository + Send
    where
        Self: 'a;

    fn begin(&self) -> impl Future<Output = Result<Self::Transaction<'_>, StoreError>> + Send;
}

pub trait Repository: Sized + Send {
    fn occupied_labels(
        &mut self,
    ) -> impl Future<Output = Result<BTreeSet<PlayerLabel>, StoreError>> + Send;
    /// A label collision is retriable. Other integrity violations are errors.
    fn insert_profile(
        &mut self,
        profile: &Profile,
        account_type: u32,
        sdk_uid: &str,
        utc: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
    fn claim(
        &mut self,
        player: PlayerId,
        key: &str,
        command: &str,
        payload: &[u8],
    ) -> impl Future<Output = Result<MutationEffect, StoreError>> + Send;
    fn update_sign(
        &mut self,
        player: PlayerId,
        sign: &Sign,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn edit_layout(
        &mut self,
        player: PlayerId,
        key: &str,
        edit: crate::layout::LayoutEdit,
        rules: &dyn crate::layout::FurnitureRules,
    ) -> impl Future<Output = Result<crate::layout::LayoutChange, StoreError>> + Send;
    fn replay_hand_id(
        &mut self,
        player: PlayerId,
        key: &str,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;
    fn commit(self) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn rollback(self) -> impl Future<Output = Result<(), StoreError>> + Send;
}
