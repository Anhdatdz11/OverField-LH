use anyhow::Result;
use lh_application::{
    handlers::{
        combat_and_dungeon::CombatDungeonReader,
        events_and_activities::{ActivitiesReader, BattlePassSelectorRow, effective_bp_selector},
    },
    ports::{Repository, UnitOfWork},
};
use lh_catalog::{Catalog, abyss_active_season_from_rows, resolve_battle_pass_from_seasons};
use lh_store_sqlite::SqliteStore;
use lh_types::PlayerId;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug)]
pub struct ControlRuntimeContext {
    pub player: PlayerId,
    pub abyss_seasons: Vec<(u32, String, String)>,
    pub bp_seasons: Vec<(u32, u32, u32, i64, i64)>,
    pub bp_pools: BTreeMap<u32, u32>,
}

impl ControlRuntimeContext {
    pub fn from_catalog(player: PlayerId, catalog: &Catalog) -> Self {
        let abyss_seasons = catalog
            .rows("Abyss", "abyss_season")
            .iter()
            .filter_map(|r| {
                let sid = r
                    .get("i_d")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())?;
                let start = r
                    .get("start_time")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let end = r
                    .get("end_time")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                Some((sid, start, end))
            })
            .collect();
        let bp_seasons = catalog.battle_pass_seasons();
        let mut bp_pools = BTreeMap::new();
        for &(_, _, shop_id, _, _) in &bp_seasons {
            if shop_id != 0 {
                let pool_id = catalog
                    .shop_offer(shop_id, 1, 1, 0, None)
                    .map_or(shop_id, |o| o.pool_id);
                bp_pools.insert(shop_id, pool_id);
            }
        }
        Self {
            player,
            abyss_seasons,
            bp_seasons,
            bp_pools,
        }
    }
}

/// Authorization policy for mutating/diagnostic control endpoints (`/shutdown`,
/// `/local/bp-season`, `/local/runtime-state`). `/health` and `/photos/*` stay loopback-open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControlAuthPolicy {
    /// Require constant-time match of `X-LH-Control-Token`.
    Token(String),
    /// Fail closed (401) for control mutations/diagnostics when no token is configured.
    DenyMutationsWithoutToken,
    /// Explicitly allow unauthenticated loopback control (opt-in dev/test only).
    AllowLoopbackUnauthenticated,
}

impl ControlAuthPolicy {
    pub fn from_env() -> Self {
        if let Some(token) = std::env::var("LH_CONTROL_TOKEN")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
        {
            return Self::Token(token);
        }
        if std::env::var("LH_ALLOW_UNAUTHENTICATED_CONTROL")
            .ok()
            .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
        {
            return Self::AllowLoopbackUnauthenticated;
        }
        Self::DenyMutationsWithoutToken
    }

    pub fn allows(&self, provided: Option<&str>) -> bool {
        match self {
            Self::Token(expected) => control_token_matches(Some(expected.as_str()), provided),
            Self::DenyMutationsWithoutToken => false,
            Self::AllowLoopbackUnauthenticated => true,
        }
    }
}

#[allow(dead_code)]
pub async fn run(
    listener: TcpListener,
    shutdown: CancellationToken,
    store: SqliteStore,
) -> Result<()> {
    run_with_runtime(listener, shutdown, store, None).await
}

pub async fn run_with_runtime(
    listener: TcpListener,
    shutdown: CancellationToken,
    store: SqliteStore,
    runtime: Option<ControlRuntimeContext>,
) -> Result<()> {
    let policy = match std::env::var("LH_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        Some(token) => ControlAuthPolicy::Token(token),
        None => ControlAuthPolicy::AllowLoopbackUnauthenticated,
    };
    run_with_runtime_and_policy(listener, shutdown, store, runtime, policy).await
}

#[allow(dead_code)]
pub async fn run_with_runtime_and_token(
    listener: TcpListener,
    shutdown: CancellationToken,
    store: SqliteStore,
    runtime: Option<ControlRuntimeContext>,
    auth_token: Option<String>,
) -> Result<()> {
    let policy = match auth_token {
        Some(token) => ControlAuthPolicy::Token(token),
        None => ControlAuthPolicy::DenyMutationsWithoutToken,
    };
    run_with_runtime_and_policy(listener, shutdown, store, runtime, policy).await
}

pub async fn run_with_runtime_and_policy(
    listener: TcpListener,
    shutdown: CancellationToken,
    store: SqliteStore,
    runtime: Option<ControlRuntimeContext>,
    auth_policy: ControlAuthPolicy,
) -> Result<()> {
    let runtime = runtime.map(Arc::new);
    let auth_policy = Arc::new(auth_policy);
    let mut jobs = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            () = shutdown.cancelled() => break,
            _ = jobs.join_next(), if !jobs.is_empty() => {},
            accepted = listener.accept(), if jobs.len() < 16 => {
                let (stream, _) = match accepted {
                    Ok(pair) => pair,
                    Err(error) => { shutdown.cancel(); return Err(error.into()); }
                };
                let shutdown = shutdown.clone();
                let store = store.shared();
                let runtime = runtime.clone();
                let auth_policy = auth_policy.clone();
                jobs.spawn(async move {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(2),
                        handle(stream, shutdown, &store, runtime.as_deref(), &auth_policy),
                    )
                    .await;
                });
            }
        }
    }
    jobs.shutdown().await;
    Ok(())
}

async fn handle(
    mut stream: TcpStream,
    shutdown: CancellationToken,
    store: &SqliteStore,
    runtime: Option<&ControlRuntimeContext>,
    auth_policy: &ControlAuthPolicy,
) -> std::io::Result<()> {
    let mut buffer = [0; 4096];
    let mut len = 0;
    let request = loop {
        let n = stream.read(&mut buffer[len..]).await?;
        if n == 0 {
            return Ok(());
        }
        len += n;
        if let Some(end) = buffer[..len]
            .windows(4)
            .position(|bytes| bytes == b"\r\n\r\n")
        {
            break std::str::from_utf8(&buffer[..end]).ok();
        }
        if len == buffer.len() {
            break None;
        }
    };
    let parsed = request.and_then(parse);
    let provided_token = request.and_then(parse_control_token);
    let authorized = auth_policy.allows(provided_token);
    if let Some((method, raw_path)) = parsed
        && matches!(method, "GET" | "HEAD")
        && let Some(code) = photo_code_from_path(raw_path)
        && let Some(bytes) = store
            .photo_payload(code)
            .await
            .map_err(std::io::Error::other)?
    {
        let content_type = sniff_photo_content_type(&bytes);
        let header = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: {content_type}\r\nCache-Control: public, max-age=300\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        );
        stream.write_all(header.as_bytes()).await?;
        if method == "HEAD" {
            return Ok(());
        }
        return stream.write_all(&bytes).await;
    }
    let is_head = parsed.is_some_and(|(m, _)| m == "HEAD");
    let mut stop = false;
    let (code, body): (&str, String) = match parsed {
        Some(("GET" | "HEAD", "/health")) if !shutdown.is_cancelled() => {
            ("200 OK", "{\"status\":\"ready\"}".to_owned())
        }
        Some(("GET" | "HEAD", "/health")) => (
            "503 Service Unavailable",
            "{\"status\":\"stopping\"}".to_owned(),
        ),
        Some(("GET" | "HEAD", "/local/runtime-state")) if !authorized => (
            "401 Unauthorized",
            "{\"error\":\"unauthorized\"}".to_owned(),
        ),
        Some(("GET" | "HEAD", "/local/runtime-state")) => {
            build_runtime_state_response(store, runtime).await
        }
        Some(("POST", raw_path)) if raw_path.starts_with("/local/bp-season") && !authorized => (
            "401 Unauthorized",
            "{\"error\":\"unauthorized\"}".to_owned(),
        ),
        Some(("POST", raw_path)) if raw_path.starts_with("/local/bp-season") => {
            update_bp_season_selector(store, runtime, raw_path).await
        }
        Some(("POST", "/shutdown")) if !authorized => (
            "401 Unauthorized",
            "{\"error\":\"unauthorized\"}".to_owned(),
        ),
        Some(("POST", "/shutdown")) => {
            stop = true;
            ("202 Accepted", "{\"status\":\"stopping\"}".to_owned())
        }
        Some(_) => ("404 Not Found", "{}".to_owned()),
        None => ("400 Bad Request", "{}".to_owned()),
    };
    let response = if is_head {
        format!(
            "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
    } else {
        format!(
            "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let sent = stream.write_all(response.as_bytes()).await;
    if stop {
        shutdown.cancel();
    }
    sent
}

fn host_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

async fn runtime_state_json(
    store: &SqliteStore,
    ctx: &ControlRuntimeContext,
) -> Result<String, lh_application::ports::StoreError> {
    let now_secs = host_unix_secs();
    let current_abyss = abyss_active_season_from_rows(&ctx.abyss_seasons, now_secs);
    let has_season = |sid: u32| ctx.abyss_seasons.iter().any(|&(id, ..)| id == sid);
    let mut active_seasons = Vec::new();
    for sid in [lh_catalog::ABYSS_REGULAR_SEASON_ID, current_abyss] {
        if !active_seasons.contains(&sid) && has_season(sid) {
            active_seasons.push(sid);
        }
    }
    if active_seasons.is_empty() {
        active_seasons.push(current_abyss);
    }
    let claimed_conditions: Vec<u32> = store
        .load_abyss_claimed_conditions_in_seasons(ctx.player, &active_seasons)
        .await?
        .into_iter()
        .collect();
    let abyss_rev = claimed_conditions.len();
    let selector = effective_bp_selector(store.load_bp_selector(ctx.player).await?);
    let battle_pass = resolve_battle_pass_from_seasons(
        &ctx.bp_seasons,
        now_secs,
        selector.selected_bp_id,
        &selector.rotation_mode,
        selector.anchor_ym,
    )
    .map(|(activity_id, bp_id, shop_id, open_utc, close_utc)| {
        let pool_id = ctx.bp_pools.get(&shop_id).copied().unwrap_or(shop_id);
        json!({
            "bp_id": bp_id,
            "activity_id": activity_id,
            "shop_id": shop_id,
            "grid_id": 1,
            "pool_id": pool_id,
            "open_utc": open_utc,
            "close_utc": close_utc,
            "open_str": lh_catalog::format_cn_datetime(open_utc),
            "close_str": lh_catalog::format_cn_datetime(close_utc),
            "rotation_mode": selector.rotation_mode,
            "revision": selector.revision,
        })
    });
    let label = store.player(ctx.player).await.map_or(0, |p| p.label.0);
    let (ac_rows, ac_bytes, sr_rows, sr_bytes) = store.receipt_storage_stats().await?;
    Ok(json!({
        "player_id": label,
        "player_db_id": ctx.player.0,
        "abyss": {
            "active_seasons": active_seasons,
            "claimed_conditions": claimed_conditions,
            "revision": abyss_rev,
        },
        "battle_pass": battle_pass,
        "receipt_storage": {
            "applied_commands_rows": ac_rows,
            "applied_commands_bytes": ac_bytes,
            "settlement_receipts_rows": sr_rows,
            "settlement_receipts_bytes": sr_bytes,
        },
    })
    .to_string())
}

async fn build_runtime_state_response(
    store: &SqliteStore,
    runtime: Option<&ControlRuntimeContext>,
) -> (&'static str, String) {
    let Some(ctx) = runtime else {
        return (
            "503 Service Unavailable",
            "{\"error\":\"runtime_state_unavailable\"}".to_owned(),
        );
    };
    match runtime_state_json(store, ctx).await {
        Ok(body) => ("200 OK", body),
        Err(error) => {
            tracing::warn!(%error, "runtime-state query failed");
            (
                "500 Internal Server Error",
                "{\"error\":\"runtime_state_failed\"}".to_owned(),
            )
        }
    }
}

async fn update_bp_season_selector(
    store: &SqliteStore,
    runtime: Option<&ControlRuntimeContext>,
    raw_path: &str,
) -> (&'static str, String) {
    let Some(ctx) = runtime else {
        return (
            "503 Service Unavailable",
            "{\"error\":\"selector_unavailable\"}".to_owned(),
        );
    };
    let query = raw_path.split_once('?').map_or("", |(_, q)| q);
    let mut bp_id_param: Option<u32> = None;
    let mut mode_param: Option<&str> = None;
    let mut anchor_param: Option<i32> = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let Some((k, v)) = pair.split_once('=') else {
            return (
                "400 Bad Request",
                "{\"error\":\"invalid_query\"}".to_owned(),
            );
        };
        match k {
            "bp_id" => match v.parse::<u32>() {
                Ok(id) => bp_id_param = Some(id),
                Err(_) => {
                    return (
                        "400 Bad Request",
                        "{\"error\":\"invalid_bp_id\"}".to_owned(),
                    );
                }
            },
            "mode" => {
                if matches!(v, "default" | "manual" | "monthly") {
                    mode_param = Some(v);
                } else {
                    return ("400 Bad Request", "{\"error\":\"invalid_mode\"}".to_owned());
                }
            }
            "anchor_ym" => match v.parse::<i32>() {
                Ok(ym) => anchor_param = Some(ym),
                Err(_) => {
                    return (
                        "400 Bad Request",
                        "{\"error\":\"invalid_anchor_ym\"}".to_owned(),
                    );
                }
            },
            _ => {
                return (
                    "400 Bad Request",
                    "{\"error\":\"unknown_param\"}".to_owned(),
                );
            }
        }
    }
    if let Some(bp_id) = bp_id_param
        && !ctx.bp_seasons.iter().any(|&(id, ..)| id == bp_id)
    {
        return (
            "400 Bad Request",
            "{\"error\":\"unknown_bp_season\"}".to_owned(),
        );
    }
    let now_secs = host_unix_secs();
    let res = async {
        let mut tx = store.begin().await?;
        let mut row =
            lh_application::handlers::progression::ProgressionRepository::load_bp_selector_tx(
                &mut tx, ctx.player,
            )
            .await?;
        if let Some(bp_id) = bp_id_param {
            row.selected_bp_id = Some(bp_id);
            if mode_param.is_none() {
                row.rotation_mode = "manual".to_owned();
            }
        }
        if let Some(mode) = mode_param {
            row.rotation_mode = mode.to_owned();
            if mode == "default" && bp_id_param.is_none() {
                row.selected_bp_id = None;
            }
        }
        if let Some(anchor) = anchor_param {
            row.anchor_ym = anchor;
        }
        row.revision = row.revision.saturating_add(1);
        row.updated_at = now_secs;
        lh_application::handlers::events_and_activities::ActivitiesRepository::save_bp_selector_tx(
            &mut tx, ctx.player, &row,
        )
        .await?;
        tx.commit().await?;
        Ok::<BattlePassSelectorRow, lh_application::ports::StoreError>(row)
    }
    .await;
    if let Err(error) = res {
        tracing::warn!(%error, "bp-season selector update failed");
        return (
            "500 Internal Server Error",
            "{\"error\":\"selector_update_failed\"}".to_owned(),
        );
    }
    build_runtime_state_response(store, Some(ctx)).await
}

fn parse_control_token(request: &str) -> Option<&str> {
    for line in request.split("\r\n").skip(1) {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("x-lh-control-token")
        {
            return Some(value.trim());
        }
    }
    None
}

fn control_token_matches(expected: Option<&str>, provided: Option<&str>) -> bool {
    let Some(expected) = expected else {
        return true;
    };
    let Some(provided) = provided else {
        return false;
    };
    let a = expected.as_bytes();
    let b = provided.as_bytes();
    let mut diff = a.len() ^ b.len();
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= usize::from(x ^ y);
    }
    diff == 0
}

fn parse(request: &str) -> Option<(&str, &str)> {
    let mut lines = request.split("\r\n");
    let mut start = lines.next()?.split_whitespace();
    let (method, path, version) = (start.next()?, start.next()?, start.next()?);
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || start.next().is_some() {
        return None;
    }
    for line in lines {
        let (name, value) = line.split_once(':')?;
        // A browser from another origin must not be able to stop the local server.
        if name.eq_ignore_ascii_case("origin")
            || name.eq_ignore_ascii_case("transfer-encoding")
            || (name.eq_ignore_ascii_case("content-length") && value.trim() != "0")
        {
            return None;
        }
    }
    Some((method, path))
}

/// Source: the client builds its photo addresses from `photo_share_cdn_url` and the photo code, and
/// `/thumb/{code}` is one of its own address formats. The `/photos` prefix is not from the client: it is
/// part of the address this server's launcher sets as `photo_share_cdn_url`.
fn photo_code_from_path(raw_path: &str) -> Option<i64> {
    let path = raw_path.split('?').next().unwrap_or(raw_path);
    let candidate = path
        .strip_prefix("/photos/thumb/")
        .or_else(|| path.strip_prefix("/photos/"))
        .or_else(|| path.strip_prefix("/thumb/"))
        .or_else(|| path.strip_prefix('/'))?;
    let trimmed = candidate.strip_suffix(".webp").unwrap_or(candidate);
    trimmed.parse::<i64>().ok().filter(|&code| code > 0)
}

fn sniff_photo_content_type(bytes: &[u8]) -> &'static str {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    async fn send_http(addr: std::net::SocketAddr, req: &str) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn n03_control_token_protects_state_and_shutdown_while_keeping_health_open() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("n03.sqlite3"), 2)
            .await
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_with_runtime_and_token(
            listener,
            shutdown.clone(),
            store.shared(),
            None,
            Some("secret-token-xyz".to_owned()),
        ));

        // Health stays open on loopback
        let health = send_http(addr, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");

        // Missing or wrong token rejected without shutting down
        let no_tok = send_http(addr, "POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(no_tok.starts_with("HTTP/1.1 401 Unauthorized"), "{no_tok}");
        let bad_tok = send_http(
            addr,
            "POST /local/bp-season?bp_id=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nX-LH-Control-Token: wrong\r\n\r\n",
        )
        .await;
        assert!(
            bad_tok.starts_with("HTTP/1.1 401 Unauthorized"),
            "{bad_tok}"
        );
        assert!(!shutdown.is_cancelled());

        // Valid token shuts down cleanly
        let ok_tok = send_http(
            addr,
            "POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\nX-LH-Control-Token: secret-token-xyz\r\n\r\n",
        )
        .await;
        assert!(ok_tok.starts_with("HTTP/1.1 202 Accepted"), "{ok_tok}");
        assert!(shutdown.is_cancelled());
        task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn n03_standalone_without_token_denies_mutations_by_default_and_allows_explicit_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("n03-deny.sqlite3"), 2)
            .await
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_with_runtime_and_policy(
            listener,
            shutdown.clone(),
            store.shared(),
            None,
            ControlAuthPolicy::DenyMutationsWithoutToken,
        ));
        let health = send_http(addr, "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(health.starts_with("HTTP/1.1 200 OK"), "{health}");
        let shut = send_http(addr, "POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(shut.starts_with("HTTP/1.1 401 Unauthorized"), "{shut}");
        let state = send_http(
            addr,
            "GET /local/runtime-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        )
        .await;
        assert!(state.starts_with("HTTP/1.1 401 Unauthorized"), "{state}");
        assert!(!shutdown.is_cancelled());
        shutdown.cancel();
        task.await.unwrap().unwrap();

        // Explicit opt-in allows loopback unauthenticated shutdown.
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let shutdown2 = CancellationToken::new();
        let task2 = tokio::spawn(run_with_runtime_and_policy(
            listener2,
            shutdown2.clone(),
            store.shared(),
            None,
            ControlAuthPolicy::AllowLoopbackUnauthenticated,
        ));
        let ok = send_http(addr2, "POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(ok.starts_with("HTTP/1.1 202 Accepted"), "{ok}");
        task2.await.unwrap().unwrap();
    }
}
