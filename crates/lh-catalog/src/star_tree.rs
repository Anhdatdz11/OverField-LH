//! Star tree (`星云树`) rewards, read from the client's own wording.
//!
//! `MoonStone.json` says what a node costs and which text it shows, but carries no reward column.
//! The text does say what the player gets, so each node is matched to the item with that meaning:
//! by name for items, furniture and tools, by map and marker for map data, and by position for
//! abilities, whose order on a page is the order of the `Ability` table.

use crate::{Catalog, lookups::u32_field};
use serde_json::Value;
use std::cmp::Reverse;

/// `301` is the star symbol of page 1, `351` the one of the first event page. The number after 300
/// is also the page number inside ability and bag item IDs.
const STAR_SYMBOL_BASE: u32 = 300;
const ABILITY_ITEM_BASE: u32 = 12_000;
const PASSIVE_ITEM_BASE: u32 = 11_000;
/// `PlayerAbility.new_unlock_ability_type` of extra slots in the temporary bag.
const EXTRA_BAG_SLOTS: u32 = 103;
const FURNITURE_TAG: i32 = 34;

/// Tools the star tree calls by another name than the item table does.
const TOOL_NAMES: [(&str, &str); 2] = [("伐木斧", "伐木斧头"), ("矿镐", "挖矿锤")];

/// Map marker nodes, as (word in the node title, word in the map item description).
const MAP_MARKERS: [(&str, &str); 4] = [
    ("异变", "异变空间入口"),
    ("世界挑战", "解谜信标"),
    ("竞速挑战", "挑战信标"),
    ("水晶", "斯坦氤结晶"),
];

/// Gathering jobs, as (subject of the node title, job in the unlock item name).
const LUCKY_JOBS: [(&str, &str); 4] = [
    ("树木", "伐木"),
    ("矿石", "挖矿"),
    ("植物", "采集"),
    ("昆虫", "捕虫"),
];

struct StarNode<'a> {
    box_id: u32,
    title: &'a str,
    text: &'a str,
}

impl StarNode<'_> {
    fn is_ability(&self) -> bool {
        self.text.contains("在[能力]中")
    }

    fn extra_slots(&self) -> Option<u32> {
        let (_, count) = self.text.split_once("临时背包格子数量+")?;
        count.trim().parse().ok()
    }
}

/// Splits `获得[A]x2、[B[1]]x3` into names and counts. Names may contain brackets themselves.
fn promised_items(text: &str) -> Vec<(&str, u32)> {
    let mut found = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0_usize;
    for (at, letter) in text.char_indices() {
        match letter {
            '[' => {
                if depth == 0 {
                    start = at + 1;
                }
                depth += 1;
            }
            ']' if depth > 0 => {
                depth -= 1;
                if depth > 0 {
                    continue;
                }
                let Some(tail) = text[at + 1..].strip_prefix('x') else {
                    continue;
                };
                let digits = tail
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(tail.len());
                if let Ok(count) = tail[..digits].parse() {
                    found.push((&text[start..at], count));
                }
            }
            _ => {}
        }
    }
    found
}

fn first_bracket(text: &str) -> Option<&str> {
    let (_, tail) = text.split_once('[')?;
    tail.split_once(']').map(|(name, _)| name)
}

/// `谢尔盖蛋糕世界·昼`, `蛋糕世界·蜜` and `蛋糕世界` are one place, as are `贝海姆·逆` and
/// `贝海姆世界·逆`. Only the part that tells places apart is kept.
fn place(name: &str) -> String {
    name.replace("谢尔盖", "")
        .replace("世界", "")
        .chars()
        .filter(|c| *c != '·' && !c.is_whitespace())
        .collect()
}

impl Catalog {
    /// What activating a node gives. `None` when the node has no text or names an item the catalog
    /// does not have; an empty list when the node is its own effect (`昆虫观察`).
    pub fn star_node_rewards(&self, page: u32, box_id: u32) -> Option<Vec<(u32, u32)>> {
        let area = self.moonstone_area_for_page(page)?;
        let nodes = self.star_nodes(area, page)?;
        let node = nodes.iter().find(|node| node.box_id == box_id)?;
        let group = u32_field(area, "item_i_d").and_then(|id| id.checked_sub(STAR_SYMBOL_BASE));

        if node.is_ability() {
            let place = nodes
                .iter()
                .filter(|other| other.is_ability())
                .position(|other| other.box_id == box_id)?;
            return Some(vec![(self.star_ability_item(group?, place, node)?, 1)]);
        }
        if let Some(slots) = node.extra_slots() {
            let place = nodes
                .iter()
                .filter(|other| other.extra_slots() == Some(slots))
                .position(|other| other.box_id == box_id)?;
            return Some(vec![(self.star_bag_item(group?, slots, place)?, 1)]);
        }
        if node.text.starts_with("获得") {
            return self.star_promised_items(node);
        }
        if node.text.contains("小地图") {
            return self.star_map_item(node).map(|id| vec![(id, 1)]);
        }
        if node.title.starts_with("幸运宝箱") {
            return self.star_lucky_chest_item(node).map(|id| vec![(id, 1)]);
        }
        if node.text.contains("探索地图") {
            return self.star_explore_item(node).map(|id| vec![(id, 1)]);
        }
        let function = if node.text.contains("幸运结算") {
            LUCKY_JOBS
                .iter()
                .find(|(subject, _)| node.title.starts_with(subject))
                .map(|(_, job)| format!("解锁幸运{job}"))
        } else {
            Some(format!("解锁{}", node.title.replace("开伞·", "撑伞·")))
        };
        Some(
            function
                .and_then(|name| self.lowest_item(|_, item| item == name))
                .map(|id| (id, 1))
                .into_iter()
                .collect(),
        )
    }

    /// The star symbol a finished task pays. Every task pays one, of the world its page belongs to.
    ///
    /// Sources: the task list shows that symbol beside each task (game client). In the owner's save
    /// from the original server the tasks claimed on each of the eight pages, and the one symbol
    /// quest `100031` gives, equal the symbols spent and held.
    pub fn star_task_symbol(&self, achieve_id: u32) -> Option<u32> {
        let area = self
            .rows("MoonStone", "stone_area_data")
            .iter()
            .find(|area| {
                u32_field(area, "reward_quest_i_d")
                    .and_then(|id| self.row("MoonStone", "stone_reward_quest_data", id))
                    .and_then(|row| row.get("stone_reward_quest_data_group_info")?.as_array())
                    .into_iter()
                    .flatten()
                    .any(|task| u32_field(task, "achieve_condition_i_d") == Some(achieve_id))
            })?;
        u32_field(area, "item_i_d")
    }

    /// How many active nodes finish a page.
    pub fn star_page_size(&self, page: u32) -> Option<usize> {
        u32_field(self.moonstone_area_for_page(page)?, "unlock_count")
            .and_then(|count| usize::try_from(count).ok())
            .filter(|&count| count > 0)
    }

    /// The core reward of a finished page, from the text the screen shows: `获得[限定券]x10`.
    pub fn star_core_reward(&self, page: u32) -> Option<Vec<(u32, u32)>> {
        let text = self
            .row(
                "String_Simplified",
                "string_moon_stone_text",
                u32_field(self.moonstone_area_for_page(page)?, "reward_text_i_d")?,
            )?
            .get("text")?
            .as_array()?
            .last()?
            .as_str()?;
        promised_items(text)
            .into_iter()
            .map(|(name, count)| Some((self.lowest_item(|_, item| item == name)?, count)))
            .collect::<Option<Vec<_>>>()
            .filter(|items| !items.is_empty())
    }

    fn star_nodes(&self, area: &Value, page: u32) -> Option<Vec<StarNode<'_>>> {
        let unlock = u32_field(area, "unlock_i_d").unwrap_or(page);
        let entries = self
            .row("MoonStone", "stone_unlock_data", unlock)?
            .get("stone_unlock_data_group_info")?
            .as_array()?;
        let mut nodes: Vec<_> = entries
            .iter()
            .filter(|entry| u32_field(entry, "icon_i_d").is_some_and(|icon| icon != 0))
            .filter_map(|entry| {
                let text = self
                    .row(
                        "String_Simplified",
                        "string_moon_stone_text",
                        u32_field(entry, "string_i_d")?,
                    )?
                    .get("text")?
                    .as_array()?;
                Some(StarNode {
                    box_id: u32_field(entry, "box_i_d")?,
                    title: text.first()?.as_str()?.trim(),
                    text: text.last()?.as_str()?.trim(),
                })
            })
            .collect();
        nodes.sort_unstable_by_key(|node| node.box_id);
        Some(nodes)
    }

    fn star_ability_item(&self, group: u32, place: usize, node: &StarNode<'_>) -> Option<u32> {
        let mut abilities: Vec<_> = self
            .rows("Ability", "ability")
            .iter()
            .filter_map(|row| {
                Some((
                    u32_field(row, "i_d")?,
                    u32_field(row, "need_item_i_d")?,
                    row,
                ))
            })
            .filter(|(_, item, _)| item / 10_000 == ABILITY_ITEM_BASE + group)
            .collect();
        abilities.sort_unstable_by_key(|(id, _, _)| *id);
        let &(_, item, row) = abilities.get(place)?;

        // An ability bound to one world starts with that world in brackets. A node and its ability
        // must agree on this, or the two lists have drifted apart.
        let label = row["level_info"][0]["text_i_d"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .and_then(|id| self.row("String_Simplified", "string_ability", id))
            .and_then(|row| row["text"][0].as_str());
        let agrees = label.is_none_or(|label| label.starts_with('[') == node.text.contains("仅["));
        agrees.then_some(item)
    }

    fn star_bag_item(&self, group: u32, slots: u32, place: usize) -> Option<u32> {
        let mut items: Vec<_> = self
            .rows("PlayerAbility", "player_ability")
            .iter()
            .filter(|row| {
                u32_field(row, "new_unlock_ability_type") == Some(EXTRA_BAG_SLOTS)
                    && row["para"].as_f64() == Some(f64::from(slots))
            })
            .filter_map(|row| u32_field(row, "i_d"))
            .filter(|id| id / 10_000 == PASSIVE_ITEM_BASE + group && self.item_exists(*id))
            .collect();
        items.sort_unstable();
        items.get(place).copied()
    }

    fn star_promised_items(&self, node: &StarNode<'_>) -> Option<Vec<(u32, u32)>> {
        let furniture = node.text.starts_with("获得家具");
        let promised = promised_items(node.text);
        let mut items = promised
            .iter()
            .map(|&(name, count)| {
                let name = TOOL_NAMES
                    .iter()
                    .find(|(node_name, _)| *node_name == name)
                    .map_or(name, |(_, item_name)| *item_name);
                let id = self.lowest_item(|id, item| {
                    item == name && (!furniture || self.item_tag(id) == Some(FURNITURE_TAG))
                })?;
                Some((id, count))
            })
            .collect::<Option<Vec<_>>>()?;
        if items.is_empty() {
            return None;
        }
        // A gathering tool is useless without the job, which is an item of its own.
        if !furniture {
            let job = format!("解锁{}", node.title);
            items.extend(self.lowest_item(|_, item| item == job).map(|id| (id, 1)));
        }
        Some(items)
    }

    fn star_map_item(&self, node: &StarNode<'_>) -> Option<u32> {
        let here = place(first_bracket(node.text)?);
        let (_, marker) = MAP_MARKERS
            .iter()
            .find(|(title, _)| node.title.contains(title))?;
        self.rows("Item", "item")
            .iter()
            .filter_map(|row| u32_field(row, "i_d"))
            .filter(|id| {
                self.item_display_desc(*id).is_some_and(|desc| {
                    desc.contains("小地图")
                        && desc.contains(marker)
                        && first_bracket(desc).is_some_and(|map| place(map).starts_with(&here))
                })
            })
            .min()
    }

    /// The node names a place of the explore table, whose row names the item that opens it.
    fn star_explore_item(&self, node: &StarNode<'_>) -> Option<u32> {
        let name = first_bracket(node.text)?;
        let name_id = self
            .rows("String_Simplified", "string_explore")
            .iter()
            .find(|row| row["text"][0].as_str() == Some(name))
            .and_then(|row| u32_field(row, "i_d"))?;
        self.rows("Explore", "explore_area")
            .iter()
            .find(|row| u32_field(row, "name_i_d") == Some(name_id))
            .and_then(|row| u32_field(row, "need_item"))
    }

    fn star_lucky_chest_item(&self, node: &StarNode<'_>) -> Option<u32> {
        let here = place(first_bracket(node.text)?);
        let spotted = node.title.ends_with("洞悉");
        self.lowest_item(|_, item| {
            item.starts_with("解锁[")
                && item.contains("幸运宝箱")
                && item.ends_with("探查") == spotted
                && first_bracket(item).is_some_and(|map| place(map).starts_with(&here))
        })
    }

    fn lowest_item(&self, wanted: impl Fn(u32, &str) -> bool) -> Option<u32> {
        self.rows("Item", "item")
            .iter()
            .filter_map(|row| u32_field(row, "i_d"))
            .filter(|&id| {
                self.item_display_name(id)
                    .is_some_and(|name| wanted(id, name.trim()))
            })
            .max_by_key(|&id| Reverse(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_with_brackets_and_several_items() {
        assert_eq!(
            promised_items("获得家具[水晶球彩球[1]]x1，可以在自己的主城中放置"),
            [("水晶球彩球[1]", 1)]
        );
        assert_eq!(
            promised_items("获得[初级斩击手册]x6、[初级力场手册]x12"),
            [("初级斩击手册", 6), ("初级力场手册", 12)]
        );
        assert!(promised_items("解锁功能[二段跳]").is_empty());
    }

    #[test]
    fn spellings_of_one_place_agree() {
        assert_eq!(place("贝海姆·逆"), place("贝海姆世界·逆"));
        assert!(place("谢尔盖蛋糕世界·昼").starts_with(&place("蛋糕世界")));
        assert_ne!(place("樱庭世界·昼"), place("樱庭世界·夜"));
    }

    fn cn_catalog() -> Catalog {
        let root = std::env::var_os("LH_TEST_CN_CATALOG").expect("set LH_TEST_CN_CATALOG");
        Catalog::load_cn_nov25(std::path::Path::new(&root)).unwrap()
    }

    #[test]
    #[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
    fn every_node_of_the_game_tree_resolves() {
        let catalog = cn_catalog();
        let mut total = 0;
        let mut without_item = Vec::new();
        for area in catalog.rows("MoonStone", "stone_area_data") {
            let page = u32_field(area, "i_d").unwrap();
            for node in catalog.star_nodes(area, page).unwrap() {
                let rewards = catalog
                    .star_node_rewards(page, node.box_id)
                    .unwrap_or_else(|| panic!("page {page} box {} {}", node.box_id, node.text));
                assert!(rewards.iter().all(|&(id, count)| {
                    count > 0 && catalog.item_exists(id) && catalog.item_is_released(id)
                }));
                if rewards.is_empty() {
                    without_item.push(node.title);
                }
                total += 1;
            }
        }
        assert_eq!(total, 198);
        assert_eq!(without_item, ["昆虫观察"]);
    }

    #[test]
    #[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
    fn every_page_names_its_symbol_and_its_core_reward() {
        let catalog = cn_catalog();
        let mut seen = std::collections::BTreeSet::new();
        for area in catalog.rows("MoonStone", "stone_area_data") {
            let page = u32_field(area, "i_d").unwrap();
            let symbol = u32_field(area, "item_i_d").unwrap();
            let quests = u32_field(area, "reward_quest_i_d").unwrap();
            let tasks = catalog
                .row("MoonStone", "stone_reward_quest_data", quests)
                .unwrap()["stone_reward_quest_data_group_info"]
                .as_array()
                .unwrap();
            for task in tasks {
                let Some(id) = u32_field(task, "achieve_condition_i_d") else {
                    continue;
                };
                assert!(seen.insert(id), "{id} is on two pages");
                assert_eq!(catalog.star_task_symbol(id), Some(symbol), "{id}");
            }
            let nodes = catalog.star_nodes(area, page).unwrap();
            assert_eq!(catalog.star_page_size(page), Some(nodes.len()));
            assert_eq!(catalog.star_core_reward(page), Some(vec![(110, 10)]));
        }
        assert_eq!(seen.len(), 445);
        assert_eq!(catalog.star_task_symbol(80_100_101), None);
    }
}
