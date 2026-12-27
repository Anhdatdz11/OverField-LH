#![forbid(unsafe_code)]

mod benchmark;
mod control;
mod fixture;
mod m1;
mod profile_cli;
mod runtime;
mod service;

use anyhow::{Context, Result, bail};
use lh_catalog::Catalog;
use lh_store_sqlite::SqliteStore;
use service::{Harness, Mode, VerifiedCatalog};
use std::{
    env,
    fs::OpenOptions,
    io::{self, BufRead, Write},
    path::Path,
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

const USAGE: &str = "\
lh-server serve --db <sqlite> --catalog <dir> [--bind <loopback:port>] [--control-bind <loopback:port>] [--default-player-label <u32>] [--log-file <path>] [--local-gm-status <true|false>] [--capture-state <json>]
lh-server catalog-smoke <cn-catalog-dir> [--unlock-ids]
lh-server check-boot --db <sqlite> --catalog <dir> --player-label <u32>
lh-server benchmark [--out-dir <path>]
lh-server import-canonical --input <json> --db <sqlite> --catalog <dir>
lh-server seed-devtest|seed-new-account|init-account-slot --db <sqlite> --catalog <dir> --player-id <id> --sdk-uid <uid> --name <name> [--account-type <type>]
Local authentication uses LH_LOGIN_TOKEN with --default-player-label or LH_LOGIN_ACCOUNT_TYPE and LH_LOGIN_SDK_UID.";

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "serve") {
        let config = runtime::ServeConfig::parse(&args[1..])?;
        logging(config.log_file.as_deref())?;
        return runtime::serve(config).await;
    }
    logging(None)?;
    match args.first().and_then(|arg| arg.to_str()).unwrap_or("help") {
        "check-boot" => runtime::check_boot(&args[1..]).await,
        "catalog-smoke" if args.len() == 2 || (args.len() == 3 && args[2] == "--unlock-ids") => {
            let catalog = Catalog::load_cn_nov25(Path::new(&args[1]))?;
            println!(
                "manifest_sha256={} catalogs={} world_levels={} scenes={} unlocks={} forbidden_labels={}",
                catalog.manifest_sha256(),
                catalog.resource_count(),
                catalog.world_levels().len(),
                catalog.scenes().len(),
                catalog.player_unlocks().len(),
                catalog.forbidden_labels().len()
            );
            if args.len() == 3 {
                let mut ids: Vec<_> = catalog.player_unlocks().iter().map(|row| row.id).collect();
                ids.sort_unstable();
                println!("unlock_ids={ids:?}");
            }
            Ok(())
        }
        "benchmark" if args.len() == 1 => benchmark::run(None).await,
        "benchmark" if args.len() == 3 && args[1] == "--out-dir" => {
            benchmark::run(Some(Path::new(&args[2]))).await
        }
        "import-canonical" => profile_cli::import_command(&args[1..]).await,
        "seed-devtest" => profile_cli::seed_command(&args[1..], lh_types::UidTier::DevTest).await,
        "seed-new-account" => {
            profile_cli::seed_command(&args[1..], lh_types::UidTier::Standard).await
        }
        "init-account-slot" => profile_cli::init_account_slot_command(&args[1..]).await,
        "bench-child" if args.len() == 5 => {
            let pin = args[3].to_str().context("non-UTF-8 fixture pin")?;
            let profiles = args[4]
                .to_str()
                .context("missing synthetic profile count")?
                .parse()?;
            let catalog = VerifiedCatalog(Catalog::load(Path::new(&args[2]), pin, "m0_synthetic")?);
            benchmark_child(Path::new(&args[1]), catalog, profiles).await
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

fn logging(path: Option<&Path>) -> Result<()> {
    let writer = match path {
        Some(path) => BoxMakeWriter::new(OpenOptions::new().create(true).append(true).open(path)?),
        None => BoxMakeWriter::new(io::stderr),
    };
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .try_init()
        .map_err(|error| anyhow::anyhow!(error))
}

async fn benchmark_child(db: &Path, catalog: VerifiedCatalog, profiles: u32) -> Result<()> {
    let store = SqliteStore::open(db, 4).await?;
    store
        .set_metadata(
            catalog.0.manifest_sha256(),
            "m0-synthetic",
            "2026-01-01T00:00:00Z",
        )
        .await?;
    let harness = if profiles > 0 {
        Some(Harness::prepare(&store, &catalog, profiles).await?)
    } else {
        None
    };
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let shutdown = CancellationToken::new();
    let trigger = shutdown.clone();
    let signal = tokio::task::spawn_blocking(move || {
        let mut line = String::new();
        let _ = io::stdin().lock().read_line(&mut line);
        trigger.cancel();
    });
    println!("READY {}", listener.local_addr()?);
    io::stdout().flush()?;
    let result = service::run(
        listener,
        &store,
        Mode {
            harness,
            catalog: Some(catalog),
            benchmark: true,
            ..Default::default()
        },
        shutdown,
    )
    .await;
    signal.abort();
    store.close().await;
    result
}
