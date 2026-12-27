use super::{Binding, Subsystem};
use anyhow::Result;
use futures_util::future::BoxFuture;
use lh_application::{
    handlers::garden_and_housing::GardenAndHousing,
    ports::{CommandContext, HandlerOutput, InboundCommand, SubsystemHandler},
};
use lh_store_sqlite::SqliteStore;

fn handle<'a>(
    ctx: &'a CommandContext<'a, SqliteStore>,
    frame: &'a InboundCommand<'a>,
) -> BoxFuture<'a, Result<HandlerOutput>> {
    Box::pin(async move { Ok(GardenAndHousing.handle(ctx, frame).await?) })
}

pub(super) const REGISTRATION: Binding = Binding {
    subsystem: Subsystem::GardenAndHousing,
    requests: <GardenAndHousing as SubsystemHandler<SqliteStore>>::REQUESTS,
    handler: Some(handle),
};
