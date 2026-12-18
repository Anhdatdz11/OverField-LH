use lh_proto::pb;
use prost::Message;

// The IDs were enumerated by catalog-smoke against the pinned CN November catalog.
pub(crate) const UNLOCK_IDS: [u32; 67] = [
    100000000, 100000001, 100000002, 100000003, 100000004, 100000005, 100000006, 100000007,
    100000008, 100000009, 100000010, 100000011, 100000012, 100000013, 100000014, 100000015,
    100000016, 100000017, 100000018, 100000021, 100000022, 100000023, 100000024, 100000025,
    100000026, 100000027, 100000028, 100000029, 100000030, 100000031, 100000032, 100000033,
    100000034, 100000035, 100000036, 100000037, 100000038, 100000039, 100000040, 100000041,
    100000042, 100000043, 100000044, 100000045, 100000046, 100000047, 100000048, 100001001,
    100001002, 100001003, 100001004, 100001005, 100001006, 100001007, 100001008, 100001009,
    100001010, 100001011, 100001012, 100001013, 100001014, 101000000, 101000001, 101000002,
    101000003, 101000004, 101000005,
];

pub(super) fn representative_posters() -> impl Iterator<Item = pb::ItemDetail> {
    (1..=3349).map(|instance_id| {
        let poster_id = 54_000_000 + instance_id % 192;
        item(
            poster_id,
            pb::EBagItemTag::Poster,
            pb::item_info::Item::Poster(pb::PosterInstance {
                poster_id,
                instance_id,
                wearer_id: if instance_id <= 81 {
                    401001 + instance_id % 27
                } else {
                    0
                },
                star: 1 + instance_id % 5,
            }),
        )
    })
}

pub(super) fn representative_tokens() -> impl Iterator<Item = pb::ItemDetail> {
    UNLOCK_IDS.into_iter().map(|item_id| {
        item(
            item_id,
            pb::EBagItemTag::UnlockItem,
            pb::item_info::Item::BaseItem(pb::BaseItem { item_id, num: 1 }),
        )
    })
}

fn item(item_id: u32, tag: pb::EBagItemTag, item: pb::item_info::Item) -> pb::ItemDetail {
    pb::ItemDetail {
        main_item: Some(pb::ItemInfo {
            item_id,
            item_tag: tag as i32,
            item: Some(item),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn pack_notice_3349_poster_encoded_len_and_snappy_feasibility() {
    let notice = |items| pb::PackNotice {
        status: pb::StatusCode::Ok as i32,
        items,
        ..Default::default()
    };
    let baseline = notice(Vec::new()).encoded_len();
    let posters = notice(representative_posters().collect()).encoded_len() - baseline;
    let tokens = notice(representative_tokens().collect()).encoded_len() - baseline;
    let pack = notice(
        representative_posters()
            .chain(representative_tokens())
            .collect(),
    );
    let encoded = pack.encode_to_vec();
    let snappy = snap::raw::Encoder::new().compress_vec(&encoded).unwrap();
    let header = pb::PacketHead {
        packet_id: 2,
        msg_id: 1400,
        flag: 1,
        body_len: snappy.len().try_into().unwrap(),
        seq_id: 4,
        ..Default::default()
    };
    assert_eq!(pack.encoded_len(), encoded.len());
    assert_eq!(encoded.len(), posters + tokens + baseline);
    assert_eq!(
        snap::raw::Decoder::new().decompress_vec(&snappy).unwrap(),
        encoded
    );
    println!(
        "posters=3349 wrapped_poster_bytes={posters} average={:.6} tokens=67 wrapped_token_bytes={tokens} average={:.6} base_bytes={baseline}",
        posters as f64 / 3349.0,
        tokens as f64 / 67.0
    );
    println!(
        "prost_uncompressed={} snappy_body={} snappy_full_frame={} target=32768 transport_cap={}",
        encoded.len(),
        snappy.len(),
        2 + header.encoded_len() + snappy.len(),
        lh_net::BODY_CAP
    );
    assert!(
        encoded.len() > 32768,
        "if feasible the priority contract must be re-evaluated"
    );
}
