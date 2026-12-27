use lh_catalog::Catalog;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Evidence {
    pub owned: BTreeSet<u32>,
    pub stacks: BTreeMap<u32, u64>,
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

/// Fragments an entry is put together from. Only furniture and utensils have any.
pub fn recipe(catalog: &Catalog, kind: i32, entry: u32) -> Vec<(u32, u32)> {
    let number = |need: &serde_json::Value, key: &str| {
        need[key]
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
    };
    category(kind)
        .and_then(|(file, table)| catalog.row(file, table, entry))
        .and_then(|row| row["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|need| {
            Some((
                number(need, "furniture_fragment_i_d")?,
                number(need, "need_item_count")?,
            ))
        })
        .collect()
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

    /// Whether all fragments of a recipe are held.
    pub fn holds(&self, recipe: &[(u32, u32)]) -> bool {
        recipe.iter().all(|(id, count)| {
            self.stacks
                .get(id)
                .is_some_and(|&held| held >= u64::from(*count))
        })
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
