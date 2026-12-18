use lh_catalog::Catalog;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Evidence {
    pub owned: BTreeSet<u32>,
    pub counts: BTreeMap<u32, u64>,
    pub claims: BTreeSet<(i32, String, u32)>,
}

pub fn category(kind: i32) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        0 => ("Book", "book"),
        1 => ("Treasure", "treasure"),
        2 => ("Utensil", "utensil"),
        3 => ("Furniture", "furniture"),
        4 => ("Shovel", "shovel"),
        _ => return None,
    })
}

impl Evidence {
    pub fn owns_entry(&self, catalog: &Catalog, kind: i32, entry: u32) -> bool {
        let Some((file, table)) = category(kind) else {
            return false;
        };
        let Some(row) = catalog.row(file, table, entry) else {
            return false;
        };
        let item = row["item_i_d"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .unwrap_or(entry);
        self.owned.contains(&item)
    }

    pub fn progress(&self, catalog: &Catalog, kind: i32, achieve: u32) -> u64 {
        let live = category(kind).map_or(0, |(file, table)| {
            catalog
                .rows(file, table)
                .iter()
                .filter_map(|row| u32::try_from(row["i_d"].as_u64()?).ok())
                .filter(|&entry| self.owns_entry(catalog, kind, entry))
                .count() as u64
        });
        live.max(self.counts.get(&achieve).copied().unwrap_or(0))
    }
}
