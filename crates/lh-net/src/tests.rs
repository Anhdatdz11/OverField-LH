use super::*;
use proptest::prelude::*;

fn packet(body: impl Into<Bytes>, compress: bool) -> Frame {
    Frame {
        head: PacketHead {
            packet_id: 1,
            seq_id: 2,
            msg_id: 1007,
            flag: u32::from(compress),
            ..Default::default()
        },
        body: body.into(),
    }
}

fn unchecked_header(head: &PacketHead, body: &[u8]) -> BytesMut {
    let mut bytes = BytesMut::new();
    bytes.put_u16(head.encoded_len().try_into().unwrap());
    head.encode(&mut bytes).unwrap();
    bytes.extend_from_slice(body);
    bytes
}

proptest! {
    #[test]
    fn fragmented_and_concatenated_frames(
        body in proptest::collection::vec(any::<u8>(), 0..3500),
        read_size in 1..=600usize,
        compress in any::<bool>(),
    ) {
        let mut codec = FrameCodec::default();
        let mut wire = BytesMut::new();
        codec.encode(packet(body.clone(), compress), &mut wire).unwrap();
        codec.encode(packet(&b"next"[..], false), &mut wire).unwrap();
        let mut input = BytesMut::new();
        let mut frames = Vec::new();
        for bytes in wire.chunks(read_size) {
            input.extend_from_slice(bytes);
            while let Some(frame) = codec.decode(&mut input).unwrap() { frames.push(frame); }
        }
        prop_assert_eq!(frames.len(), 2);
        prop_assert_eq!(&frames[0].body[..], &body[..]);
        prop_assert_eq!(&frames[1].body[..], b"next");
        prop_assert_eq!(frames[0].head.flag, u32::from(compress));
        prop_assert!(codec.decode_eof(&mut input).unwrap().is_none());
    }

    #[test]
    fn arbitrary_input_is_bounded(input in proptest::collection::vec(any::<u8>(), 0..512)) {
        let mut bytes = BytesMut::from(&input[..]);
        let got = FrameCodec::default().decode_eof(&mut bytes);
        if let Ok(Some(frame)) = got {
            prop_assert!(frame.body.len() <= BODY_CAP);
        }
    }
}

#[test]
fn caps_apply_to_wire_and_decompressed_bytes() {
    let mut codec = FrameCodec::default();
    for compress in [false, true] {
        let mut bytes = BytesMut::new();
        codec
            .encode(packet(vec![7; BODY_CAP], compress), &mut bytes)
            .unwrap();
        assert_eq!(
            codec.decode(&mut bytes).unwrap().unwrap().body.len(),
            BODY_CAP
        );
        assert!(
            codec
                .encode(packet(vec![7; BODY_CAP + 1], compress), &mut bytes)
                .is_err()
        );
        assert!(bytes.is_empty());
    }
    let compressed = SnappyEncoder::new()
        .compress_vec(&vec![3; BODY_CAP + 1])
        .unwrap();
    let head = PacketHead {
        msg_id: 1007,
        body_len: compressed.len() as u32,
        flag: FLAG_COMPRESS,
        ..Default::default()
    };
    assert!(
        FrameCodec::default()
            .decode(&mut unchecked_header(&head, &compressed))
            .is_err()
    );
    let head = PacketHead {
        flag: 0,
        body_len: BODY_CAP as u32 + 1,
        ..head
    };
    assert!(
        FrameCodec::default()
            .decode(&mut unchecked_header(&head, &[]))
            .is_err()
    );
}

#[test]
fn malformed_header_compressed_block_and_truncation_are_rejected() {
    for raw in [&[0, 0][..], &[0, 1, 255][..]] {
        assert!(
            FrameCodec::default()
                .decode(&mut BytesMut::from(raw))
                .is_err()
        );
    }
    let head = PacketHead {
        msg_id: 1007,
        body_len: 2,
        flag: FLAG_COMPRESS,
        ..Default::default()
    };
    assert!(
        FrameCodec::default()
            .decode(&mut unchecked_header(&head, &[255; 2]))
            .is_err()
    );
    let head = PacketHead { flag: 0, ..head };
    assert_eq!(
        FrameCodec::default()
            .decode_eof(&mut unchecked_header(&head, &[]))
            .unwrap_err()
            .kind(),
        io::ErrorKind::UnexpectedEof,
    );
}

#[test]
fn encryption_and_multiple_packets_are_rejected_in_both_directions() {
    for (flag, total_pack_count) in [(2, 0), (0, 2)] {
        let mut frame = packet(Bytes::new(), false);
        frame.head.flag = flag;
        frame.head.total_pack_count = total_pack_count;
        let mut wire = unchecked_header(&frame.head, &[]);
        let mut codec = FrameCodec::default();
        assert_eq!(
            codec.decode(&mut wire).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            codec
                .encode(frame, &mut BytesMut::new())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn overlong_header_is_rejected_from_the_prefix_alone() {
    let mut codec = FrameCodec::default();
    let mut prefix = BytesMut::from(&4096u16.to_be_bytes()[..]);
    assert!(codec.decode(&mut prefix).unwrap().is_none());
    let mut prefix = BytesMut::from(&4097u16.to_be_bytes()[..]);
    assert!(
        matches!(codec.decode(&mut prefix), Err(error) if error.kind() == io::ErrorKind::InvalidData)
    );
}

#[test]
fn inventory_chunks_preserve_order_and_stay_under_the_body_cap() {
    let items = (1..=8492)
        .map(|item_id| ItemDetail {
            main_item: Some(lh_proto::pb::ItemInfo {
                item_id,
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let chunks = chunk_pack_items(items.clone(), 1).unwrap();
    assert!(chunks.len() > 1);
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk.encoded_len() <= 32768 && !chunk.items.is_empty())
    );
    assert_eq!(
        chunks
            .into_iter()
            .flat_map(|chunk| chunk.items)
            .collect::<Vec<_>>(),
        items
    );
}

#[test]
fn photowall_inbound_upload_cap_is_split_from_outbound_and_1016_limits() {
    let mut codec = FrameCodec::default();
    let photo_frame = |len: usize, compress: bool| Frame {
        head: PacketHead {
            packet_id: 7,
            seq_id: 3,
            msg_id: INBOUND_PHOTO_UPLOAD_MSG_ID,
            flag: u32::from(compress),
            ..Default::default()
        },
        body: Bytes::from(vec![0xAB; len]),
    };

    for size in [
        BODY_CAP - 1,
        BODY_CAP,
        BODY_CAP + 1,
        65_536,
        524_288,
        INBOUND_PHOTO_UPLOAD_BODY_CAP,
    ] {
        for compress in [false, true] {
            let f = photo_frame(size, compress);
            let wire_body = if compress {
                SnappyEncoder::new().compress_vec(&f.body).unwrap()
            } else {
                f.body.to_vec()
            };
            let head = PacketHead {
                body_len: wire_body.len() as u32,
                ..f.head
            };
            let mut raw = unchecked_header(&head, &wire_body);
            let decoded = codec.decode(&mut raw).unwrap().unwrap();
            assert_eq!(decoded.head.msg_id, INBOUND_PHOTO_UPLOAD_MSG_ID);
            assert_eq!(decoded.body.len(), size);
        }
    }

    // Reject inbound 2551 > 1,024,000 (wire and decompressed snappy bomb), with msg_id in error.
    let too_big_wire = PacketHead {
        msg_id: INBOUND_PHOTO_UPLOAD_MSG_ID,
        body_len: (INBOUND_PHOTO_UPLOAD_BODY_CAP + 1) as u32,
        ..Default::default()
    };
    let err = codec
        .decode(&mut unchecked_header(&too_big_wire, &[]))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("2551"));

    let bomb = SnappyEncoder::new()
        .compress_vec(&vec![5; INBOUND_PHOTO_UPLOAD_BODY_CAP + 1])
        .unwrap();
    let bomb_head = PacketHead {
        msg_id: INBOUND_PHOTO_UPLOAD_MSG_ID,
        flag: FLAG_COMPRESS,
        body_len: bomb.len() as u32,
        ..Default::default()
    };
    let err = codec
        .decode(&mut unchecked_header(&bomb_head, &bomb))
        .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(err.to_string().contains("2551"));

    // Outbound 1016 SceneDataNotice MUST stay strictly < BODY_CAP (49,151 passes; 49,152 rejected).
    for compress in [false, true] {
        let ok_1016 = Frame {
            head: PacketHead {
                packet_id: 1,
                seq_id: 1,
                msg_id: SCENE_DATA_NOTICE_MSG_ID,
                flag: u32::from(compress),
                ..Default::default()
            },
            body: Bytes::from(vec![9; BODY_CAP - 1]),
        };
        assert!(codec.encode(ok_1016, &mut BytesMut::new()).is_ok());

        let bad_1016 = Frame {
            head: PacketHead {
                packet_id: 1,
                seq_id: 1,
                msg_id: SCENE_DATA_NOTICE_MSG_ID,
                flag: u32::from(compress),
                ..Default::default()
            },
            body: Bytes::from(vec![9; BODY_CAP]),
        };
        assert_eq!(
            codec
                .encode(bad_1016, &mut BytesMut::new())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn posters_are_paged_in_order_and_the_last_page_is_complete() {
    assert!(chunk_posters(Vec::new(), 1).unwrap().is_empty());
    for count in [1, 1_700, 3_587] {
        let posters: Vec<_> = (1..=count)
            .map(|instance_id| lh_proto::pb::PosterInstance {
                poster_id: 54_000_000 + instance_id % 192,
                instance_id,
                wearer_id: instance_id % 3 * 401_001,
                star: 5,
            })
            .collect();
        let pages = chunk_posters(posters.clone(), 1).unwrap();
        let mut end = 0;
        for page in &pages {
            assert!(!page.posters.is_empty() && page.encoded_len() <= PACK_CHUNK);
            end += page.posters.len() as u32;
            assert_eq!((page.end_index, page.total_num), (end, count));
        }
        assert_eq!(end, count);
        let sent: Vec<_> = pages.into_iter().flat_map(|page| page.posters).collect();
        assert_eq!(sent, posters);
    }
}
