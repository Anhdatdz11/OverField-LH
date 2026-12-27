#![forbid(unsafe_code)]

use bytes::{Buf, BufMut, Bytes, BytesMut};
use lh_proto::{
    RpcOutcomeClass, classify_outcome,
    pb::{GetPosterRsp, ItemDetail, PackNotice, PacketHead, PosterInstance},
};
use lh_types::MsgId;
use prost::Message;
use snap::raw::{Decoder as SnappyDecoder, Encoder as SnappyEncoder, decompress_len};
use std::io;
use tokio::net::TcpStream;
use tokio_util::codec::{Decoder, Encoder, Framed};

pub const BODY_CAP: usize = 49_152;
pub const INBOUND_PHOTO_UPLOAD_MSG_ID: u32 = 2551;
pub const INBOUND_PHOTO_UPLOAD_BODY_CAP: usize = 1_024_000;
pub const SCENE_DATA_NOTICE_MSG_ID: u32 = 1016;
pub const HEAD_CAP: usize = 4096;
pub const FLAG_COMPRESS: u32 = 1;
const PACK_CHUNK: usize = 32 * 1024;

pub const fn inbound_body_cap(msg_id: u32) -> usize {
    if msg_id == INBOUND_PHOTO_UPLOAD_MSG_ID {
        INBOUND_PHOTO_UPLOAD_BODY_CAP
    } else {
        BODY_CAP
    }
}

/// Chunk encoded item fields without imposing temp-pack semantics.
pub fn chunk_pack_items(
    items: impl IntoIterator<Item = ItemDetail>,
    status: i32,
) -> io::Result<Vec<PackNotice>> {
    let empty = || PackNotice {
        status,
        ..Default::default()
    };
    let base = empty().encoded_len();
    let mut notice = empty();
    let mut size = base;
    let mut chunks = Vec::new();
    for item in items {
        let len = item.encoded_len();
        let added = 1 + prost::length_delimiter_len(len) + len;
        if added + base > PACK_CHUNK {
            return Err(invalid("item exceeds the PackNotice chunk limit"));
        }
        if size + added > PACK_CHUNK {
            chunks.push(std::mem::replace(&mut notice, empty()));
            size = base;
        }
        notice.items.push(item);
        size += added;
    }
    chunks.push(notice);
    Ok(chunks)
}

/// Split the poster list into numbered pages. No posters, no pages.
pub fn chunk_posters(posters: Vec<PosterInstance>, status: i32) -> io::Result<Vec<GetPosterRsp>> {
    let total_num = u32::try_from(posters.len()).map_err(invalid)?;
    let page = |posters, end_index| GetPosterRsp {
        status,
        posters,
        total_num,
        end_index,
    };
    // The page counters are at their longest on the last page.
    let base = page(Vec::new(), total_num).encoded_len();
    let mut pages = Vec::new();
    let mut current = Vec::new();
    let mut size = base;
    let mut sent = 0;
    for poster in posters {
        let len = poster.encoded_len();
        let added = 1 + prost::length_delimiter_len(len) + len;
        if size + added > PACK_CHUNK {
            pages.push(page(std::mem::take(&mut current), sent));
            size = base;
        }
        current.push(poster);
        size += added;
        sent += 1;
    }
    if !current.is_empty() {
        pages.push(page(current, sent));
    }
    Ok(pages)
}

#[derive(Debug)]
pub struct Frame {
    pub head: PacketHead,
    /// Plain protobuf bytes, irrespective of the wire compression flag.
    pub body: Bytes,
}

impl Frame {
    pub fn message(id: MsgId, packet: u32, seq: u32, message: &impl Message) -> Self {
        Self {
            head: PacketHead {
                msg_id: id.0,
                packet_id: packet,
                seq_id: seq,
                ..PacketHead::default()
            },
            body: message.encode_to_vec().into(),
        }
    }

    pub const fn msg_id(&self) -> MsgId {
        MsgId(self.head.msg_id)
    }

    pub fn decode_message<M: Message + Default>(&self) -> io::Result<M> {
        M::decode(self.body.clone()).map_err(invalid)
    }
}

pub struct FrameCodec {
    pending: Option<PacketHead>,
    compressor: SnappyEncoder,
    decompressor: SnappyDecoder,
}

impl Default for FrameCodec {
    fn default() -> Self {
        Self {
            pending: None,
            compressor: SnappyEncoder::new(),
            decompressor: SnappyDecoder::new(),
        }
    }
}

impl Decoder for FrameCodec {
    type Item = Frame;
    type Error = io::Error;

    fn decode(&mut self, input: &mut BytesMut) -> io::Result<Option<Frame>> {
        if self.pending.is_none() {
            if input.len() < 2 {
                return Ok(None);
            }
            let header_size = usize::from(u16::from_be_bytes([input[0], input[1]]));
            validate_header_size(header_size)?;
            if input.len() < 2 + header_size {
                return Ok(None);
            }
            let head = PacketHead::decode(&input[2..2 + header_size]).map_err(invalid)?;
            validate_header(&head)?;
            let cap = inbound_body_cap(head.msg_id);
            enforce_inbound_cap(&head, head.body_len as usize, None, cap, "wire_len")?;
            input.advance(2 + header_size);
            self.pending = Some(head);
        }

        let head = self.pending.as_ref().expect("header is available");
        let body_len = head.body_len as usize;
        if input.len() < body_len {
            return Ok(None);
        }
        let cap = inbound_body_cap(head.msg_id);
        let mut body = input.split_to(body_len).freeze();
        if head.flag & FLAG_COMPRESS != 0 {
            let decoded_len = decompress_len(&body).map_err(invalid)?;
            enforce_inbound_cap(head, body_len, Some(decoded_len), cap, "decoded_len")?;
            body = self
                .decompressor
                .decompress_vec(&body)
                .map_err(invalid)?
                .into();
        }
        let taken = self.pending.take().expect("header is available");
        if taken.msg_id == INBOUND_PHOTO_UPLOAD_MSG_ID {
            tracing::info!(
                direction = "inbound",
                msg_id = taken.msg_id,
                packet_id = taken.packet_id,
                seq_id = taken.seq_id,
                flag = taken.flag,
                wire_body_len = body_len,
                decoded_len = body.len(),
                "accepted photo upload frame"
            );
        }
        Ok(Some(Frame { head: taken, body }))
    }

    fn decode_eof(&mut self, input: &mut BytesMut) -> io::Result<Option<Frame>> {
        let frame = self.decode(input)?;
        if frame.is_none() && (self.pending.is_some() || !input.is_empty()) {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated packet",
            ));
        }
        Ok(frame)
    }
}

impl Encoder<Frame> for FrameCodec {
    type Error = io::Error;

    fn encode(&mut self, Frame { mut head, body }: Frame, output: &mut BytesMut) -> io::Result<()> {
        validate_header(&head)?;
        enforce_outbound_cap(&head, body.len(), "plain_len")?;
        let body = if head.flag & FLAG_COMPRESS != 0 {
            Bytes::from(self.compressor.compress_vec(&body).map_err(invalid)?)
        } else {
            body
        };
        enforce_outbound_cap(&head, body.len(), "wire_len")?;
        head.body_len = u32::try_from(body.len()).map_err(invalid)?;
        let header_size = head.encoded_len();
        validate_header_size(header_size)?;
        let header_size = header_size as u16;
        output.reserve(2 + usize::from(header_size) + body.len());
        output.put_u16(header_size);
        head.encode(output).map_err(invalid)?;
        output.extend_from_slice(&body);
        Ok(())
    }
}

pub fn framed(stream: TcpStream) -> io::Result<Framed<TcpStream, FrameCodec>> {
    stream.set_nodelay(true)?;
    Ok(Framed::new(stream, FrameCodec::default()))
}

pub fn trace_outcome(id: MsgId, packet_id: u32, status: i32) -> RpcOutcomeClass {
    let outcome = classify_outcome(id, status);
    match outcome {
        RpcOutcomeClass::Success => tracing::debug!(
            msg_id = id.0,
            packet_id,
            status,
            outcome = "ok",
            "RPC result"
        ),
        RpcOutcomeClass::ExpectedGameplayRejection => tracing::info!(
            msg_id = id.0,
            packet_id,
            status,
            outcome = "expected_rejection",
            "RPC result"
        ),
        RpcOutcomeClass::ProtocolOrServerError => tracing::error!(
            msg_id = id.0,
            packet_id,
            status,
            outcome = "server_error",
            "RPC result"
        ),
    }
    outcome
}

fn validate_header(head: &PacketHead) -> io::Result<()> {
    // Every M1 message is a complete frame. Inventory splits only between messages.
    if head.msg_id == 0 || head.flag & !FLAG_COMPRESS != 0 || head.total_pack_count > 1 {
        return Err(invalid("unsupported packet header"));
    }
    Ok(())
}

fn validate_header_size(size: usize) -> io::Result<()> {
    if !(1..=HEAD_CAP).contains(&size) {
        return Err(invalid("packet header must be between 1 and 4096 bytes"));
    }
    Ok(())
}

fn enforce_inbound_cap(
    head: &PacketHead,
    body_len: usize,
    decoded_len: Option<usize>,
    cap: usize,
    stage: &'static str,
) -> io::Result<()> {
    let checked = decoded_len.unwrap_or(body_len);
    if checked > cap {
        tracing::warn!(
            direction = "inbound",
            stage,
            msg_id = head.msg_id,
            packet_id = head.packet_id,
            seq_id = head.seq_id,
            flag = head.flag,
            body_len,
            decoded_len,
            cap,
            "inbound frame exceeded body cap"
        );
        return Err(invalid(format!(
            "inbound frame msg_id={} stage={} len={} exceeds limit {cap}",
            head.msg_id, stage, checked
        )));
    }
    Ok(())
}

fn enforce_outbound_cap(head: &PacketHead, len: usize, stage: &'static str) -> io::Result<()> {
    let exceeds = if head.msg_id == SCENE_DATA_NOTICE_MSG_ID {
        len >= BODY_CAP
    } else {
        len > BODY_CAP
    };
    if exceeds {
        tracing::warn!(
            direction = "outbound",
            stage,
            msg_id = head.msg_id,
            packet_id = head.packet_id,
            seq_id = head.seq_id,
            flag = head.flag,
            body_len = len,
            cap = BODY_CAP,
            "outbound frame exceeded body cap"
        );
        return Err(invalid(format!(
            "outbound frame msg_id={} stage={} len={} exceeds limit {BODY_CAP}",
            head.msg_id, stage, len
        )));
    }
    Ok(())
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests;
