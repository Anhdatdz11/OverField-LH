use anyhow::{Result, bail};
use lh_application::handlers::companions_and_dispatch::pet_to_wire;
use lh_application::handlers::item_ops::{
    gear_to_item_info, stack_tag as app_stack_tag, treasure_map_detail, treasure_map_instance_id,
};
use lh_application::state::{Gear, Inventory, MainDataExtras, Stackable};
use lh_catalog::Catalog;
use lh_proto::pb::{self, EBagItemTag as Tag, item_detail::PackType, item_info::Item};

use crate::fixture::OK;

pub fn pack_inventory(
    inventory: Inventory,
    catalog: &Catalog,
    extras: &MainDataExtras,
) -> Result<Vec<pb::PackNotice>> {
    let (priority, stacks): (Vec<_>, Vec<_>) = inventory
        .stackables
        .into_iter()
        // A retained zero-count unlock row confers no token to the client's bag.
        .filter(|item| {
            item.count > 0 || !(catalog.is_unlock_token(item.item_id) || item.item_id == 124)
        })
        .partition(|item| catalog.is_unlock_token(item.item_id) || item.item_id == 124);
    let stack_tag = |id| {
        catalog
            .item_tag(id)
            .and_then(|tag| Tag::try_from(tag).ok())
            .unwrap_or_default()
    };
    let priority_count = priority.len();
    let (posters, gear): (Vec<_>, Vec<_>) = inventory
        .gear
        .into_iter()
        .partition(|item| item.gear_category.eq_ignore_ascii_case("poster"));
    let items = priority
        .into_iter()
        .map(|item| {
            let tag = stack_tag(item.item_id);
            stack(item, tag)
        })
        .chain(
            posters
                .into_iter()
                .map(gear_item)
                .collect::<Result<Vec<_>>>()?,
        )
        .chain(stacks.into_iter().flat_map(|item| {
            let tag = catalog
                .item_tag(item.item_id)
                .and_then(|tag| Tag::try_from(tag).ok())
                .unwrap_or_default();
            match tag {
                Tag::TreasureMap => {
                    let count = u32::try_from(item.count.clamp(0, 1_000)).unwrap_or(0);
                    (1..=count)
                        .map(|ordinal| treasure_map_detail(item.item_id, ordinal, 0))
                        .collect::<Vec<_>>()
                }
                Tag::Pet => Vec::new(),
                _ => vec![stack(item, tag)],
            }
        }))
        .chain(
            gear.into_iter()
                .map(gear_item)
                .collect::<Result<Vec<_>>>()?,
        )
        .chain(
            extras
                .fashion_dye_schemes
                .iter()
                .map(|(&outfit_id, schemes)| {
                    item(
                        outfit_id,
                        Tag::Fashion,
                        Item::Outfit(pb::Outfit {
                            outfit_id,
                            dye_schemes: schemes.iter().map(super::dye_scheme_to_wire).collect(),
                        }),
                    )
                }),
        )
        .chain(extras.inscriptions.iter().map(|row| {
            item(
                row.inscription_id,
                Tag::Inscription,
                Item::Inscription(pb::Inscription {
                    inscription_id: row.inscription_id,
                    level: row.level,
                    weapon_instance_id: row.weapon_instance_id.unwrap_or_default(),
                }),
            )
        }))
        .chain(
            extras
                .pets
                .iter()
                .map(|pet| item(pet.item_id, Tag::Pet, Item::Pet(pet_to_wire(pet)))),
        )
        .chain(extras.temp_pack.iter().filter_map(|entry| {
            let main_item = if let Some(cat) = &entry.gear_category {
                let g = Gear {
                    instance_id: 0,
                    gear_category: cat.clone(),
                    config_id: entry.item_id,
                    level: entry.level,
                    rank: entry.rank,
                    locked: false,
                    equipped_character_id: None,
                    main_stats: entry.main_stats.clone(),
                    sub_stats: entry.sub_stats.clone(),
                };
                gear_to_item_info(&g, entry.slot_index)
            } else {
                let tag = app_stack_tag(catalog, entry.item_id);
                if tag == Tag::Pet {
                    return None;
                }
                let item = if tag == Tag::TreasureMap {
                    Item::Treasure(pb::TreasureInstance {
                        item_id: entry.item_id,
                        instance_id: treasure_map_instance_id(
                            entry.item_id,
                            entry.slot_index.saturating_add(900_000),
                        ),
                        scene_id: 0,
                        gather_point_index: 0,
                        life_gather_point_index: 0,
                    })
                } else {
                    Item::BaseItem(pb::BaseItem {
                        item_id: entry.item_id,
                        num: entry.count,
                    })
                };
                pb::ItemInfo {
                    item_id: entry.item_id,
                    item_tag: tag as i32,
                    is_new: false,
                    temp_pack_index: entry.slot_index,
                    item: Some(item),
                }
            };
            Some(pb::ItemDetail {
                main_item: Some(main_item),
                pack_type: PackType::TempPack as i32,
                extra_quality: catalog.item_quality(entry.item_id).unwrap_or(0),
                ..Default::default()
            })
        }));
    let chunks = lh_net::chunk_pack_items(items, OK)?;
    anyhow::ensure!(
        chunks[0].items.len() >= priority_count,
        "owned unlock tokens and item 124 exceed the first inventory chunk"
    );
    Ok(chunks)
}

fn item(id: u32, tag: Tag, value: Item) -> pb::ItemDetail {
    pb::ItemDetail {
        main_item: Some(pb::ItemInfo {
            item_id: id,
            item_tag: tag as i32,
            item: Some(value),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn stack(value: Stackable, tag: Tag) -> pb::ItemDetail {
    item(
        value.item_id,
        tag,
        Item::BaseItem(pb::BaseItem {
            item_id: value.item_id,
            num: value.count,
        }),
    )
}

fn gear_item(value: Gear) -> Result<pb::ItemDetail> {
    let info = gear_to_item_info(&value, 0);
    if info.item_tag == Tag::None as i32 {
        bail!(
            "gear instance {} has no M1 wire projection",
            value.instance_id
        );
    }
    Ok(pb::ItemDetail {
        main_item: Some(info),
        ..Default::default()
    })
}
