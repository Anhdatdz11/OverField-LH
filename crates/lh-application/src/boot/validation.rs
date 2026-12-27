use super::{BootProjectionGap, Query, Reason};
use lh_catalog::Catalog;
use lh_proto::pb;
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) fn ids(
    q: Query,
    field: &str,
    values: impl IntoIterator<Item = u32>,
    mut valid: impl FnMut(u32) -> bool,
) -> Result<(), BootProjectionGap> {
    let mut seen = BTreeSet::new();
    if values
        .into_iter()
        .all(|id| id > 0 && id <= i32::MAX as u32 && seen.insert(id) && valid(id))
    {
        Ok(())
    } else {
        Err(q.gap(field, Reason::Invalid))
    }
}

fn children<'a>(row: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    row[field].as_array().into_iter().flatten()
}

fn field_matches(row: &Value, field: &str, id: u32) -> bool {
    row[field].as_u64() == Some(u64::from(id))
}

pub(super) fn nested_has(row: &Value, array: &str, field: &str, id: u32) -> bool {
    children(row, array).any(|row| field_matches(row, field, id))
}

fn id_field(row: &Value, field: &str) -> Option<u32> {
    u32::try_from(row[field].as_u64()?).ok()
}

pub(super) fn moonstone(
    c: &Catalog,
    q: Query,
    r: &pb::AbilityBadgeListRsp,
) -> Result<(), BootProjectionGap> {
    let pages = c.rows("MoonStone", "stone_area_data");
    let page = |id| pages.iter().find(|row| field_matches(row, "scene_i_d", id));
    ids(
        q,
        "abilityBadgePages.page",
        r.ability_badge_pages.iter().map(|p| p.page),
        |id| page(id).is_some(),
    )?;
    for p in &r.ability_badge_pages {
        let unlock = page(p.page)
            .and_then(|row| id_field(row, "unlock_i_d"))
            .and_then(|id| c.row("MoonStone", "stone_unlock_data", id));
        ids(
            q,
            "abilityBadgePages.activeBoxIds",
            p.active_box_ids.iter().copied(),
            |id| {
                unlock.is_some_and(|row| {
                    nested_has(row, "stone_unlock_data_group_info", "box_i_d", id)
                })
            },
        )?;
    }
    let valid = |id| {
        pages
            .iter()
            .filter_map(|row| id_field(row, "reward_quest_i_d"))
            .filter_map(|key| c.row("MoonStone", "stone_reward_quest_data", key))
            .any(|row| {
                nested_has(
                    row,
                    "stone_reward_quest_data_group_info",
                    "achieve_condition_i_d",
                    id,
                )
            })
    };
    ids(
        q,
        "abilityBadgeAchieves.achieveId",
        r.ability_badge_achieves.iter().map(|a| a.achieve_id),
        |id| valid(id) || c.moonstone_unlock_condition(id),
    )?;
    ids(
        q,
        "abilityBadgeRewardAchieveIds",
        r.ability_badge_reward_achieve_ids.iter().copied(),
        valid,
    )
}

pub(super) fn treasure(
    c: &Catalog,
    q: Query,
    r: &pb::TreasureIllustrationInfoRsp,
) -> Result<(), BootProjectionGap> {
    for (field, file, table, records) in [
        ("utensil_reward", "Utensil", "utensil", &r.utensil_reward),
        ("book_reward", "Book", "book", &r.book_reward),
        (
            "treasure_reward",
            "Treasure",
            "treasure",
            &r.treasure_reward,
        ),
        ("shovel_reward", "Shovel", "shovel", &r.shovel_reward),
    ] {
        ids(q, field, records.iter().copied(), |id| {
            c.row(file, table, id).is_some()
        })?;
    }
    let mut kinds = BTreeSet::new();
    for entry in &r.achieves {
        if !kinds.insert(entry.achieve_type) {
            return Err(q.gap("achieves.achieve_type", Reason::Invalid));
        }
        let types = c.rows("ArchaeologyAchieve", "archaeology_achieve");
        let template = types
            .iter()
            .find(|row| {
                row["new_archaeology_type"].as_i64().unwrap_or_default()
                    == i64::from(entry.achieve_type)
            })
            .ok_or_else(|| q.gap("achieves.achieve_type", Reason::Invalid))?;
        let known = |id| nested_has(template, "items", "achieve_i_d", id);
        ids(
            q,
            "achieves.treasure_achieve",
            entry.treasure_achieve.iter().map(|a| a.achieve_id),
            known,
        )?;
        ids(
            q,
            "achieves.rewarded_treasure_achieve_id_lst",
            entry.rewarded_treasure_achieve_id_lst.iter().copied(),
            known,
        )?;
    }
    Ok(())
}

pub(super) fn life(
    c: &Catalog,
    q: Query,
    selector: i32,
    r: &pb::GetLifeInfoRsp,
) -> Result<(), BootProjectionGap> {
    let base = r
        .life_base_info
        .as_ref()
        .ok_or_else(|| q.gap("lifeBaseInfo", Reason::Missing))?;
    let skill = r
        .life_skill
        .as_ref()
        .ok_or_else(|| q.gap("lifeSkill", Reason::Missing))?;
    let achieve = r
        .life_achieve
        .as_ref()
        .ok_or_else(|| q.gap("lifeAchieve", Reason::Missing))?;
    if [base.life_type, skill.life_type, achieve.life_type] != [selector; 3] {
        return Err(q.gap("lifeType", Reason::Invalid));
    }
    let (file, table) = [
        ("Cooking", "cook_spell"),
        ("Fishing", "fishing_spell"),
        ("Make", "make_spell"),
        ("Handicraft", "handicraft_spell"),
        ("Spin", "spin_spell"),
        ("LifeGather", "life_gather_spell"),
    ][selector as usize - 1];
    ids(
        q,
        "lifeSkill.lifeSkillInfo.skillId",
        skill.life_skill_info.iter().map(|s| s.skill_id),
        |id| c.row(file, table, id).is_some(),
    )?;
    let known = |id| c.row("Achieve", "achieve", id).is_some();
    ids(
        q,
        "lifeAchieve.lifeAchieve",
        achieve.life_achieve.iter().map(|a| a.achieve_id),
        known,
    )?;
    ids(
        q,
        "lifeAchieve.rewardedLifeAchieveIdLst",
        achieve.rewarded_life_achieve_id_lst.iter().copied(),
        known,
    )
}

pub(super) fn achievement_group(c: &Catalog, id: u32) -> Option<&Value> {
    c.rows("AchieveQuest", "achieve_quest")
        .iter()
        .find(|row| field_matches(row, "achieve_group_i_d", id))?;
    c.row("AchieveQuest", "achieve_quest_group", id)
}

pub(super) fn group(
    c: &Catalog,
    q: Query,
    id: u32,
    r: &pb::GetAchieveOneGroupRsp,
) -> Result<(), BootProjectionGap> {
    let entry = r
        .current_group_achieve_info
        .as_ref()
        .ok_or_else(|| q.gap("currentGroupAchieveInfo", Reason::Missing))?;
    if entry.group_id != id {
        return Err(q.gap("currentGroupAchieveInfo.groupId", Reason::Invalid));
    }
    let template =
        achievement_group(c, id).ok_or_else(|| q.gap("groupId", Reason::UnsupportedSelector))?;
    let known = |id| {
        nested_has(
            template,
            "achieve_quest_group_info",
            "achieve_condition_i_d",
            id,
        )
    };
    ids(
        q,
        "achieveLst",
        entry.achieve_lst.iter().map(|a| a.achieve_id),
        known,
    )?;
    ids(
        q,
        "finishAchieveLst",
        entry.finish_achieve_lst.iter().map(|a| a.achieve_id),
        known,
    )?;
    ids(
        q,
        "rewardedAchieveIdLst",
        entry.rewarded_achieve_id_lst.iter().copied(),
        known,
    )
}

pub(super) fn explore(
    c: &Catalog,
    q: Query,
    r: &pb::ExploreInitRsp,
) -> Result<(), BootProjectionGap> {
    for (field, table, list) in [
        ("explore", "explore_area", &r.explore),
        ("activityExplore", "explore_activity", &r.activity_explore),
    ] {
        ids(q, field, list.iter().map(|e| e.explore_id), |id| {
            c.row("Explore", table, id).is_some()
        })?;
        for e in list {
            if e.collect_item_id
                .iter()
                .any(|&id| id > i32::MAX as u32 || c.item_tag(id).is_none())
            {
                return Err(q.gap("collectItemId", Reason::Invalid));
            }
        }
    }
    Ok(())
}

pub(super) fn mail(c: &Catalog, q: Query, r: &pb::GetMailsRsp) -> Result<(), BootProjectionGap> {
    ids(
        q,
        "mails.mail_id",
        r.mails.iter().map(|mail| mail.mail_id),
        |_| true,
    )?;
    for mail in &r.mails {
        if mail.model_id != 0 && c.row("Mail", "mail", mail.model_id).is_none() {
            return Err(q.gap("mails.model_id", Reason::Invalid));
        }
        for stack in &mail.items {
            valid_stack(c, q, stack)?;
        }
        for detail in &mail.reward {
            for info in detail
                .main_item
                .iter()
                .chain(&detail.transformed_item)
                .chain(&detail.extras)
            {
                if info.item_id > i32::MAX as u32 || c.item_tag(info.item_id) != Some(info.item_tag)
                {
                    return Err(q.gap("mails.reward.itemId/itemTag", Reason::Invalid));
                }
                use pb::item_info::Item;
                let match_id = match info.item.as_ref() {
                    Some(Item::BaseItem(stack)) => {
                        valid_stack(c, q, stack)?;
                        stack.item_id == info.item_id
                    }
                    Some(Item::Weapon(item)) => {
                        item.weapon_id == info.item_id && item.instance_id != 0
                    }
                    Some(Item::Armor(item)) => {
                        item.armor_id == info.item_id && item.instance_id != 0
                    }
                    Some(Item::Poster(item)) => {
                        item.poster_id == info.item_id && item.instance_id != 0
                    }
                    Some(Item::Outfit(item)) => item.outfit_id == info.item_id,
                    Some(Item::Inscription(item)) => item.inscription_id == info.item_id,
                    Some(Item::Character(item)) => item.character_id == info.item_id,
                    Some(Item::Treasure(item)) => item.item_id == info.item_id,
                    Some(Item::Pet(item)) => item.item_id == info.item_id && item.instance_id != 0,
                    None => false,
                };
                if !match_id {
                    return Err(q.gap("mails.reward.item", Reason::Invalid));
                }
            }
        }
    }
    Ok(())
}

fn valid_stack(c: &Catalog, q: Query, item: &pb::BaseItem) -> Result<(), BootProjectionGap> {
    if item.num < 0 || item.item_id > i32::MAX as u32 || c.item_tag(item.item_id).is_none() {
        return Err(q.gap("mails.items", Reason::Invalid));
    }
    Ok(())
}
