mod client;
mod measure;
mod process;

use anyhow::{Context, Result, ensure};
use measure::{Distribution, MemoryState, Rpc, Serialization, distribution};
use process::Server;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env,
    fmt::Write,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{process::Command, time::timeout};

use crate::fixture;

#[derive(Deserialize)]
struct Host {
    timestamp_utc: String,
    cpu_model: String,
    host_os: String,
}

#[derive(Serialize)]
struct Workload<T> {
    pass: bool,
    cases: T,
}

#[derive(Serialize)]
struct Startup {
    pass: bool,
    target_p95_ms: f64,
    latency_ms: Distribution,
    samples_ms: Vec<f64>,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct Report {
    schema_version: &'static str,
    timestamp_utc: String,
    git_commit: Option<String>,
    source_sha256: String,
    rustc_version: String,
    profile: &'static str,
    host_os: String,
    cpu_model: String,
    seed: String,
    W1_memory: Workload<Vec<MemoryState>>,
    W2_startup: Startup,
    W3_serialization: Workload<Vec<Serialization>>,
    W4_loopback_rpc: Workload<Vec<Rpc>>,
}

pub async fn run(out_dir: Option<&Path>) -> Result<()> {
    ensure!(!cfg!(debug_assertions), "M0 requires a release build");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .context("benchmark workspace root is unavailable")?;
    let report_dir = if let Some(path) = out_dir {
        std::path::absolute(path)?
    } else {
        env::temp_dir().join(format!("overfield-benchmark-{}", run_suffix()?))
    };
    let evidence_dir = root.join("docs/benchmarks").canonicalize()?;
    let report_dir = output_directory(&report_dir, &evidence_dir)?;
    env::set_current_dir(root)?;
    let work = root.join(".m0-work");
    fs::create_dir_all(&work)?;
    let work = work.canonicalize()?;
    ensure!(
        work.parent() == Some(root.canonicalize()?.as_path()),
        "benchmark scratch path escaped the workspace"
    );
    fs::create_dir_all(work.join("tmp"))?;
    prune_scratch(&work).await?;
    let run = Scratch::new(&work)?;
    let fixtures = run.path.join("catalog");
    let pin = fixture::write_catalog(&fixtures)?;

    let host = host().await?;
    let rustc_version = output(Command::new("rustc").arg("-V")).await?;
    let git = Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .await?;
    let git_commit = git
        .status
        .success()
        .then(|| String::from_utf8_lossy(&git.stdout).trim().to_owned());
    let source_sha256 = source_fingerprint(root)?;

    eprintln!("W1 sampling idle and 1, 10, 100 active sessions");
    let memory_server =
        Server::start(&run.path.join("memory.sqlite3"), &fixtures, &pin, 100).await?;
    let memory = timeout(Duration::from_secs(180), measure::memory(&memory_server)).await??;
    memory_server.stop().await?;

    eprintln!("W2 measuring 20 fresh server subprocesses");
    let mut startup = Vec::new();
    for run_id in 0..20 {
        let db = run.path.join(format!("startup-{run_id:02}.sqlite3"));
        let server = Server::start(&db, &fixtures, &pin, 0).await?;
        startup.push(server.startup.as_secs_f64() * 1e3);
        server.stop().await?;
    }
    let startup_stats = distribution(startup.clone());

    eprintln!("W3 measuring Prost and framing with raw and Snappy payloads");
    let serialization = measure::serialization()?;

    eprintln!("W4 measuring authenticated boot, ping, sign and furniture over loopback");
    let rpc_server = Server::start(&run.path.join("rpc.sqlite3"), &fixtures, &pin, 1).await?;
    let rpc = timeout(Duration::from_secs(120), measure::rpc(rpc_server.addr)).await??;
    rpc_server.stop().await?;
    let report = Report {
        schema_version: "overfield-lh-m0-benchmark/v1",
        timestamp_utc: host.timestamp_utc,
        git_commit,
        source_sha256,
        rustc_version,
        profile: "release",
        host_os: host.host_os,
        cpu_model: host.cpu_model,
        seed: format!("0x{:016X}", fixture::SEED),
        W1_memory: Workload {
            pass: memory.iter().all(|case| case.pass),
            cases: memory,
        },
        W2_startup: Startup {
            pass: startup_stats.p95 <= 500.,
            target_p95_ms: 500.,
            latency_ms: startup_stats,
            samples_ms: startup,
        },
        W3_serialization: Workload {
            pass: serialization.iter().all(|case| case.pass),
            cases: serialization,
        },
        W4_loopback_rpc: Workload {
            pass: rpc.iter().all(|case| case.pass),
            cases: rpc,
        },
    };
    let json_path = report_dir.join("m0-baseline.json");
    let md_path = report_dir.join("m0-baseline.md");
    let prior = match fs::read(evidence_dir.join("m0-baseline.json")) {
        Ok(bytes) => Some(serde_json::from_slice::<Value>(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let json = serde_json::to_value(&report)?;
    let markdown = markdown(&json, prior.as_ref())?;
    fs::File::create_new(&json_path)?
        .write_all(format!("{}\n", serde_json::to_string_pretty(&report)?).as_bytes())?;
    fs::File::create_new(&md_path)?.write_all(markdown.as_bytes())?;
    println!(
        "W1 {} | W2 {} | W3 {} | W4 {}",
        verdict(report.W1_memory.pass),
        verdict(report.W2_startup.pass),
        verdict(report.W3_serialization.pass),
        verdict(report.W4_loopback_rpc.pass)
    );
    println!(
        "W1 peak idle private MiB {:.3} | W2 startup p95 ms {:.3}",
        json["W1_memory"]["cases"][0]["private_mib"]["max"]
            .as_f64()
            .unwrap(),
        report.W2_startup.latency_ms.p95
    );
    println!(
        "Reports written to {} and {}",
        json_path.display(),
        md_path.display()
    );
    remove_scratch(&work, &run.path)?;
    prune_scratch(&work).await?;
    ensure!(
        report.W1_memory.pass
            && report.W2_startup.pass
            && report.W3_serialization.pass
            && report.W4_loopback_rpc.pass,
        "one or more M0 benchmark gates failed"
    );
    Ok(())
}

fn run_suffix() -> Result<String> {
    let when = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(format!("{}-{when}", std::process::id()))
}

struct Scratch<'a> {
    root: &'a Path,
    path: PathBuf,
}

impl<'a> Scratch<'a> {
    fn new(root: &'a Path) -> Result<Self> {
        let path = root.join(format!("bench-{}", run_suffix()?));
        fs::create_dir(&path)?;
        Ok(Self { root, path })
    }
}

impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        if let Err(error) = remove_scratch(self.root, &self.path) {
            tracing::warn!(%error, "could not remove benchmark scratch directory");
        }
    }
}

fn scratch_owner(name: &str) -> Option<u32> {
    let (pid, timestamp) = name.strip_prefix("bench-")?.split_once('-')?;
    timestamp.parse::<u128>().ok()?;
    pid.parse().ok()
}

fn remove_scratch(root: &Path, path: &Path) -> Result<()> {
    let resolved = match path.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    ensure!(
        resolved == path && resolved.parent() == Some(root),
        "benchmark scratch path escaped its root"
    );
    fs::remove_dir_all(resolved)?;
    Ok(())
}

async fn prune_scratch(work: &Path) -> Result<()> {
    let candidates = fs::read_dir(work)?.collect::<std::io::Result<Vec<_>>>()?;
    let raw = output(Command::new("powershell.exe").args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "(Get-Process).Id",
    ]))
    .await?;
    let active = raw
        .lines()
        .map(str::parse::<u32>)
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    for entry in candidates {
        if entry.file_type()?.is_dir()
            && let Some(pid) = entry.file_name().to_str().and_then(scratch_owner)
            && !active.contains(&pid)
        {
            remove_scratch(work, &entry.path())?;
        }
    }
    Ok(())
}

fn output_directory(path: &Path, evidence: &Path) -> Result<PathBuf> {
    let ancestor = path
        .ancestors()
        .find(|entry| entry.exists())
        .context("benchmark output has no existing ancestor")?;
    ensure!(
        !ancestor.canonicalize()?.starts_with(evidence),
        "benchmark output cannot target the audit evidence directory"
    );
    fs::create_dir_all(path)?;
    let target = path.canonicalize()?;
    ensure!(
        !target.starts_with(evidence),
        "benchmark output cannot target the audit evidence directory"
    );
    Ok(target)
}

async fn output(command: &mut Command) -> Result<String> {
    let output = command.output().await?;
    ensure!(
        output.status.success(),
        "host command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

async fn host() -> Result<Host> {
    ensure!(cfg!(windows), "official M0 results require Windows");
    let raw = output(Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command",
        r"[Console]::OutputEncoding = [Text.Encoding]::UTF8; @{
        timestamp_utc = [DateTime]::UtcNow.ToString('o')
        cpu_model = (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').ProcessorNameString.Trim()
        host_os = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription
        } | ConvertTo-Json -Compress"
    ])).await?;
    serde_json::from_str(&raw).context("decode host metadata")
}

fn source_fingerprint(root: &Path) -> Result<String> {
    fn files(path: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                files(&entry.path(), paths)?;
            } else {
                paths.push(entry.path());
            }
        }
        Ok(())
    }
    let mut paths = vec![
        root.join("Cargo.toml"),
        root.join("Cargo.lock"),
        root.join("rust-toolchain.toml"),
    ];
    files(&root.join("crates"), &mut paths)?;
    files(&root.join("proto"), &mut paths)?;
    paths.sort();
    let mut digest = Sha256::new();
    for path in paths {
        let name = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = fs::read(path)?;
        digest.update((name.len() as u64).to_le_bytes());
        digest.update(name.as_bytes());
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Ok(hex::encode(digest.finalize().as_slice()))
}

fn verdict(pass: bool) -> &'static str {
    if pass { "PASS" } else { "FAIL" }
}

fn markdown(report: &Value, prior: Option<&Value>) -> Result<String> {
    let num = |value: &Value| value.as_f64().unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or("unavailable").to_owned();
    let state = |case: &Value| verdict(case["pass"].as_bool().unwrap_or_default());
    let cases = |key: &str| {
        report[key]["cases"]
            .as_array()
            .expect("report has workload cases")
    };
    let mut md = String::new();
    writeln!(md, "# M0 Rust benchmark baseline\n")?;
    writeln!(
        md,
        "UTC run time {}. Windows host {}. CPU {}. Profile `release`. Seed `{}`.\n",
        text(&report["timestamp_utc"]),
        text(&report["host_os"]),
        text(&report["cpu_model"]),
        text(&report["seed"])
    )?;
    writeln!(
        md,
        "Compiler `{}`. Git commit {}. Source fingerprint `{}`.\n",
        text(&report["rustc_version"]),
        text(&report["git_commit"]),
        text(&report["source_sha256"])
    )?;
    writeln!(md, "## W1 memory\n")?;
    writeln!(
        md,
        "| State | Samples | Working set p50 / peak MiB | Private p50 / peak MiB | Private increment per session MiB | Gate |"
    )?;
    writeln!(md, "|---|---:|---:|---:|---:|---|")?;
    for row in cases("W1_memory") {
        let rss = &row["working_set_mib"];
        let private = &row["private_mib"];
        let inc = row["incremental_private_mib_per_session"]
            .as_f64()
            .map_or("—".into(), |value| format!("{value:.3}"));
        writeln!(
            md,
            "| {} | {} | {:.3} / {:.3} | {:.3} / {:.3} | {} | {} |",
            text(&row["name"]),
            private["count"],
            num(&rss["p50"]),
            num(&rss["max"]),
            num(&private["p50"]),
            num(&private["max"]),
            inc,
            state(row)
        )?;
    }
    writeln!(
        md,
        "\nBudgets are 64 MiB peak idle private bytes and 1.5 MiB incremental private bytes per session. The increment uses peak active private memory minus median idle private memory. Windows sampled `WorkingSetSize` and `PrivateUsage` after a 5 s warmup, every 500 ms.\n"
    )?;
    writeln!(md, "## W2 cold startup\n")?;
    let startup = &report["W2_startup"]["latency_ms"];
    writeln!(
        md,
        "| Processes | Min ms | p50 ms | p95 ms | p99 ms | Max ms | p95 budget | Gate |"
    )?;
    writeln!(md, "|---:|---:|---:|---:|---:|---:|---:|---|")?;
    writeln!(
        md,
        "| {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | 500 ms | {} |\n",
        startup["count"],
        num(&startup["min"]),
        num(&startup["p50"]),
        num(&startup["p95"]),
        num(&startup["p99"]),
        num(&startup["max"]),
        state(&report["W2_startup"])
    )?;
    writeln!(
        md,
        "Each subprocess parsed CLI arguments, verified and decoded 118 synthetic catalog JSONs, opened a fresh SQLite database in WAL mode, ran migrations, and bound an ephemeral loopback port. The OS page cache was left in its normal state.\n"
    )?;
    writeln!(md, "## W3 Prost and framing\n")?;
    writeln!(
        md,
        "| Case | Frames | Frames/s | Payload MiB/s | Mean ns | p95 ns | Plain / actual wire bytes per batch | Ratio | Gate |"
    )?;
    writeln!(md, "|---|---:|---:|---:|---:|---:|---:|---:|---|")?;
    for row in cases("W3_serialization") {
        let timing = &row["stats_ns"];
        writeln!(
            md,
            "| {} | {} | {:.0} | {:.2} | {:.0} | {:.0} | {} / {} | {:.2} | {} |",
            text(&row["name"]),
            timing["count"],
            num(&row["ops_per_second"]),
            num(&row["payload_mib_per_second"]),
            num(&timing["mean"]),
            num(&timing["p95"]),
            row["raw_wire_bytes_per_batch"],
            row["wire_bytes_per_batch"],
            num(&row["raw_to_wire_ratio"]),
            state(row)
        )?;
    }
    writeln!(
        md,
        "\nThe contract sets no numeric throughput budget. The gate requires every round trip to preserve the protobuf body and framing.\n"
    )?;
    writeln!(md, "## W4 loopback RPC\n")?;
    writeln!(
        md,
        "| Case | Samples | p50 µs | p95 µs | p99 µs | p99.9 µs | Max µs | Requests/s | Dropped or corrupt | Gate |"
    )?;
    writeln!(md, "|---|---:|---:|---:|---:|---:|---:|---:|---:|---|")?;
    for row in cases("W4_loopback_rpc") {
        let timing = &row["latency_us"];
        writeln!(
            md,
            "| {} | {} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {} | {} |",
            text(&row["name"]),
            timing["count"],
            num(&timing["p50"]),
            num(&timing["p95"]),
            num(&timing["p99"]),
            num(&timing["p999"]),
            num(&timing["max"]),
            num(&row["requests_per_second"]),
            row["dropped_or_corrupt"],
            state(row)
        )?;
    }
    writeln!(
        md,
        "\nEach case discarded 100 warmups. The contract sets no numeric latency budget. The gate requires successful replies, correct order and correlation, exact payload checks, and zero dropped or corrupt frames."
    )?;
    writeln!(md, "\n## Fixture scope\n")?;
    writeln!(
        md,
        "The fixtures use 27 characters, 81 outfits, 4,096 gear instances, 4,396 stackables, and 29 initial garden placements. The server shares a read-only synthetic inventory input and sends its compressed chunks on each boot. Profile sign and placed furniture are queried from SQLite, and the mutating RPCs write through the application transaction boundary. A Tier 3 synthetic profile supplies the representative owner-scale session; nine Tier 2 synthetic profiles complete `active_10`. The reserved owner identity is excluded from benchmark data."
    )?;
    if let Some(prior) = prior {
        let earlier = num(&prior["W2_startup"]["latency_ms"]["p95"]);
        let delta = num(&startup["p95"]) - earlier;
        writeln!(
            md,
            "\nPrevious baseline {} recorded startup p95 {:.3} ms. Change {delta:+.3} ms.",
            text(&prior["timestamp_utc"]),
            earlier
        )?;
    } else {
        writeln!(md, "\nThis run established the first baseline.")?;
    }
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_and_output_names_cannot_target_retained_evidence() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let evidence = root.join("evidence");
        fs::create_dir(&evidence).unwrap();
        assert!(output_directory(&evidence.join("new"), &evidence).is_err());
        assert!(!evidence.join("new").exists());
        assert_eq!(scratch_owner("bench-125-1234"), Some(125));
        for name in ["logs", "bench-notes", "bench-125-1234-retained", "bench-1"] {
            assert!(scratch_owner(name).is_none());
        }
    }

    #[test]
    fn benchmark_markdown_reports_utf8_units_and_missing_values() {
        let report = serde_json::json!({
            "W1_memory": {"cases": [{}]},
            "W3_serialization": {"cases": []},
            "W4_loopback_rpc": {"cases": []}
        });
        let output = markdown(&report, None).unwrap();
        assert!(output.contains("| — |"));
        assert!(output.contains("p50 µs"));
        assert!(!output.contains("Âµ") && !output.contains("â€"));
    }
}
