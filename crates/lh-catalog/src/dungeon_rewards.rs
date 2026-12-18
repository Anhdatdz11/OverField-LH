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
    training_tier: u32,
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
            training_tier: seen.len().min(6) as u32,
        })
    }

    /// Local training payout V1. Preview and explicit reward pools have distinct namespaces.
    pub fn training_reward_v1(
        &self,
        rule: &DungeonRule,
        roll: u64,
    ) -> Result<Vec<(u32, u32)>, DungeonRewardError> {
        let RewardSpec::TrainingPreview(preview) = rule.reward else {
            return Err(rule.error("show_reward_i_d", "expected training preview"));
        };
        let err = |reason| rule.error("Manual.manual_show_reward", reason);
        let rows = self
            .row("Manual", "manual_show_reward", preview)
            .and_then(|r| r["manual_reward_items"].as_array())
            .ok_or_else(|| err("reward preview missing or malformed"))?;
        let mut items = Vec::new();
        let mut gear = Vec::new();
        for entry in rows {
            if let Some(conditions) = entry.get("need_items")
                && !conditions
                    .as_array()
                    .ok_or_else(|| err("malformed condition list"))?
                    .is_empty()
            {
                continue;
            }
            let id = positive(entry, "item_i_d").ok_or_else(|| err("invalid item identifier"))?;
            let tag = self
                .item_tag(id)
                .ok_or_else(|| err("item has no catalog tag"))?;
            let count = if entry.get("show_num").is_some() {
                positive(entry, "show_num").ok_or_else(|| err("invalid item quantity"))?
            } else {
                1
            };
            match tag {
                2 if self.is_valid_drop_weapon(id) => gear.push(id),
                3 if self.is_valid_drop_armor(id) => gear.push(id),
                2 | 3 => (), // Exclude ineligible gear previews and development templates.
                _ => {
                    let multiplier = if matches!(id, 1 | 101) {
                        1
                    } else {
                        rule.training_tier
                    };
                    items.push((
                        id,
                        count
                            .checked_mul(multiplier)
                            .ok_or_else(|| err("quantity overflow"))?,
                    ));
                }
            }
        }
        if !gear.is_empty() {
            items.push((
                gear[(roll % gear.len() as u64) as usize],
                rule.training_tier,
            ));
        }
        if items.is_empty() {
            return Err(err("no grantable items"));
        }
        Ok(items)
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
