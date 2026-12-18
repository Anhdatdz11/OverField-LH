use crate::{
    ServiceError,
    handlers::{
        character_and_equipment::CharacterEquipmentRepository,
        exploration::{ExplorationRepository, TreasureBoxRow},
        gacha::{GachaImportReceipt, GachaRecordRow, GachaRepository},
        item_ops::{
            GrantOutcome, ITEM_ENERGY, NewCharacter, NewGear, grant_items,
            grant_items_with_unlock_filter, resolve_reward,
        },
        progression::{ProgressionRepository, QuestConditionRow, QuestRow},
    },
    ports::StoreError,
    state::Equipment,
};
use lh_catalog::{Catalog, sha256};
use lh_domain::{
    Profile,
    progression::{QUEST_STATUS_FINISH, QUEST_STATUS_IN_PROGRESS},
};
use lh_proto::pb;
use lh_types::{PlayerId, SceneId, UidTier, WorldLevelWire};
use prost::Message;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const ORIGIN_NEW_DAY0: &str = "new_day0";
pub const ORIGIN_V2_RECOVERED: &str = "v2_recovered";

pub const PHASE_PENDING_FIRST_LOGIN: &str = "pending_first_login";
pub const PHASE_GUIDE_SPACE: &str = "guide_space";
pub const PHASE_HOME_STORY: &str = "home_story";
pub const PHASE_POST_GACHA: &str = "post_gacha";
pub const PHASE_COMPLETED: &str = "completed";

pub const EFFECT_OPEN_SPACE: &str = "open_space";
pub const EFFECT_TUTORIAL_GACHA_SHI: &str = "tutorial_gacha_2000_shi";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnboardingRow {
    pub player_id: PlayerId,
    pub origin: String,
    pub flow_version: u32,
    pub phase: String,
    pub last_checkpoint: u32,
}

#[derive(Default)]
pub struct OpenSpaceGrant {
    pub grant: GrantOutcome,
    pub quest: Option<pb::Quest>,
    pub flags: Vec<u32>,
}

pub(crate) struct StarterCharacterSpec {
    pub character_id: u32,
    pub max_level: u32,
    pub hair: u32,
    pub clothes: u32,
    pub skills: Vec<u32>,
    pub default_weapon: Option<u32>,
}

impl StarterCharacterSpec {
    pub fn resolve(catalog: &Catalog) -> Result<Self, ServiceError> {
        let starter_id = catalog
            .global_config_u32("Init_Character_IDs")
            .filter(|&id| id != 0)
            .ok_or(StoreError::MissingConfig)?;
        let starter = catalog
            .character_row(starter_id)
            .ok_or(StoreError::MissingConfig)?;
        let field = |key| u32::try_from(starter.get(key)?.as_u64()?).ok();
        let skills = ["spell_i_ds", "ex_spell_i_ds"]
            .into_iter()
            .filter_map(|key| starter.get(key).and_then(Value::as_array))
            .flatten()
            .filter_map(|value| u32::try_from(value.as_u64()?).ok())
            .filter(|&id| id != 0)
            .collect();
        Ok(Self {
            character_id: starter_id,
            max_level: catalog.initial_character_max_level(starter_id),
            hair: field("hair_i_d").unwrap_or(0),
            clothes: field("cloth_i_d").unwrap_or(0),
            skills,
            default_weapon: field("default_weapon_i_d").filter(|&id| id != 0),
        })
    }

    pub async fn grant_to_player(
        &self,
        tx: &mut impl CharacterEquipmentRepository,
        catalog: &Catalog,
        player: PlayerId,
    ) -> Result<(), ServiceError> {
        let character = NewCharacter {
            character_id: self.character_id,
            max_level: self.max_level,
            hair: self.hair,
            clothes: self.clothes,
            hat: 0,
            orn: 0,
            skills: &self.skills,
        };
        tx.grant_character(player, &character).await?;
        tx.save_active_team(player, &[self.character_id]).await?;
        if let Some(weapon) = self.default_weapon {
            let gear = NewGear::level_one_weapon(catalog, weapon)?;
            let instance = tx.insert_instanced_gear(player, &gear).await?;
            let preset = Equipment {
                preset_index: 0,
                weapon_instance_id: Some(instance),
                armor_instance_ids: Vec::new(),
                poster_instance_ids: Vec::new(),
            };
            tx.save_equipment_preset(player, self.character_id, &preset)
                .await?;
            tx.set_gear_wearer(player, instance, Some(self.character_id))
                .await?;
        }
        for id in [self.hair, self.clothes] {
            if id != 0 && catalog.fashion_row(id).is_some() {
                tx.grant_fashion(player, id).await?;
            }
        }
        Ok(())
    }
}

/// Initializes a brand-new / blank account into true Day-0 state (`SceneGuide` 100,
/// starter character `101001`, energy only, zero pre-granted unlock tokens or `100013` finish).
/// Strictly a no-op if the player already owns any character or belongs to a non-Day-0 origin.
pub async fn ensure_day0_initialized_tx(
    tx: &mut impl CharacterEquipmentRepository,
    catalog: &Catalog,
    player: PlayerId,
    garden_name: &str,
    now_secs: u32,
) -> Result<bool, ServiceError> {
    if tx.has_any_character(player).await? {
        return Ok(false);
    }
    if let Some(existing) = tx.load_onboarding(player).await?
        && existing.origin != ORIGIN_NEW_DAY0
    {
        return Ok(false);
    }

    let init_scene = catalog
        .global_config_u32("Player_Initial_Scenario_ID")
        .filter(|&id| id != 0)
        .unwrap_or(100);
    let (pos, yaw) = catalog
        .public_scene_spawn(init_scene)
        .unwrap_or(([0.0, 0.0, 0.0], 0.0));
    let spec = StarterCharacterSpec::resolve(catalog)?;

    tx.create_player_garden_if_absent(player, garden_name)
        .await?;
    spec.grant_to_player(tx, catalog, player).await?;
    if let Some(capacity) = catalog.global_config_u32("Player_Energy_Max_Count") {
        grant_items(tx, catalog, player, &[(ITEM_ENERGY, capacity)]).await?;
    }
    let mut extra_starter = Vec::new();
    for &(item_id, count) in crate::lh_policy::STARTER_DAY0_ITEMS {
        if catalog.item_is_released(item_id) && tx.stackable_balance(player, item_id).await? == 0 {
            extra_starter.push((item_id, count));
        }
    }
    if !extra_starter.is_empty() {
        grant_items(tx, catalog, player, &extra_starter).await?;
    }
    let head_id = if catalog.item_is_released(crate::lh_policy::DEFAULT_DAY0_HEAD_ID) {
        crate::lh_policy::DEFAULT_DAY0_HEAD_ID
    } else {
        0
    };
    let bg_id = if catalog.item_is_released(crate::lh_policy::DEFAULT_DAY0_PHONE_BACKGROUND_ID) {
        crate::lh_policy::DEFAULT_DAY0_PHONE_BACKGROUND_ID
    } else {
        0
    };
    let case_id = if catalog.item_is_released(crate::lh_policy::DEFAULT_DAY0_PHONE_CASE_ID) {
        crate::lh_policy::DEFAULT_DAY0_PHONE_CASE_ID
    } else {
        0
    };
    tx.set_day0_profile_defaults(player, head_id, bg_id, case_id, now_secs)
        .await?;
    tx.set_player_scene_pose(player, init_scene, init_scene, init_scene, pos, yaw)
        .await?;
    let retained: BTreeMap<String, String> = crate::boot::fresh_coverage(catalog, player)
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_string()))
        .collect();
    tx.insert_retained_sections_if_absent(player, &retained)
        .await?;
    tx.upsert_onboarding(&OnboardingRow {
        player_id: player,
        origin: ORIGIN_NEW_DAY0.to_owned(),
        flow_version: 1,
        phase: PHASE_GUIDE_SPACE.to_owned(),
        last_checkpoint: 0,
    })
    .await?;
    Ok(true)
}

/// Applies the one-time Day-0 transition out of `SceneGuide` (`open_space`: reward `600` + quest `100011`).
/// Only executes for `origin == "new_day0"` and uses durable `player_onboarding_effects`.
pub async fn apply_open_space_transition_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    checkpoint_hint: u32,
) -> Result<Option<OpenSpaceGrant>, ServiceError> {
    let Some(mut row) = tx.load_onboarding(player).await? else {
        return Ok(None);
    };
    if row.origin != ORIGIN_NEW_DAY0 {
        return Ok(None);
    }
    let receipt_meta = serde_json::json!({
        "trigger": "open_space",
        "checkpoint": checkpoint_hint,
    })
    .to_string();
    if !tx
        .claim_onboarding_effect(player, 1, EFFECT_OPEN_SPACE, &receipt_meta)
        .await?
    {
        return Ok(None);
    }

    let reward_id = catalog.global_config_u32("InitialReward").unwrap_or(600);
    let (lv, _) = tx.player_level_and_exp(player).await?;
    let mut items = resolve_reward(tx, catalog, player, reward_id, lv)
        .await?
        .unwrap_or_default();
    if let Some(umbrella) = catalog
        .global_config_u32("Player_Default_Umbrella_ItemID")
        .filter(|&id| id != 0)
        && !items.iter().any(|&(id, _)| id == umbrella)
    {
        items.push((umbrella, 1));
    }
    let grant = if items.is_empty() {
        GrantOutcome::default()
    } else {
        grant_items_with_unlock_filter(
            tx,
            catalog,
            player,
            &items,
            Some(crate::lh_policy::TUTORIAL_UNLOCK_FUNCTIONS),
        )
        .await?
    };

    let initial_quest_id = catalog.global_config_u32("InitialQuest").unwrap_or(100_011);
    let mut quest_wire = None;
    let mut flags = Vec::new();
    if tx.get_quest(player, initial_quest_id).await?.is_none()
        && let Some(cfg) = catalog.quest_row(initial_quest_id)
    {
        let cond_ids = catalog.quest_condition_ids(initial_quest_id);
        let conditions = cond_ids
            .iter()
            .map(|&condition_id| QuestConditionRow {
                condition_id,
                progress: 0,
                status: QUEST_STATUS_IN_PROGRESS,
            })
            .collect();
        let quest_row = QuestRow {
            quest_id: initial_quest_id,
            quest_type: cfg["new_type"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .unwrap_or(1),
            status: QUEST_STATUS_IN_PROGRESS,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions,
        };
        tx.upsert_quest(player, &quest_row).await?;
        quest_wire = Some(crate::handlers::progression::quest_wire(&quest_row));
        flags = catalog
            .flag_ids_for_achieve_conditions(&cond_ids)
            .into_iter()
            .filter(|&fid| !catalog.is_default_scene_flag(fid))
            .collect();
    }

    if matches!(
        row.phase.as_str(),
        PHASE_PENDING_FIRST_LOGIN | PHASE_GUIDE_SPACE
    ) {
        row.phase = PHASE_HOME_STORY.to_owned();
    }
    row.last_checkpoint = row.last_checkpoint.max(checkpoint_hint).max(9);
    tx.upsert_onboarding(&row).await?;

    Ok(Some(OpenSpaceGrant {
        grant,
        quest: quest_wire,
        flags,
    }))
}

#[derive(Deserialize)]
struct DeferredTable<T> {
    #[serde(default = "Vec::new")]
    rows: Vec<T>,
}

#[derive(Deserialize)]
struct DeferredGachaRecordRow {
    gacha_id: u32,
    item_id: u32,
    gacha_time: i64,
}

#[derive(Deserialize)]
struct BytesB64 {
    __bytes_b64__: String,
}

#[derive(Deserialize)]
struct DeferredQuestRow {
    quest_id: u32,
    quest_blob: BytesB64,
}

#[derive(Deserialize)]
struct DeferredChapterRow {
    chapter_blob: BytesB64,
}

#[derive(Deserialize)]
struct DeferredPlayerKvRow {
    ns: String,
    k: String,
    v: Value,
}

#[derive(Deserialize)]
struct DeferredClaimedRewardRow {
    system: String,
    key: String,
}

fn invalid_v2(reason: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("v2 deferred recovery: {reason}"),
    )))
}

fn decode_b64(input: &str) -> Result<Vec<u8>, StoreError> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return Err(invalid_v2("invalid base64 length"));
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let mut vals = [0_u8; 4];
        let mut pad = 0_usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 || (i == 2 && chunk[3] != b'=') {
                    return Err(invalid_v2("invalid base64 padding"));
                }
                pad += 1;
                vals[i] = 0;
            } else {
                if pad > 0 {
                    return Err(invalid_v2("unexpected character after base64 padding"));
                }
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return Err(invalid_v2("invalid base64 character")),
                };
            }
        }
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if pad < 2 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if pad == 0 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Ok(out)
}

pub async fn reconcile_v2_deferred_state_tx(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError> {
    reconcile_v2_gacha_tx(tx, catalog, player).await?;
    reconcile_v2_progression_tx(tx, catalog, player).await?;
    Ok(())
}

async fn reconcile_v2_gacha_tx(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError> {
    if tx.has_import_receipt(player, "gacha", 2).await? {
        return Ok(());
    }
    let Some(raw) = tx
        .read_retained_section(player, "legacy_v2_deferred.table.gacha_record")
        .await?
    else {
        return Ok(());
    };
    let parsed: DeferredTable<DeferredGachaRecordRow> =
        serde_json::from_str(&raw).map_err(invalid_v2)?;
    if parsed.rows.is_empty() {
        return Ok(());
    }

    let existing_records = tx.list_gacha_records_all(player).await?;
    let mut existing_counts: BTreeMap<(u32, u32, i64), u32> = BTreeMap::new();
    for rec in &existing_records {
        *existing_counts
            .entry((rec.gacha_id, rec.item_id, rec.gacha_time))
            .or_default() += 1;
    }

    let mut already_equal = 0_u32;
    let mut banner_deltas: BTreeMap<u32, u32> = BTreeMap::new();
    for row in &parsed.rows {
        let key = (row.gacha_id, row.item_id, row.gacha_time);
        if let Some(cnt) = existing_counts.get_mut(&key)
            && *cnt > 0
        {
            *cnt -= 1;
            already_equal = already_equal.saturating_add(1);
            continue;
        }
        tx.insert_gacha_record(
            player,
            &GachaRecordRow {
                gacha_id: row.gacha_id,
                item_id: row.item_id,
                gacha_time: row.gacha_time,
            },
        )
        .await?;
        *banner_deltas.entry(row.gacha_id).or_default() += 1;
    }

    for (&gacha_id, &delta) in &banner_deltas {
        tx.add_banner_draw_count(player, gacha_id, delta).await?;
    }

    let normalized_bytes = serde_json::to_vec(&banner_deltas).map_err(invalid_v2)?;
    let receipt = GachaImportReceipt {
        history_rows: 0,
        boot_rows: 0,
        legacy_rows: u32::try_from(parsed.rows.len()).unwrap_or(u32::MAX),
        already_equal,
        source_sha256: sha256(raw.as_bytes()),
        catalog_sha256: catalog.manifest_sha256().to_owned(),
        normalized_sha256: sha256(&normalized_bytes),
    };
    tx.record_section_import_receipt(player, "gacha", 2, &receipt)
        .await?;
    Ok(())
}

async fn reconcile_v2_progression_tx(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError> {
    if tx
        .has_import_receipt(player, "v2_deferred_progression", 1)
        .await?
    {
        return Ok(());
    }

    let raw_quests = tx
        .read_retained_section(player, "legacy_v2_deferred.table.quests")
        .await?;
    let raw_kv = tx
        .read_retained_section(player, "legacy_v2_deferred.table.player_kv")
        .await?;
    let raw_chapters = tx
        .read_retained_section(player, "legacy_v2_deferred.table.chapters")
        .await?;
    let raw_claims = tx
        .read_retained_section(player, "legacy_v2_deferred.table.claimed_rewards")
        .await?;
    if raw_quests.is_none() && raw_kv.is_none() && raw_chapters.is_none() && raw_claims.is_none() {
        return Ok(());
    }

    let mut legacy_rows = 0_u32;
    let mut already_equal = 0_u32;
    let mut saw_100013_finish = false;
    let mut recovered_quests = BTreeSet::new();

    if let Some(raw) = raw_quests.as_deref() {
        let parsed: DeferredTable<DeferredQuestRow> =
            serde_json::from_str(raw).map_err(invalid_v2)?;
        for entry in parsed.rows {
            let bytes = decode_b64(&entry.quest_blob.__bytes_b64__)?;
            let proto = pb::Quest::decode(bytes.as_slice()).map_err(invalid_v2)?;
            let quest_id = proto.quest_id.max(entry.quest_id);
            let Some(cfg) = catalog.quest_row(quest_id) else {
                continue;
            };
            legacy_rows = legacy_rows.saturating_add(1);
            let quest_type = cfg["new_type"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .unwrap_or(0);
            let row = QuestRow {
                quest_id,
                quest_type,
                status: proto.status,
                complete_count: proto.complete_count,
                bonus_times: proto.bonus_times,
                activity_id: proto.activity_id,
                conditions: proto
                    .conditions
                    .into_iter()
                    .map(|c| QuestConditionRow {
                        condition_id: c.condition_id,
                        progress: c.progress,
                        status: c.status,
                    })
                    .collect(),
            };
            if quest_id == 100_013 && row.status >= QUEST_STATUS_FINISH {
                saw_100013_finish = true;
            }
            if !tx.upsert_quest_monotonic(player, &row).await? {
                already_equal = already_equal.saturating_add(1);
            }
            recovered_quests.insert(quest_id);
        }
    }

    if let Some(raw) = raw_kv.as_deref() {
        let parsed: DeferredTable<DeferredPlayerKvRow> =
            serde_json::from_str(raw).map_err(invalid_v2)?;
        for row in parsed.rows {
            if row.ns == "archive" {
                let value = match row.v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                if !row.k.is_empty() {
                    tx.upsert_archive_kv_if_absent(player, &row.k, &value)
                        .await?;
                }
            } else if row.ns == "tutorial"
                && let Ok(tid) = row.k.parse::<u32>()
                && tid > 0
            {
                tx.record_tutorial_if_absent(player, tid, "").await?;
            }
        }
    }

    if let Some(raw) = raw_chapters.as_deref() {
        let parsed: DeferredTable<DeferredChapterRow> =
            serde_json::from_str(raw).map_err(invalid_v2)?;
        for entry in parsed.rows {
            let bytes = decode_b64(&entry.chapter_blob.__bytes_b64__)?;
            let chapter = pb::Chapter::decode(bytes.as_slice()).map_err(invalid_v2)?;
            for story_id in chapter.rewarded_story_ids {
                if catalog.story_row(story_id).is_some() {
                    tx.mark_story_rewarded(player, story_id).await?;
                }
            }
        }
    }

    if let Some(raw) = raw_claims.as_deref() {
        let parsed: DeferredTable<DeferredClaimedRewardRow> =
            serde_json::from_str(raw).map_err(invalid_v2)?;
        if parsed
            .rows
            .iter()
            .any(|r| r.system == "tutorial_reward" && r.key == EFFECT_OPEN_SPACE)
        {
            tx.claim_onboarding_effect(player, 1, EFFECT_OPEN_SPACE, r#"{"source":"v2_deferred"}"#)
                .await?;
        }
    }

    let has_shi_pull = tx
        .list_gacha_records_all(player)
        .await?
        .iter()
        .any(|r| r.gacha_id == 2000 && r.item_id == 102_001);
    if saw_100013_finish || has_shi_pull {
        tx.claim_onboarding_effect(
            player,
            1,
            EFFECT_TUTORIAL_GACHA_SHI,
            r#"{"source":"v2_deferred"}"#,
        )
        .await?;
    }

    if tx.load_onboarding(player).await?.is_none() {
        tx.upsert_onboarding(&OnboardingRow {
            player_id: player,
            origin: ORIGIN_V2_RECOVERED.to_owned(),
            flow_version: 1,
            phase: PHASE_COMPLETED.to_owned(),
            last_checkpoint: 24,
        })
        .await?;
    }

    let source_sha256 = sha256(
        format!(
            "{:?}:{:?}:{:?}:{:?}",
            raw_quests.as_deref().unwrap_or(""),
            raw_kv.as_deref().unwrap_or(""),
            raw_chapters.as_deref().unwrap_or(""),
            raw_claims.as_deref().unwrap_or("")
        )
        .as_bytes(),
    );
    let normalized_bytes = serde_json::to_vec(&recovered_quests).map_err(invalid_v2)?;
    let receipt = GachaImportReceipt {
        history_rows: 0,
        boot_rows: 0,
        legacy_rows,
        already_equal,
        source_sha256,
        catalog_sha256: catalog.manifest_sha256().to_owned(),
        normalized_sha256: sha256(&normalized_bytes),
    };
    tx.record_section_import_receipt(player, "v2_deferred_progression", 1, &receipt)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
struct DeferredTreasureBoxRow {
    box_id: Value,
    box_blob: BytesB64,
}

/// Idempotently reconciles legacy v2 `treasure_box` rows retained inside
/// `legacy_v2_deferred.table.treasure_box` without overwriting existing rows or re-granting items.
pub async fn reconcile_v2_treasure_boxes_tx<T>(
    tx: &mut T,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError>
where
    T: GachaRepository + ExplorationRepository,
{
    if tx.has_import_receipt(player, "treasure_box", 1).await? {
        return Ok(());
    }
    let Some(raw) = tx
        .read_retained_section(player, "legacy_v2_deferred.table.treasure_box")
        .await?
    else {
        return Ok(());
    };
    let parsed: DeferredTable<DeferredTreasureBoxRow> =
        serde_json::from_str(&raw).map_err(invalid_v2)?;
    if parsed.rows.is_empty() {
        return Ok(());
    }

    let loc_scene = pb::TreasureBoxLocType::Scene as i32;
    let box_static = pb::TreasureBoxType::Static as i32;
    let open_state = pb::TreasureBoxState::Open as i32;
    let mut already_equal = 0_u32;
    let mut recovered_keys = Vec::new();

    for row in &parsed.rows {
        let bytes = decode_b64(&row.box_blob.__bytes_b64__)?;
        let blob = pb::TreasureBoxData::decode(&bytes[..])
            .map_err(|err| invalid_v2(format!("treasure_box decode: {err}")))?;
        let normalized_refresh = if blob.next_refresh_time > 100_000_000_000 {
            blob.next_refresh_time / 1_000
        } else {
            blob.next_refresh_time.max(0)
        };
        if let Some(key_str) = row.box_id.as_str() {
            let mut parts = key_str.split(':');
            if let (Some("scene"), Some(sc), Some(idx), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && let (Ok(scene_id), Ok(box_index)) = (sc.parse::<u32>(), idx.parse::<u32>())
            {
                recovered_keys.push(key_str.to_owned());
                if tx
                    .load_treasure_box(player, scene_id, loc_scene, box_static, box_index)
                    .await?
                    .is_some()
                {
                    already_equal = already_equal.saturating_add(1);
                    continue;
                }
                tx.upsert_treasure_box(
                    player,
                    &TreasureBoxRow {
                        scope_id: scene_id,
                        loc_type: loc_scene,
                        box_type: box_static,
                        box_index,
                        opened: blob.state == open_state,
                        picked_mask: 0,
                        next_refresh_time: normalized_refresh,
                        pending_items: Vec::new(),
                        dynamic: None,
                        run_id: None,
                    },
                )
                .await?;
            }
        } else if let Some(neg_id) = row.box_id.as_i64()
            && neg_id < 0
        {
            let effect_key = format!("legacy_v2_dyn_box:{neg_id}:{}", blob.box_id);
            recovered_keys.push(effect_key.clone());
            let meta = serde_json::json!({
                "legacy_box_id": neg_id,
                "template_id": blob.box_id,
                "state": blob.state,
            })
            .to_string();
            if !tx
                .claim_onboarding_effect(player, 1, &effect_key, &meta)
                .await?
            {
                already_equal = already_equal.saturating_add(1);
            }
            if matches!(blob.box_id, 3_001 | 3_002) {
                let gp_key = format!("scene100_gameplay_box:{}", blob.box_id - 2_000);
                let _ = tx
                    .claim_onboarding_effect(player, 1, &gp_key, &meta)
                    .await?;
            }
        }
    }

    let normalized_bytes = serde_json::to_vec(&recovered_keys).map_err(invalid_v2)?;
    let receipt = GachaImportReceipt {
        history_rows: 0,
        boot_rows: 0,
        legacy_rows: u32::try_from(parsed.rows.len()).unwrap_or(u32::MAX),
        already_equal,
        source_sha256: sha256(raw.as_bytes()),
        catalog_sha256: catalog.manifest_sha256().to_owned(),
        normalized_sha256: sha256(&normalized_bytes),
    };
    tx.record_section_import_receipt(player, "treasure_box", 1, &receipt)
        .await?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct BlankSlotSpec {
    pub account_type: u32,
    pub sdk_uid: String,
    pub player: PlayerId,
    pub name: String,
    pub utc: String,
}

pub async fn provision_blank_slot<S: crate::ports::UnitOfWork>(
    store: &S,
    catalog: &Catalog,
    rng: &mut (impl crate::ports::UidRandom + Send),
    spec: BlankSlotSpec,
) -> Result<Profile, ServiceError>
where
    for<'a> S::Transaction<'a>: ProgressionRepository,
{
    if spec.player.0 == 0 || spec.name.trim().is_empty() || spec.sdk_uid.is_empty() {
        return Err(lh_domain::DomainError::InvalidInput.into());
    }
    let init_scene = SceneId(
        catalog
            .global_config_u32("Player_Initial_Scenario_ID")
            .filter(|&id| id != 0)
            .unwrap_or(100),
    );
    let command = crate::ProvisionPlayer {
        account_type: spec.account_type,
        sdk_uid: spec.sdk_uid,
        player: spec.player,
        name: spec.name.trim().to_owned(),
        tier: UidTier::Standard,
        world_level: WorldLevelWire::try_from(0)
            .map_err(|_| lh_domain::DomainError::WorldLevelLocked)?,
        scene: init_scene,
        utc: spec.utc,
    };
    let mut tx = store.begin().await?;
    let result = async {
        let profile = crate::allocate_profile(&mut tx, catalog, rng, &command).await?;
        tx.upsert_onboarding(&OnboardingRow {
            player_id: profile.id(),
            origin: ORIGIN_NEW_DAY0.to_owned(),
            flow_version: 1,
            phase: PHASE_PENDING_FIRST_LOGIN.to_owned(),
            last_checkpoint: 0,
        })
        .await?;
        Ok(profile)
    }
    .await;
    crate::finish(tx, result).await
}
