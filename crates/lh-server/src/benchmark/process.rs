use anyhow::{Context, Result, ensure};
use std::{
    env,
    net::SocketAddr,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

pub struct Server {
    child: Child,
    pub addr: SocketAddr,
    pub startup: Duration,
}

impl Server {
    pub async fn start(db: &Path, catalog: &Path, pin: &str, profiles: u32) -> Result<Self> {
        let start = Instant::now();
        let mut child = Command::new(env::current_exe()?)
            .arg("bench-child")
            .arg(db)
            .arg(catalog)
            .arg(pin)
            .arg(profiles.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut ready = String::new();
        let mut stdout = BufReader::new(child.stdout.take().context("no child stdout")?);
        timeout(Duration::from_secs(30), stdout.read_line(&mut ready)).await??;
        let addr = ready
            .trim()
            .strip_prefix("READY ")
            .context("benchmark server did not reach readiness")?
            .parse()?;
        let startup = start.elapsed();
        // Establish one connection before the child is admitted to the workloads.
        timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr)).await??;
        Ok(Self {
            child,
            addr,
            startup,
        })
    }

    pub fn id(&self) -> Result<u32> {
        self.child.id().context("benchmark server exited")
    }

    pub async fn stop(mut self) -> Result<()> {
        self.child.stdin.take();
        let status = timeout(Duration::from_secs(10), self.child.wait()).await??;
        ensure!(status.success(), "benchmark server exited {status}");
        Ok(())
    }
}

pub struct MemoryProbe {
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl MemoryProbe {
    pub fn start(pid: u32) -> Result<Self> {
        ensure!(
            cfg!(windows),
            "M0 memory contract uses Windows GetProcessMemoryInfo"
        );
        let work = env::current_dir()?.join(".m0-work");
        let script = Path::new("crates/lh-server/src/benchmark/windows-memory.ps1");
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script)
            .arg(pid.to_string())
            .env("TEMP", work.join("tmp"))
            .env("TMP", work.join("tmp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let input = child.stdin.take().context("missing memory probe input")?;
        let output =
            BufReader::new(child.stdout.take().context("missing memory probe output")?).lines();
        Ok(Self {
            child,
            input,
            output,
        })
    }

    pub async fn sample(&mut self) -> Result<(u64, u64)> {
        self.input.write_all(b"sample\n").await?;
        let line = timeout(Duration::from_secs(15), self.output.next_line())
            .await??
            .context("memory sampler closed without a sample")?;
        let (working_set, private) = line
            .split_once(' ')
            .context("malformed memory probe sample")?;
        Ok((working_set.parse()?, private.parse()?))
    }

    pub async fn stop(mut self) -> Result<()> {
        drop(self.input);
        let status = timeout(Duration::from_secs(10), self.child.wait()).await??;
        ensure!(status.success(), "memory probe exited {status}");
        Ok(())
    }
}
