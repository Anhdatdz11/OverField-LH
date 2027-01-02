use crate::{
    control,
    profile_cli::{options, required, utf8},
    service::{self, Credential, Mode, VerifiedCatalog},
};
use anyhow::{Context, Result, ensure};
use lh_catalog::Catalog;
use lh_store_sqlite::{CaptureState, SqliteStore};
use lh_types::PlayerLabel;
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    io::{self, Write},
    net::SocketAddr,
    path::PathBuf,
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

pub struct ServeConfig {
    pub bind: SocketAddr,
    pub db: PathBuf,
    pub catalog: PathBuf,
    pub control_bind: Option<SocketAddr>,
    pub default_player_label: Option<PlayerLabel>,
    pub log_file: Option<PathBuf>,
    pub capture_state: Option<PathBuf>,
    pub local_gm_status: bool,
}

impl ServeConfig {
    pub fn parse(args: &[OsString]) -> Result<Self> {
        let opts = options(
            args,
            &[
                "--bind",
                "--db",
                "--catalog",
                "--control-bind",
                "--default-player-label",
                "--log-file",
                "--capture-state",
                "--local-gm-status",
            ],
        )?;
        let address = |flag| -> Result<Option<SocketAddr>> {
            if !opts.contains_key(flag) {
                return Ok(None);
            }
            let addr: SocketAddr = utf8(&opts, flag)?.parse()?;
            ensure!(
                addr.ip().is_loopback(),
                "listener requires a loopback address"
            );
            Ok(Some(addr))
        };
        Ok(Self {
            bind: address("--bind")?.unwrap_or("127.0.0.1:0".parse()?),
            db: PathBuf::from(required(&opts, "--db")?),
            catalog: PathBuf::from(required(&opts, "--catalog")?),
            control_bind: address("--control-bind")?,
            default_player_label: opts
                .contains_key("--default-player-label")
                .then(|| {
                    Ok::<_, anyhow::Error>(PlayerLabel(
                        utf8(&opts, "--default-player-label")?.parse()?,
                    ))
                })
                .transpose()?,
            log_file: opts.get("--log-file").map(PathBuf::from),
            capture_state: opts.get("--capture-state").map(PathBuf::from),
            local_gm_status: opts
                .contains_key("--local-gm-status")
                .then(|| -> Result<bool> { Ok(utf8(&opts, "--local-gm-status")?.parse()?) })
                .transpose()?
                .unwrap_or(false),
        })
    }
}

pub async fn serve(config: ServeConfig) -> Result<()> {
    let catalog = VerifiedCatalog(Catalog::load_cn_nov25(&config.catalog)?);
    let store = SqliteStore::open(&config.db, 4).await?;
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &store.utc_now().await?)
        .await?;
    let selected = match config.default_player_label {
        Some(label) => Some(
            store
                .account_identity(label)
                .await?
                .context("default player label was not found")?,
        ),
        None => None,
    };
    let (default_player, identity) = match selected {
        Some((player, kind, uid)) => (Some(player), Some((kind, uid))),
        None => (None, None),
    };
    let adjacent = env::current_exe()?.with_file_name("lh-server.capture.json");
    if let Some(path) = config
        .capture_state
        .as_deref()
        .or_else(|| adjacent.is_file().then_some(adjacent.as_path()))
    {
        let bytes = std::fs::read(path).context("read capture supplement")?;
        let capture: CaptureState =
            serde_json::from_slice(&bytes).context("decode capture supplement")?;
        if config.capture_state.is_some()
            || default_player.is_some_and(|player| player.0 == capture.player_id)
        {
            let player =
                default_player.context("capture supplement requires --default-player-label")?;
            validate_capture_state(&catalog.0, &capture)?;
            let matched = store
                .apply_capture_state(player, &capture, &lh_catalog::sha256(&bytes))
                .await?;
            ensure!(
                matched || config.capture_state.is_none(),
                "capture supplement does not match save provenance"
            );
        }
    }
    if let Some(player) = default_player
        && store.has_any_character(player).await?
        && report_boot_readiness(&store, &catalog.0, player)
            .await
            .is_err()
    {
        tracing::warn!("Transport can start. The selected profile has mandatory boot data gaps.");
    }
    let default_player_name = env::var("LH_LOGIN_PLAYER_NAME")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let credential = local_credential(identity)?;
    let mut local_accounts = Vec::new();
    if let Ok(json) = env::var("LH_LOCAL_ACCOUNTS") {
        for (kind, uid, token) in serde_json::from_str::<Vec<(u32, String, String)>>(&json)? {
            ensure!(
                store.account(kind, &uid).await?.is_some(),
                "unknown local account"
            );
            local_accounts.push(Credential::new(kind, uid, &token)?);
        }
    }
    let min_players_override = env::var("LH_MIN_PLAYERS_OVERRIDE")
        .ok()
        .map(|value| value.parse::<u32>())
        .transpose()?;
    ensure!(
        min_players_override.is_none_or(|n| n == 1),
        "only solo override 1 is supported"
    );
    let listener = listen(config.bind).await?;
    let control = match config.control_bind {
        Some(bind) => Some(listen(bind).await?),
        None => None,
    };

    let shutdown = CancellationToken::new();
    let signal = tokio::spawn({
        let shutdown = shutdown.clone();
        async move {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "Ctrl+C listener failed");
            }
            shutdown.cancel();
        }
    });
    println!("READY {}", listener.local_addr()?);
    if let Some(control) = &control {
        println!("CONTROL {}", control.local_addr()?);
    }
    io::stdout().flush()?;
    let mode = Mode {
        catalog: Some(catalog),
        credential,
        local_accounts,
        min_players_override,
        default_player,
        default_player_name,
        local_gm_status: config.local_gm_status,
        push_recommend_channels: true,
        ..Default::default()
    };
    let result = run_local(listener, control, &store, mode, shutdown).await;
    signal.abort();
    result
}

/// The caller (the Launcher) chooses the ports, so a taken one is an error that names it.
async fn listen(addr: SocketAddr) -> Result<TcpListener> {
    TcpListener::bind(addr)
        .await
        .with_context(|| format!("cannot listen on {addr}"))
}

fn validate_capture_state(catalog: &Catalog, capture: &CaptureState) -> Result<()> {
    ensure!(
        catalog
            .manifest_sha256()
            .eq_ignore_ascii_case(&capture.catalog_manifest_sha256)
            && (1..=253_402_271_999).contains(&capture.observed_at),
        "capture supplement catalog or timestamp is invalid"
    );
    let mut quest_ids = BTreeSet::new();
    for quest in &capture.quests {
        ensure!(
            (1..=3).contains(&quest.status)
                && catalog.quest_row(quest.quest_id).is_some()
                && quest_ids.insert(quest.quest_id),
            "invalid captured quest {}",
            quest.quest_id
        );
    }
    let mut shop_ids = BTreeSet::new();
    for grid in &capture.shop_grids {
        ensure!(
            (0..=253_402_271_999).contains(&grid.expires_at)
                && shop_ids.insert((grid.shop_id, grid.grid_id))
                && catalog
                    .shop_offer(
                        grid.shop_id,
                        grid.grid_id,
                        1,
                        grid.buy_times,
                        Some((grid.pool_id, grid.pool_index))
                    )
                    .is_some(),
            "invalid captured shop/grid {}/{}",
            grid.shop_id,
            grid.grid_id
        );
    }
    let mut achievement_ids = BTreeSet::new();
    let mut moonstone_ids = BTreeSet::new();
    for &(id, _, status) in &capture.moonstone_prerequisites {
        ensure!(
            (0..=3).contains(&status)
                && moonstone_ids.insert(id)
                && catalog.moonstone_unlock_condition(id),
            "invalid MoonStone prerequisite {id}"
        );
    }
    for (key, value) in &capture.guide_archive {
        ensure!(
            key.starts_with("引导图片_") && key.len() <= 128 && value == "已显示",
            "invalid captured guide archive record"
        );
    }
    for event in &capture.character_achievements {
        ensure!(
            (0..=3).contains(&event.status)
                && event.count >= 0
                && event.finish_time >= 0
                && achievement_ids.insert((event.character_id, event.achieve_id))
                && catalog
                    .character_achieves(event.character_id)
                    .iter()
                    .any(|row| row.achieve_id == event.achieve_id),
            "invalid captured character event {}/{}",
            event.character_id,
            event.achieve_id,
        );
    }
    Ok(())
}

pub async fn check_boot(args: &[OsString]) -> Result<()> {
    check_boot_in_scratch(args, &env::temp_dir()).await
}

pub(crate) async fn check_boot_in_scratch(
    args: &[OsString],
    scratch_parent: &std::path::Path,
) -> Result<()> {
    let opts = options(args, &["--db", "--catalog", "--player-label"])?;
    let db = std::path::Path::new(required(&opts, "--db")?);
    let root = std::path::Path::new(required(&opts, "--catalog")?);
    let label = PlayerLabel(utf8(&opts, "--player-label")?.parse()?);
    let catalog = Catalog::load_cn_nov25(root)?;
    check_boot_with_catalog(db, &catalog, label, scratch_parent).await
}

pub(crate) async fn check_boot_with_catalog(
    db: &std::path::Path,
    catalog: &Catalog,
    label: PlayerLabel,
    scratch_parent: &std::path::Path,
) -> Result<()> {
    let preflight = SqliteStore::open_disposable_preflight_in(db, scratch_parent).await?;
    let result = async {
        let store = preflight.store();
        ensure!(
            store.catalog_pin().await? == catalog.manifest_sha256(),
            "save manifest differs from the pinned catalog"
        );
        let (player, _, _) = store
            .account_identity(label)
            .await?
            .context("player label was not found")?;
        report_boot_readiness(store, catalog, player).await?;
        println!("BOOT_PROFILE_DATA_READY (static projection checks)");
        Ok(())
    }
    .await;
    let cleanup = preflight.close().await;
    result?;
    cleanup?;
    Ok(())
}

async fn report_boot_readiness(
    store: &SqliteStore,
    catalog: &Catalog,
    player: lh_types::PlayerId,
) -> Result<()> {
    use lh_application::boot;
    lh_application::handlers::gacha::reconcile_gacha(store, catalog, player).await?;
    let mut ready = true;
    for query in boot::readiness_queries(catalog, player) {
        if let Err(error) = boot::read(store, catalog, player, query).await {
            tracing::warn!(%error, "mandatory boot projection unavailable");
            ready = false;
        }
    }
    let main = async {
        let snapshot = store.snapshot(player).await?;
        ensure!(
            snapshot.player.id.0 != 0 && snapshot.player.label.0 != 0,
            "boot requires a nonzero player ID and public UID"
        );
        ensure!(
            !snapshot.player.name.trim().is_empty(),
            "boot requires a player name"
        );
        let owned: BTreeSet<_> = snapshot.characters.iter().map(|c| c.character_id).collect();
        ensure!(!owned.is_empty(), "boot requires an owned character");
        let team = snapshot
            .active_team
            .as_ref()
            .context("boot requires an active formation")?;
        let ids = &team.character_ids;
        ensure!(
            (1..=3).contains(&ids.len()) && ids[0] != 0,
            "boot requires a nonzero formation leader and at most three members"
        );
        let mut slots = [0; 3];
        slots[..ids.len()].copy_from_slice(ids);
        lh_domain::character::validate_team(slots, &owned).context("invalid active formation")?;
        let inventory = store.inventory(player).await?;
        let extras = store.main_data_extras(player).await?;
        crate::m1::enter_scene(
            &snapshot,
            &extras.fashion_dye_schemes,
            extras.active_pet.as_ref(),
        )?;
        let message = crate::m1::main_data(snapshot, catalog, &inventory, &extras)?;
        ensure!(
            prost::Message::encoded_len(&message) <= lh_net::BODY_CAP,
            "main data exceeds transport cap"
        );
        crate::m1::pack_inventory(inventory, catalog, &extras)?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if let Err(error) = &main {
        tracing::warn!(%error, "main-data boot projection unavailable");
    }
    main?;
    ensure!(ready, "mandatory boot projection data has gaps");
    Ok(())
}

fn local_credential(default_identity: Option<(u32, String)>) -> Result<Option<Credential>> {
    let env_value = |name| match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(anyhow::anyhow!("{name}: {error}")),
    };
    let kind = env_value("LH_LOGIN_ACCOUNT_TYPE")?;
    let uid = env_value("LH_LOGIN_SDK_UID")?;
    let token = env_value("LH_LOGIN_TOKEN")?;
    let identity = match (kind, uid, default_identity) {
        (Some(kind), Some(uid), default) => {
            let kind = kind.parse()?;
            ensure!(
                default
                    .is_none_or(|(expected_kind, expected_uid)| expected_kind == kind
                        && expected_uid == uid),
                "credential identity differs from the selected player"
            );
            Some((kind, uid))
        }
        (None, None, identity) => identity,
        _ => anyhow::bail!("configure both LH_LOGIN_ACCOUNT_TYPE and LH_LOGIN_SDK_UID"),
    };
    match (identity, token) {
        (Some((kind, uid)), Some(token)) => Ok(Some(Credential::new(kind, uid, &token)?)),
        (_, None) => Ok(None),
        (None, Some(_)) => {
            anyhow::bail!("LH_LOGIN_TOKEN requires a default player label or SDK identity")
        }
    }
}

pub async fn run_local(
    listener: TcpListener,
    control_listener: Option<TcpListener>,
    store: &SqliteStore,
    mode: Mode,
    shutdown: CancellationToken,
) -> Result<()> {
    run_local_with_control_policy(
        listener,
        control_listener,
        store,
        mode,
        shutdown,
        control::ControlAuthPolicy::from_env(),
    )
    .await
}

pub async fn run_local_with_control_policy(
    listener: TcpListener,
    control_listener: Option<TcpListener>,
    store: &SqliteStore,
    mode: Mode,
    shutdown: CancellationToken,
    auth_policy: control::ControlAuthPolicy,
) -> Result<()> {
    let control_runtime = mode
        .default_player
        .zip(mode.catalog.as_ref())
        .map(|(player, catalog)| control::ControlRuntimeContext::from_catalog(player, &catalog.0));
    let control = control_listener.map(|listener| {
        tokio::spawn(control::run_with_runtime_and_policy(
            listener,
            shutdown.clone(),
            store.shared(),
            control_runtime,
            auth_policy,
        ))
    });
    let result = service::run(listener, store, mode, shutdown.clone()).await;
    shutdown.cancel();
    let control_result = match control {
        Some(control) => control
            .await
            .map_err(anyhow::Error::from)
            .and_then(|result| result),
        None => Ok(()),
    };
    let checkpoint = async {
        store.checkpoint_for_publication().await?;
        store.check_integrity().await
    }
    .await;
    store.close().await;
    result?;
    control_result?;
    checkpoint?;
    tracing::info!("Shutdown drained admitted RPCs and closed SQLite after integrity checks");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_flags_parse_local_paths_and_reject_non_loopback_listeners() {
        let args = |flags: &[&str]| flags.iter().map(OsString::from).collect::<Vec<_>>();
        let config = ServeConfig::parse(&args(&[
            "--db",
            "state v3.sqlite3",
            "--catalog",
            "catalog",
            "--control-bind",
            "[::1]:0",
            "--default-player-label",
            "8150155",
            "--log-file",
            "runtime.log",
        ]))
        .unwrap();
        assert_eq!(config.bind, "127.0.0.1:0".parse().unwrap());
        assert_eq!(config.control_bind, Some("[::1]:0".parse().unwrap()));
        assert_eq!(config.default_player_label, Some(PlayerLabel(8_150_155)));
        assert_eq!(config.db, PathBuf::from("state v3.sqlite3"));
        assert_eq!(config.log_file, Some(PathBuf::from("runtime.log")));
        for flag in ["--bind", "--control-bind"] {
            assert!(
                ServeConfig::parse(&args(&[
                    "--db",
                    "state.sqlite3",
                    "--catalog",
                    "catalog",
                    flag,
                    "0.0.0.0:0"
                ]))
                .is_err()
            );
        }
    }
}
