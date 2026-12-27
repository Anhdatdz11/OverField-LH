use crate::Catalog;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewardSpec {
    Pool(u32),
    TrainingPreview(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsumptionTrigger {
    None,
    Entry,
    FirstPickup,
    SpecifiedTreasure {
        reward_type: u32,
        box_index: u32,
        box_id: u32,
    },
    Success,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DungeonCostRule {
    pub trigger: ConsumptionTrigger,
    pub cost: Option<(u32, u32)>,
}

#[derive(Debug)]
pub struct DungeonRule {
    pub id: u32,
    pub can_sweep: bool,
    pub cost: Option<(u32, u32)>,
    pub reward: RewardSpec,
    pub monster_level: u32,
    training_tier: usize,
}

/// Chance in percent of getting 1 to 6 pieces, one row per tier. Tiers past the sixth use the last row.
///
/// Source: project owner's design, 26/12/2026. The game data lists what can drop but no amounts.
const TRAINING_PIECES: [[u64; 6]; 6] = [
    [85, 15, 0, 0, 0, 0],
    [5, 65, 30, 0, 0, 0],
    [0, 5, 65, 30, 0, 0],
    [0, 0, 5, 65, 30, 0],
    [0, 0, 0, 5, 65, 30],
    [0, 0, 0, 40, 10, 50],
];

/// Chance in thousandths of gray, green, blue, purple and gold for each piece of gear.
/// Same source and rows as [`TRAINING_PIECES`].
///
/// A quality the dungeon's own preview does not show never drops there (owner's decision, 26/12/2026);
/// the remaining ones keep their proportions.
const TRAINING_QUALITY: [[u64; 5]; 6] = [
    [0, 1000, 0, 0, 0],
    [0, 800, 200, 0, 0],
    [0, 0, 667, 333, 0],
    [0, 0, 590, 400, 10],
    [0, 0, 460, 500, 40],
    [0, 0, 420, 500, 80],
];

const GOLD: usize = 4;
/// Most gold pieces one run can give. Same source as [`TRAINING_PIECES`].
const TRAINING_GOLD_LIMIT: usize = 2;

/// Medium and large energy drinks. Their dungeon shows no amount in the game data.
const ENERGY_DRINKS: [u32; 2] = [191, 192];

/// Fewest and most energy drinks of one run in 记录演练, one row per tier.
///
/// Source: public wiki, table 资源本产出 on the page 角色升级经验表. It covers tiers I to VII, and its
/// captain and monster levels match the game data. Later tiers use the last row, a local rule.
const TRAINING_DRINKS: [(u32, u32); 7] = [
    (8, 9),
    (13, 14),
    (19, 20),
    (6, 6),
    (8, 8),
    (10, 11),
    (13, 15),
];

/// Low, main and high level range of a piece of gear, one row per tier, and the chance in percent of
/// each range. Every level inside a range is equally likely. Same source and rows as
/// [`TRAINING_PIECES`].
const TRAINING_LEVELS: [[(u32, u32); 3]; 6] = [
    [(1, 5), (6, 15), (16, 20)],
    [(16, 20), (21, 30), (31, 35)],
    [(31, 35), (36, 45), (46, 50)],
    [(46, 50), (51, 60), (61, 65)],
    [(61, 65), (66, 80), (81, 85)],
    [(76, 80), (81, 95), (96, 100)],
];
const TRAINING_LEVEL_RANGES: [u64; 3] = [25, 65, 10];

/// The last tier has one chance in this many of a level 101 piece. The game's stat tables end at 101.
/// The owner asked for it to be extremely rare (26/12/2026); the exact figure is the project's.
const TRAINING_TOP_LEVEL: u32 = 101;
const TRAINING_TOP_LEVEL_ODDS: u64 = 1_000;

fn weighted_index(weights: &[u64], roll: u64) -> usize {
    let mut needle = roll % weights.iter().sum::<u64>().max(1);
    for (index, &weight) in weights.iter().enumerate() {
        if needle < weight {
            return index;
        }
        needle -= weight;
    }
    0
}

fn training_pieces(row: usize, roll: u64) -> usize {
    weighted_index(&TRAINING_PIECES[row], crate::reward_entropy(roll, 0)) + 1
}

fn training_drinks(tier: usize, roll: u64) -> u32 {
    let (min, max) = TRAINING_DRINKS[tier.clamp(1, TRAINING_DRINKS.len()) - 1];
    min + (crate::reward_entropy(roll, 0) % u64::from(max - min + 1)) as u32
}

/// Rolls each piece on its own: first its quality, then any piece of that quality.
///
/// A run gives at most [`TRAINING_GOLD_LIMIT`] gold pieces and never the same one twice. A gold roll
/// past that becomes purple, so the number of pieces stays the same.
fn roll_training_gear(
    by_quality: &[Vec<u32>; 5],
    quality_weights: &[u64; 5],
    pieces: usize,
    roll: u64,
) -> Vec<u32> {
    let mut picked: Vec<u32> = Vec::with_capacity(pieces);
    let mut golds = 0;
    for piece in 0..pieces {
        let seed = crate::reward_entropy(roll, piece + 1);
        let mut quality = weighted_index(quality_weights, crate::reward_entropy(seed, 0));
        let mut choices = by_quality[quality].clone();
        if quality == GOLD {
            choices.retain(|id| !picked.contains(id));
            if golds == TRAINING_GOLD_LIMIT || choices.is_empty() {
                quality = GOLD - 1;
                choices.clone_from(&by_quality[quality]);
            }
        }
        if choices.is_empty() {
            continue;
        }
        golds += usize::from(quality == GOLD);
        let index = crate::reward_entropy(seed, 1) % choices.len() as u64;
        picked.push(choices[index as usize]);
    }
    picked
}

impl DungeonRule {
    /// Level of one piece of gear from this training dungeon.
    pub fn roll_gear_level(&self, roll: u64) -> u32 {
        let row = self.training_tier.clamp(1, TRAINING_LEVELS.len()) - 1;
        if row == TRAINING_LEVELS.len() - 1
            && crate::reward_entropy(roll, 0).is_multiple_of(TRAINING_TOP_LEVEL_ODDS)
        {
            return TRAINING_TOP_LEVEL;
        }
        let range = weighted_index(&TRAINING_LEVEL_RANGES, crate::reward_entropy(roll, 1));
        let (min, max) = TRAINING_LEVELS[row][range];
        min + (crate::reward_entropy(roll, 2) % u64::from(max - min + 1)) as u32
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Dungeon {dungeon_id}, {field}: {reason}")]
pub struct DungeonRewardError {
    pub dungeon_id: u32,
    pub field: &'static str,
    pub reason: &'static str,
}

impl DungeonRule {
    pub fn error(&self, field: &'static str, reason: &'static str) -> DungeonRewardError {
        DungeonRewardError {
            dungeon_id: self.id,
            field,
            reason,
        }
    }
}

fn positive(row: &Value, key: &str) -> Option<u32> {
    u32::try_from(row.get(key)?.as_u64()?)
        .ok()
        .filter(|v| *v != 0)
}

impl Catalog {
    pub fn dungeon_cost_rule(&self, id: u32) -> Result<DungeonCostRule, DungeonRewardError> {
        let err = |field, reason| DungeonRewardError {
            dungeon_id: id,
            field,
            reason,
        };
        let row = self
            .dungeon_row(id)
            .ok_or_else(|| err("Dungeon", "row absent"))?;
        let cost = match (positive(row, "item_i_d"), positive(row, "item_num")) {
            (Some(item), Some(count)) if self.item_row(item).is_some() => Some((item, count)),
            (None, None) if row.get("item_i_d").is_none() && row.get("item_num").is_none() => None,
            _ => return Err(err("item_i_d/item_num", "invalid cost or unmapped item")),
        };
        let trigger = match row.get("new_consumption_mode").map(Value::as_u64) {
            // Older synthetic/local catalogs encode an entry fee with only item/count.
            None if cost.is_some() => ConsumptionTrigger::Entry,
            None | Some(Some(0)) if cost.is_none() => ConsumptionTrigger::None,
            Some(Some(1)) if cost.is_some() => ConsumptionTrigger::Entry,
            Some(Some(2)) if cost.is_some() => ConsumptionTrigger::FirstPickup,
            Some(Some(4)) if cost.is_some() => ConsumptionTrigger::Success,
            Some(Some(3)) if cost.is_some() => {
                let reward_type =
                    positive(row, "new_treasure_box_reward_type").ok_or_else(|| {
                        err(
                            "new_treasure_box_reward_type",
                            "specified reward class absent",
                        )
                    })?;
                let placements = self.dungeon_treasure_boxes(id).ok_or_else(|| {
                    err("ScenesConfigAsset", "specified treasure placements absent")
                })?;
                let mut candidates = placements.into_iter().filter(|&(_, box_id)| {
                    self.row("TreasureBox", "treasure_box", box_id)
                        .is_some_and(|b| {
                            b["new_treasure_box_type"] == 1
                                && positive(b, "new_treasure_box_reward_type") == Some(reward_type)
                        })
                });
                let (box_index, box_id) = candidates
                    .next()
                    .filter(|_| candidates.next().is_none())
                    .ok_or_else(|| {
                        err(
                            "TreasureBox",
                            "specified reward class has no unique static placement",
                        )
                    })?;
                ConsumptionTrigger::SpecifiedTreasure {
                    reward_type,
                    box_index,
                    box_id,
                }
            }
            _ => {
                return Err(err(
                    "new_consumption_mode",
                    "invalid mode or incompatible item/count",
                ));
            }
        };
        Ok(DungeonCostRule { trigger, cost })
    }

    pub fn dungeon_reward_rule(&self, id: u32) -> Result<DungeonRule, DungeonRewardError> {
        let err = |field, reason| DungeonRewardError {
            dungeon_id: id,
            field,
            reason,
        };
        let cost = self.dungeon_cost_rule(id)?.cost;
        let row = self
            .dungeon_row(id)
            .ok_or_else(|| err("Dungeon", "row absent"))?;
        let can_sweep = row["is_can_sweep"].as_bool().unwrap_or(false);
        if row["new_mission_type"] != 7 {
            let pool = positive(row, "reward_i_d")
                .ok_or_else(|| err("reward_i_d", "missing explicit pool"))?;
            return Ok(DungeonRule {
                id,
                can_sweep,
                cost,
                reward: RewardSpec::Pool(pool),
                monster_level: positive(row, "monster_lv").unwrap_or(1),
                training_tier: 1,
            });
        }
        if row["new_consumption_mode"] != 2 || !matches!(cost, Some((10, _))) {
            return Err(err(
                "new_consumption_mode/item_i_d",
                "training requires mode 2 and Vitality",
            ));
        }
        let monster_level =
            positive(row, "monster_lv").ok_or_else(|| err("monster_lv", "missing level"))?;
        let preview = positive(row, "show_reward_i_d")
            .ok_or_else(|| err("show_reward_i_d", "missing training preview"))?;
        let mut seen = BTreeSet::from([id]);
        let mut curr = row;
        while let Some(prev) = positive(curr, "dungeon_i_d") {
            if !seen.insert(prev) {
                return Err(err("dungeon_i_d", "prerequisite cycle"));
            }
            curr = self
                .dungeon_row(prev)
                .ok_or_else(|| err("dungeon_i_d", "missing prerequisite"))?;
        }
        Ok(DungeonRule {
            id,
            can_sweep,
            cost,
            reward: RewardSpec::TrainingPreview(preview),
            monster_level,
            training_tier: seen.len(),
        })
    }

    /// Local training payout V1. Preview and explicit reward pools have distinct namespaces.
    ///
    /// One roll sets how many pieces the run gives. Each piece of gear then rolls its own quality.
    /// Everything else is paid once, in the amount the game shows: 300 experience at tier VI is also
    /// what the owner's footage of the original server shows next to five weapons. Energy drinks
    /// follow [`TRAINING_DRINKS`]. Any other item without an amount counts as one.
    ///
    /// Some weapons carry `need_items`, always all five qualities of that same weapon: they drop only
    /// for a player who has had one of them, so `owned` is every item the player has ever had.
    pub fn training_reward_v1(
        &self,
        rule: &DungeonRule,
        roll: u64,
        owned: &BTreeSet<u32>,
    ) -> Result<Vec<(u32, u32)>, DungeonRewardError> {
        let RewardSpec::TrainingPreview(preview) = rule.reward else {
            return Err(rule.error("show_reward_i_d", "expected training preview"));
        };
        let err = |reason| rule.error("Manual.manual_show_reward", reason);
        let rows = self
            .row("Manual", "manual_show_reward", preview)
            .and_then(|r| r["manual_reward_items"].as_array())
            .ok_or_else(|| err("reward preview missing or malformed"))?;
        let row = rule.training_tier.clamp(1, TRAINING_PIECES.len()) - 1;
        let pieces = training_pieces(row, roll);
        let mut items = Vec::new();
        let mut gear = Vec::new();
        let mut shown = [false; 5];
        for entry in rows {
            let id = positive(entry, "item_i_d").ok_or_else(|| err("invalid item identifier"))?;
            let tag = self
                .item_tag(id)
                .ok_or_else(|| err("item has no catalog tag"))?;
            if matches!(tag, 2 | 3)
                && let Some(shown) = shown.get_mut(self.item_quality(id).unwrap_or(0) as usize)
            {
                *shown = true;
            }
            if let Some(conditions) = entry.get("need_items") {
                let conditions = conditions
                    .as_array()
                    .ok_or_else(|| err("malformed condition list"))?;
                let met = conditions
                    .iter()
                    .filter_map(|id| u32::try_from(id.as_u64()?).ok())
                    .any(|id| owned.contains(&id));
                if !conditions.is_empty() && !met {
                    continue;
                }
            }
            let count = if entry.get("show_num").is_some() {
                positive(entry, "show_num").ok_or_else(|| err("invalid item quantity"))?
            } else if ENERGY_DRINKS.contains(&id) {
                training_drinks(rule.training_tier, roll)
            } else {
                1
            };
            match tag {
                2 if self.is_valid_drop_weapon(id) => gear.push(id),
                3 if self.is_valid_drop_armor(id) => gear.push(id),
                2 | 3 => (), // Exclude ineligible gear previews and development templates.
                _ => items.push((id, count)),
            }
        }
        let gear = self.training_gear_by_quality(&gear, rule.monster_level);
        let mut weights = TRAINING_QUALITY[row];
        for (weight, shown) in weights.iter_mut().zip(shown) {
            if !shown {
                *weight = 0;
            }
        }
        items.extend(
            roll_training_gear(&gear, &weights, pieces, roll)
                .into_iter()
                .map(|id| (id, 1)),
        );
        if items.is_empty() {
            return Err(err("no grantable items"));
        }
        Ok(items)
    }

    /// Every quality of the gear kinds a dungeon shows.
    /// Starter weapons share a kind with ordinary ones but only have level 1 stats, so they stay out.
    fn training_gear_by_quality(&self, shown: &[u32], level: u32) -> [Vec<u32>; 5] {
        let kinds = |table: &str, kind: fn(u32) -> (u32, u32), valid: &dyn Fn(u32) -> bool| {
            let wanted: BTreeSet<(u32, u32)> = shown
                .iter()
                .copied()
                .filter(|&id| self.row(table, &table.to_lowercase(), id).is_some())
                .map(kind)
                .collect();
            self.rows(table, &table.to_lowercase())
                .iter()
                .filter_map(|row| positive(row, "i_d"))
                .filter(|&id| {
                    wanted.contains(&kind(id)) && valid(id) && self.gear_has_level(id, level)
                })
                .collect::<Vec<u32>>()
        };
        let mut by_quality: [Vec<u32>; 5] = Default::default();
        for id in kinds("Weapon", Self::weapon_family_key, &|id| {
            self.is_valid_drop_weapon(id)
        })
        .into_iter()
        .chain(kinds("Armor", Self::armor_family_key, &|id| {
            self.is_valid_drop_armor(id)
        })) {
            if let Some(list) = by_quality.get_mut(self.item_quality(id).unwrap_or(0) as usize) {
                list.push(id);
            }
        }
        by_quality
    }

    fn gear_has_level(&self, id: u32, level: u32) -> bool {
        let stats = if let Some(weapon) = self.weapon_row(id) {
            positive(weapon, "weapon_property_i_d")
                .and_then(|property| self.row("Weapon", "weapon_property", property))
                .and_then(|row| row["weapon_property_group_info"].as_array())
        } else {
            self.armor_row(id)
                .and_then(|armor| positive(armor, "armor_property_i_d"))
                .and_then(|property| self.row("Armor", "armor_property", property))
                .and_then(|row| row["armor_property_group_info"].as_array())
        };
        stats.is_some_and(|stats| {
            stats.iter().any(|entry| {
                let min = positive(entry, "min_level").unwrap_or(1);
                let max = positive(entry, "max_level").unwrap_or(u32::MAX);
                (min..=max).contains(&level)
            })
        })
    }

    pub fn verified_dungeon_pool(
        &self,
        rule: &DungeonRule,
        level: u32,
    ) -> Result<Vec<(u32, u32)>, DungeonRewardError> {
        let RewardSpec::Pool(pool) = rule.reward else {
            return Err(rule.error("reward_i_d", "expected an explicit reward pool"));
        };
        let error = |reason| rule.error("Reward pool", reason);
        let specs = self
            .reward_specs(self.reward_reference(pool), level)
            .ok_or_else(|| error("invalid item group or quantity"))?;
        let mut items = Vec::new();
        for (index, spec) in specs.into_iter().enumerate() {
            if !spec.need_items.is_empty() {
                return Err(error("conditional pool needs a player context"));
            }
            if self.item_tag(spec.item_id).is_none() {
                return Err(error("unmapped reward item"));
            }
            let count = spec.amount(crate::reward_entropy(
                u64::from(pool) ^ u64::from(level),
                index,
            ));
            if count > 0 {
                items.push((spec.item_id, count));
            }
        }
        if items.is_empty() {
            return Err(error("no reward for this level"));
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_training_gear_follows_the_owner_tables() {
        const RUNS: usize = 4_000;
        let cat = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        // Every tier of every dungeon that shows gear.
        let mut hell = BTreeSet::new();
        for id in cat
            .rows("Dungeon", "dungeon")
            .iter()
            .filter(|row| row["new_mission_type"] == 7)
            .filter_map(|row| positive(row, "i_d"))
        {
            let rule = cat.dungeon_reward_rule(id).unwrap();
            let RewardSpec::TrainingPreview(preview) = rule.reward else {
                unreachable!()
            };
            let preview = cat.row("Manual", "manual_show_reward", preview).unwrap();
            let listed: Vec<u32> = preview["manual_reward_items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|entry| positive(entry, "item_i_d"))
                .filter(|&item| matches!(cat.item_tag(item), Some(2 | 3)))
                .collect();
            if listed.is_empty() {
                continue;
            }
            let row = (id % 100 - 1) as usize;
            // Only the qualities the preview shows, in the owner's proportions.
            let mut weights = TRAINING_QUALITY[row];
            for (q, weight) in weights.iter_mut().enumerate() {
                if !listed
                    .iter()
                    .any(|&item| cat.item_quality(item).unwrap_or(0) == q as u32)
                {
                    *weight = 0;
                }
            }
            assert!(weights.iter().sum::<u64>() > 0, "{id}: nothing can drop");
            assert!(weights[GOLD] == 0 || weights[GOLD - 1] > 0, "{id}");
            if row == 5 {
                hell.insert(weights);
            }
            let shown: Vec<u32> = preview["manual_reward_items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|entry| entry["need_items"].as_array().is_none_or(Vec::is_empty))
                .filter_map(|entry| positive(entry, "item_i_d"))
                .filter(|&item| matches!(cat.item_tag(item), Some(2 | 3)))
                .collect();
            let kinds: BTreeSet<_> = shown.iter().map(|&item| gear_kind(&cat, item)).collect();
            let by_quality = cat.training_gear_by_quality(&shown, rule.monster_level);
            for (q, list) in by_quality.iter().enumerate() {
                let offered: BTreeSet<_> = list.iter().map(|&item| gear_kind(&cat, item)).collect();
                assert_eq!(offered, kinds, "{id}: quality {q}");
                assert!(
                    list.iter()
                        .all(|&item| cat.item_quality(item).unwrap_or(0) == q as u32)
                );
            }
            let mut pieces = [0_usize; 6];
            let mut quality = [0_usize; 5];
            for run in 0..RUNS {
                let roll = crate::reward_entropy(u64::from(id), run);
                let count = training_pieces(row, roll);
                let gear = roll_training_gear(&by_quality, &weights, count, roll);
                if run < 10 {
                    // The payout itself hands out exactly these pieces.
                    let paid: Vec<u32> = cat
                        .training_reward_v1(&rule, roll, &BTreeSet::new())
                        .unwrap()
                        .into_iter()
                        .filter(|&(item, _)| matches!(cat.item_tag(item), Some(2 | 3)))
                        .map(|(item, count)| {
                            assert_eq!(count, 1);
                            item
                        })
                        .collect();
                    assert_eq!(paid, gear);
                }
                assert_eq!(gear.len(), count);
                pieces[count - 1] += 1;
                let mut golds = Vec::new();
                for item in gear {
                    let q = cat.item_quality(item).unwrap_or(0) as usize;
                    quality[q] += 1;
                    if q == GOLD {
                        assert!(!golds.contains(&item), "{id}: same gold twice");
                        golds.push(item);
                    }
                }
                assert!(golds.len() <= TRAINING_GOLD_LIMIT);
            }
            let close = |seen: &[usize], wanted: &[u64]| {
                let total: usize = seen.iter().sum();
                let sum: u64 = wanted.iter().sum();
                for (&seen, &wanted) in seen.iter().zip(wanted) {
                    let share = seen as f64 / total as f64;
                    let want = wanted as f64 / sum as f64;
                    assert_eq!(wanted == 0, seen == 0, "{id}: {seen} for {wanted}");
                    assert!((share - want).abs() < 0.03, "{id}: {share} for {want}");
                }
            };
            close(&pieces, &TRAINING_PIECES[row]);
            close(&quality, &weights);
        }
        // Tier VI shows blue to gold; one module dungeon shows only purple and gold.
        assert_eq!(
            hell,
            BTreeSet::from([[0, 0, 420, 500, 80], [0, 0, 0, 500, 80]])
        );
    }

    fn gear_kind(cat: &Catalog, id: u32) -> (u32, u32) {
        if cat.weapon_row(id).is_some() {
            Catalog::weapon_family_key(id)
        } else {
            Catalog::armor_family_key(id)
        }
    }

    #[test]
    fn training_gear_level_follows_the_owner_table() {
        const ROLLS: usize = 300_000;
        for (row, ranges) in TRAINING_LEVELS.iter().enumerate() {
            let rule = DungeonRule {
                id: 1,
                can_sweep: true,
                cost: None,
                reward: RewardSpec::TrainingPreview(1),
                monster_level: 1,
                training_tier: row + 1,
            };
            let mut seen = std::collections::BTreeMap::<u32, usize>::new();
            for roll in 0..ROLLS {
                *seen
                    .entry(rule.roll_gear_level(crate::reward_entropy(3, roll)))
                    .or_default() += 1;
            }
            let share = |levels: std::ops::RangeInclusive<u32>| {
                seen.range(levels).map(|(_, n)| n).sum::<usize>() as f64 / ROLLS as f64
            };
            for (&(min, max), chance) in ranges.iter().zip(TRAINING_LEVEL_RANGES) {
                assert!((share(min..=max) - chance as f64 / 100.0).abs() < 0.01);
                assert!((min..=max).all(|level| seen.contains_key(&level)));
            }
            let top = share(TRAINING_TOP_LEVEL..=u32::MAX);
            if row == 5 {
                assert!((0.0007..0.0013).contains(&top), "{top}");
            } else {
                assert_eq!(top, 0.0);
            }
            // Nothing outside the three ranges and that one extra level.
            let listed = share(ranges[0].0..=ranges[2].1);
            assert!((listed + top - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_training_weapons_with_a_condition_need_one_of_their_own() {
        let cat = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        let mut conditional = BTreeSet::new();
        for row in cat.rows("Dungeon", "dungeon") {
            if row["new_mission_type"] != 7 {
                continue;
            }
            let preview = positive(row, "show_reward_i_d").unwrap();
            let entries =
                &cat.row("Manual", "manual_show_reward", preview).unwrap()["manual_reward_items"];
            for entry in entries.as_array().unwrap() {
                let Some(needed) = entry["need_items"].as_array().filter(|n| !n.is_empty()) else {
                    continue;
                };
                // Only weapons carry a condition, and it always names that same weapon.
                let id = positive(entry, "item_i_d").unwrap();
                assert_eq!(cat.item_tag(id), Some(2));
                assert_eq!(needed.len(), 5);
                for other in needed {
                    let other = other.as_u64().unwrap() as u32;
                    assert_eq!(gear_kind(&cat, other), gear_kind(&cat, id));
                }
                conditional.insert(gear_kind(&cat, id));
            }
        }
        assert_eq!(conditional.len(), 48);

        let rule = cat.dungeon_reward_rule(220_106).unwrap();
        let kinds = |owned: &BTreeSet<u32>| -> BTreeSet<(u32, u32)> {
            (0..150)
                .flat_map(|run| {
                    cat.training_reward_v1(&rule, crate::reward_entropy(5, run), owned)
                        .unwrap()
                })
                .filter(|&(id, _)| cat.item_tag(id) == Some(2))
                .map(|(id, _)| gear_kind(&cat, id))
                .collect()
        };
        let without = kinds(&BTreeSet::new());
        assert!(!without.is_empty() && without.is_disjoint(&conditional));
        // The gray version is enough, and it opens that weapon only.
        let with = kinds(&BTreeSet::from([1_101_105]));
        let opened: Vec<_> = with.intersection(&conditional).copied().collect();
        assert_eq!(opened, [gear_kind(&cat, 1_101_105)]);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_training_gold_is_capped_without_losing_pieces() {
        let cat = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        let several = cat.training_gear_by_quality(&[1_101_505, 1_102_504, 1_103_502], 60);
        let single = cat.training_gear_by_quality(&[1_101_505], 60);
        for roll in 0..200 {
            // Every roll is gold, so only the cap and the no-repeat rule decide.
            let many = roll_training_gear(&several, &[0, 0, 0, 0, 1], 6, roll);
            let one = roll_training_gear(&single, &[0, 0, 0, 0, 1], 6, roll);
            for (gear, wanted) in [(many, 2), (one, 1)] {
                assert_eq!(gear.len(), 6);
                let golds: Vec<_> = gear
                    .iter()
                    .filter(|&&id| cat.item_quality(id) == Some(4))
                    .collect();
                assert_eq!(golds.len(), wanted);
                assert_eq!(golds.iter().collect::<BTreeSet<_>>().len(), wanted);
            }
        }
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_training_materials_follow_the_shown_amounts_and_the_wiki() {
        let cat = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        let amounts = |dungeon: u32, item: u32| -> BTreeSet<u32> {
            let rule = cat.dungeon_reward_rule(dungeon).unwrap();
            (0..150)
                .flat_map(|run| {
                    cat.training_reward_v1(&rule, crate::reward_entropy(9, run), &BTreeSet::new())
                        .unwrap()
                })
                .filter(|&(id, _)| id == item)
                .map(|(_, count)| count)
                .collect()
        };
        for (tier, item, wanted) in [
            (1, 191, 8..=9),
            (2, 191, 13..=14),
            (3, 191, 19..=20),
            (4, 192, 6..=6),
            (5, 192, 8..=8),
            (6, 192, 10..=11),
            (7, 192, 13..=15),
            // The wiki stops at tier VII.
            (8, 192, 13..=15),
            (10, 192, 13..=15),
        ] {
            assert_eq!(amounts(120_100 + tier, item), wanted.collect(), "{tier}");
        }
        // Everything else is the exact amount the game shows, whatever the tier.
        assert_eq!(amounts(120_301, 1000), BTreeSet::from([1]));
        assert_eq!(amounts(120_303, 1002), BTreeSet::from([1]));
        assert_eq!(amounts(220_112, 1203), BTreeSet::from([1]));
        assert_eq!(amounts(120_710, 200_101_000), BTreeSet::from([1]));
        assert_eq!(amounts(120_203, 101), BTreeSet::from([2_800]));
        assert_eq!(amounts(120_203, 1), BTreeSet::from([300]));
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_all_eleven_mode_three_and_four_cost_contracts() {
        let cat = Catalog::load_cn_nov25(&PathBuf::from(
            std::env::var_os("LH_TEST_CN_CATALOG").unwrap(),
        ))
        .unwrap();
        let mut counts = [0; 2];
        for row in cat
            .rows("Dungeon", "dungeon")
            .iter()
            .filter(|r| r["new_consumption_mode"] == 3 || r["new_consumption_mode"] == 4)
        {
            let id = positive(row, "i_d").unwrap();
            let rule = cat.dungeon_cost_rule(id).unwrap();
            let reward = cat.dungeon_reward_rule(id).unwrap();
            assert!(!cat.verified_dungeon_pool(&reward, 50).unwrap().is_empty());
            assert_eq!(rule.cost, Some((positive(row, "item_i_d").unwrap(), 1)));
            match rule.trigger {
                ConsumptionTrigger::SpecifiedTreasure {
                    reward_type,
                    box_index,
                    box_id,
                } => {
                    counts[0] += 1;
                    assert_eq!(reward_type, 3);
                    assert!(
                        cat.dungeon_treasure_boxes(id)
                            .unwrap()
                            .contains(&(box_index, box_id))
                    );
                    if id == 9600102 {
                        assert_eq!(
                            (box_index, box_id, rule.cost),
                            (5, 39600102, Some((6008, 1)))
                        );
                    }
                }
                ConsumptionTrigger::Success => {
                    counts[1] += 1;
                    assert_eq!((id, rule.cost), (9600101, Some((6006, 1))));
                }
                other => panic!("unexpected {other:?} for {id}"),
            }
        }
        assert_eq!(counts, [10, 1]);
    }
}
