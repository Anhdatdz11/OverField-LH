use super::{Binding, Subsystem};
use anyhow::Result;
use futures_util::future::BoxFuture;
use lh_application::{
    handlers::life_and_crafting::LifeAndCrafting,
    ports::{CommandContext, HandlerOutput, InboundCommand, SubsystemHandler},
};
use lh_store_sqlite::SqliteStore;

fn handle<'a>(
    ctx: &'a CommandContext<'a, SqliteStore>,
    frame: &'a InboundCommand<'a>,
) -> BoxFuture<'a, Result<HandlerOutput>> {
    Box::pin(async move { Ok(LifeAndCrafting.handle(ctx, frame).await?) })
}

pub(super) const REGISTRATION: Binding = Binding {
    subsystem: Subsystem::LifeAndCrafting,
    requests: <LifeAndCrafting as SubsystemHandler<SqliteStore>>::REQUESTS,
    handler: Some(handle),
};
