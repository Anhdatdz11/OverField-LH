use anyhow::{Result, ensure};
use lh_net::{FLAG_COMPRESS, Frame, FrameCodec};
use lh_proto::{commands as cmd, pb};
use lh_types::MsgId;
use prost::Message;
use serde::Serialize;
use std::{
    hint::black_box,
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::task::JoinSet;
use tokio_util::{
    codec::{Decoder, Encoder},
    sync::CancellationToken,
};

use super::{
    client::Client,
    process::{MemoryProbe, Server},
};
use crate::fixture::{self, OK};

#[derive(Serialize)]
pub struct Distribution {
    count: usize,
    min: f64,
    mean: f64,
    p50: f64,
    pub p95: f64,
    p99: f64,
    p999: f64,
    max: f64,
}

pub fn distribution(mut samples: Vec<f64>) -> Distribution {
    samples.sort_by(f64::total_cmp);
    let count = samples.len();
    let pick = |rank: usize| samples[(count * rank).div_ceil(1000) - 1];
    Distribution {
        count,
        min: samples[0],
        mean: samples.iter().sum::<f64>() / count as f64,
        p50: pick(500),
        p95: pick(950),
        p99: pick(990),
        p999: pick(999),
        max: samples[count - 1],
    }
}

#[derive(Serialize)]
pub struct MemoryState {
    name: &'static str,
    sessions: usize,
    samples: Vec<(u64, u64)>,
    pub private_mib: Distribution,
    working_set_mib: Distribution,
    pub incremental_private_mib_per_session: Option<f64>,
    pub pass: bool,
}

pub async fn memory(server: &Server) -> Result<Vec<MemoryState>> {
    let mut probe = MemoryProbe::start(server.id()?)?;
    let mut clients = Vec::new();
    let mut states = Vec::<MemoryState>::new();
    for (sessions, name) in [
        (0, "idle_cold"),
        (1, "active_1"),
        (10, "active_10"),
        (100, "active_100"),
    ] {
        while clients.len() < sessions {
            clients.push(Client::boot(server.addr, clients.len().try_into()?).await?);
        }
        let cancellation = CancellationToken::new();
        let mut jobs = JoinSet::new();
        for (i, mut client) in clients.drain(..).enumerate() {
            let cancellation = cancellation.clone();
            jobs.spawn(async move {
                let mut ticks = tokio::time::interval(Duration::from_secs(5));
                let mut tick = 0i64;
                loop {
                    tokio::select! {
                        biased;
                        () = cancellation.cancelled() => break,
                        _ = ticks.tick() => {
                            client.ping(1_700_000_000_000 + tick).await?;
                            if sessions == 100 {
                                client.sign(format!("memory fixture {tick}")).await?;
                                client.place(10_000 + tick).await?;
                            }
                            tick += 1;
                        }
                    }
                }
                Ok::<_, anyhow::Error>((i, client))
            });
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        let mut samples = Vec::new();
        let mut sample_ticks = tokio::time::interval(Duration::from_millis(500));
        for _ in 0..10 {
            sample_ticks.tick().await;
            samples.push(probe.sample().await?);
        }
        cancellation.cancel();
        let mut recovered = Vec::new();
        while let Some(job) = jobs.join_next().await {
            recovered.push(job??);
        }
        recovered.sort_by_key(|(i, _)| *i);
        clients.extend(recovered.into_iter().map(|(_, client)| client));
        let mib = |bytes| bytes as f64 / (1024. * 1024.);
        let private_mib = distribution(samples.iter().map(|&(_, private)| mib(private)).collect());
        let working_set_mib =
            distribution(samples.iter().map(|&(working, _)| mib(working)).collect());
        let incremental_private_mib_per_session = states
            .first()
            .map(|idle| (private_mib.max - idle.private_mib.p50).max(0.) / sessions as f64);
        let pass =
            incremental_private_mib_per_session.map_or(private_mib.max <= 64., |per| per <= 1.5);
        states.push(MemoryState {
            name,
            sessions,
            samples,
            private_mib,
            working_set_mib,
            incremental_private_mib_per_session,
            pass,
        });
    }
    probe.stop().await?;
    Ok(states)
}

#[derive(Serialize)]
pub struct Serialization {
    name: &'static str,
    stats_ns: Distribution,
    ops_per_second: f64,
    payload_mib_per_second: f64,
    raw_bytes_per_batch: usize,
    wire_bytes_per_batch: usize,
    raw_wire_bytes_per_batch: usize,
    raw_to_wire_ratio: f64,
    pub pass: bool,
}

pub fn serialization() -> Result<Vec<Serialization>> {
    let ping = pb::PlayerPingReq {
        client_time_ms: 1_700_000_000_000,
    };
    let pong = pb::PlayerPingRsp {
        status: OK,
        client_time_ms: ping.client_time_ms,
        server_time_ms: ping.client_time_ms,
    };
    let main = fixture::main_data(1, "Synthetic profile".into(), 1_500_000, String::new());
    let inventory = fixture::inventory()?;
    let batch: Vec<_> = inventory
        .iter()
        .map(|message| (cmd::PACK_NOTICE, message))
        .collect();
    Ok(vec![
        ping_serialization(&ping, &pong)?,
        measure(
            "main_data_anhdat_frame",
            &[(cmd::PLAYER_MAIN_DATA_RSP, &main)],
            false,
        )?,
        measure("pack_notice_chunked_raw", &batch, false)?,
        measure("pack_notice_chunked_snappy", &batch, true)?,
    ])
}

fn ping_serialization(ping: &pb::PlayerPingReq, pong: &pb::PlayerPingRsp) -> Result<Serialization> {
    let mut codec = FrameCodec::default();
    let mut buffer = bytes::BytesMut::new();
    let (mut raw_bytes, mut wire_bytes) = (0, 0);
    let mut times = Vec::new();
    for _ in 0..250 {
        let (duration, raw, wire) =
            codec_round_trip(&mut codec, &mut buffer, cmd::PLAYER_PING_REQ, ping, false)?;
        times.push(duration);
        let (response_time, response_raw, response_wire) =
            codec_round_trip(&mut codec, &mut buffer, cmd::PLAYER_PING_RSP, pong, false)?;
        times.push(response_time);
        (raw_bytes, wire_bytes) = (raw + response_raw, wire + response_wire);
    }
    Ok(summarize(
        "ping_roundtrip_frame",
        times,
        250,
        raw_bytes,
        wire_bytes,
        wire_bytes,
    ))
}

fn measure<M: Message + Default + PartialEq>(
    name: &'static str,
    messages: &[(MsgId, &M)],
    compress: bool,
) -> Result<Serialization> {
    let mut codec = FrameCodec::default();
    let mut buffer = bytes::BytesMut::new();
    let mut times = Vec::new();
    let mut sizes = (0, 0);
    let mut raw_wire = 0;
    for &(id, message) in messages {
        let (_, _, wire) = codec_round_trip(&mut codec, &mut buffer, id, message, false)?;
        raw_wire += wire;
    }
    for _ in 0..250 {
        sizes = (0, 0);
        for &(id, message) in messages {
            let (duration, raw, wire) =
                codec_round_trip(&mut codec, &mut buffer, id, message, compress)?;
            times.push(duration);
            sizes.0 += raw;
            sizes.1 += wire;
        }
    }
    Ok(summarize(name, times, 250, sizes.0, sizes.1, raw_wire))
}

fn codec_round_trip<M: Message + Default + PartialEq>(
    codec: &mut FrameCodec,
    buffer: &mut bytes::BytesMut,
    id: MsgId,
    message: &M,
    compress: bool,
) -> Result<(f64, usize, usize)> {
    let start = Instant::now();
    let mut original = Frame::message(id, 1, 1, black_box(message));
    let raw = original.body.len();
    original.head.flag = if compress { FLAG_COMPRESS } else { 0 };
    codec.encode(original, buffer)?;
    let wire = buffer.len();
    let decoded = codec.decode(buffer)?.expect("encoded frame is complete");
    let recovered = decoded.decode_message::<M>()?;
    let elapsed_ns = start.elapsed().as_secs_f64() * 1e9;
    ensure!(&recovered == message && decoded.msg_id() == id && buffer.is_empty());
    Ok((elapsed_ns, raw, wire))
}

fn summarize(
    name: &'static str,
    times: Vec<f64>,
    batches: usize,
    raw: usize,
    wire: usize,
    raw_wire: usize,
) -> Serialization {
    let seconds = times.iter().sum::<f64>() / 1e9;
    let ops_per_second = times.len() as f64 / seconds;
    Serialization {
        name,
        stats_ns: distribution(times),
        ops_per_second,
        payload_mib_per_second: raw as f64 * batches as f64 / (1024. * 1024.) / seconds,
        raw_bytes_per_batch: raw,
        wire_bytes_per_batch: wire,
        raw_wire_bytes_per_batch: raw_wire,
        raw_to_wire_ratio: raw_wire as f64 / wire as f64,
        pass: true,
    }
}

#[derive(Serialize)]
pub struct Rpc {
    name: &'static str,
    latency_us: Distribution,
    warmup: usize,
    requests_per_second: f64,
    dropped_or_corrupt: usize,
    pub pass: bool,
}

pub async fn rpc(addr: SocketAddr) -> Result<Vec<Rpc>> {
    let mut boot_stats = Vec::new();
    for index in 0..200 {
        let start = Instant::now();
        Client::boot(addr, 0).await?;
        if index >= 100 {
            boot_stats.push(micros(start));
        }
    }
    let mut ping = Vec::new();
    let mut sign = Vec::new();
    let mut furniture = Vec::new();
    let mut client = Client::boot(addr, 0).await?;
    for i in 0..1100 {
        let start = Instant::now();
        client.ping(1_700_000_000_000 + i).await?;
        if i >= 100 {
            ping.push(micros(start));
        }
    }
    for i in 0..1100 {
        let text = format!("synthetic signature {i}");
        let start = Instant::now();
        client.sign(text).await?;
        if i >= 100 {
            sign.push(micros(start));
        }
    }
    for i in 0..1100 {
        let start = Instant::now();
        client.place(1_000 + i).await?;
        if i >= 100 {
            furniture.push(micros(start));
        }
    }
    Ok([
        ("rpc_ping_steady", ping),
        ("rpc_m1_boot_sequence", boot_stats),
        ("rpc_persisted_mutation_sign", sign),
        ("rpc_persisted_mutation_furniture", furniture),
    ]
    .into_iter()
    .map(|(name, samples)| {
        let requests_per_second = samples.len() as f64 * 1e6 / samples.iter().sum::<f64>();
        Rpc {
            name,
            latency_us: distribution(samples),
            warmup: 100,
            requests_per_second,
            dropped_or_corrupt: 0,
            pass: true,
        }
    })
    .collect())
}

fn micros(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e6
}
