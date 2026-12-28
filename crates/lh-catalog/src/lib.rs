#![forbid(unsafe_code)]

mod dungeon_rewards;
mod lookups;
mod png_decode;
mod star_tree;
pub use dungeon_rewards::{
    ConsumptionTrigger, DungeonCostRule, DungeonRewardError, DungeonRule, RewardSpec,
};
pub use lookups::{
    ABYSS_REGULAR_SEASON_ID, AbilityLevelTemplate, ArmorStatTemplate, BlessingTreeNodeTemplate,
    BossRushStageTemplate, CharacterAchieveEntry, CharacterAchieveRewardEntry, ChestLootModifiers,
    DisassembleDrop, ExploreActivityTemplate, ExploreAreaTemplate, ExploreIntervalTemplate,
    FishingEvent, GachaBannerTemplate, GatherReward, GearRollProfile, HIDDEN_CHEST_SKILL_STONES,
    LifeLevelQuest, LifeRecipeKind, LifeRecipeTemplate, LifeSkillEffects, LifeSkillStepTemplate,
    MailTemplate, ManualFlagEntry, MoonStoneBoxTemplate, OverworldBeamDrop, PetTemplate,
    QuickObtainingTier, RestaurantDungeonTemplate, RestaurantFoodTemplate, RestaurantPoolTemplate,
    RestaurantQuestTemplate, RewardItemSpec, RewardPoolRef, SandbagActivityTemplate,
    SandbagPoolTemplate, SandbagServerMilestone, ScaledGearTemplate, SceneExplorationSchema,
    ShopOffer, ShovelTemplate, TurntableRule, TurntableSlotTemplate, WeaponStatTemplate,
    abyss_active_season_from_rows, format_cn_datetime, parse_cn_datetime,
    resolve_battle_pass_from_seasons, reward_entropy, rolling_cn_month_window,
};

use lh_types::{PlayerLabel, SceneId, WorldLevelDb, WorldLevelWire};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

pub const MANIFEST: &str = "derived_manifest.sha256.json";
pub const CN_NOV25_MANIFEST_SHA256: &str =
    "af4c38560b8025a62d1aa3b4a16a668da465902bda29cff13f0794aced4f820f";

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Json {
        path: String,
        source: serde_json::Error,
    },
    #[error("catalog integrity check failed for {0}")]
    Integrity(String),
}

#[derive(Deserialize)]
struct Manifest {
    format: String,
    profile: String,
    file_count: usize,
    files: BTreeMap<String, FilePin>,
}

#[derive(Deserialize)]
struct FilePin {
    bytes: usize,
    sha256: String,
}

#[derive(Deserialize)]
struct Table<Row> {
    datas: Vec<Row>,
}

#[derive(Deserialize)]
struct Levels {
    world_level: Table<WorldLevelRow>,
}

#[derive(Deserialize)]
struct WorldLevelRow {
    i_d: u32,
    #[serde(default)]
    level: u32,
    monster_level: u32,
    #[serde(default)]
    world_level_info: Vec<WorldLevelRequirement>,
}

#[derive(Clone, Debug)]
pub struct WorldLevel {
    pub display: WorldLevelDb,
    pub wire: WorldLevelWire,
    pub monster_level: u32,
    pub requirements: Vec<WorldLevelRequirement>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct WorldLevelRequirement {
    pub achieve_i_d: u32,
    #[serde(default)]
    pub flag_i_d: u32,
}

#[derive(Deserialize)]
struct Scenes {
    scene: Table<SceneRow>,
}

#[derive(Deserialize)]
struct SceneRow {
    i_d: u32,
    #[serde(default)]
    scene_name: String,
}

#[derive(Debug)]
pub struct Scene {
    pub id: SceneId,
    pub name: String,
}

#[derive(Deserialize)]
struct Unlocks {
    player_unlock: Table<PlayerUnlock>,
}

#[derive(Deserialize)]
struct Items {
    item: Table<ItemRow>,
}

#[derive(Deserialize)]
struct ItemRow {
    i_d: u32,
    #[serde(default)]
    new_bag_item_tag: i32,
}

#[derive(Debug, Deserialize)]
pub struct PlayerUnlock {
    #[serde(rename = "i_d")]
    pub id: u32,
    #[serde(rename = "item_i_d", default)]
    pub item_id: u32,
    #[serde(default)]
    pub new_unlock_function_type: u32,
}

pub struct Catalog {
    manifest_sha256: String,
    resources: BTreeMap<String, Value>,
    row_index: BTreeMap<String, BTreeMap<String, std::collections::HashMap<u64, usize>>>,
    levels: Vec<WorldLevel>,
    scenes: Vec<Scene>,
    unlocks: Vec<PlayerUnlock>,
    item_tags: BTreeMap<u32, i32>,
    swirl_textures: [Option<png_decode::DecodedPng>; 4],
    progress_index: std::sync::OnceLock<lookups::ProgressIndex>,
    forbidden_labels: BTreeSet<PlayerLabel>,
}

impl Catalog {
    pub fn load_cn_nov25(root: &Path) -> Result<Self, CatalogError> {
        Self::load(root, CN_NOV25_MANIFEST_SHA256, "cn_nov25_compiled")
    }

    /// Both the manifest pin and expected profile must come from trusted configuration.
    pub fn load(root: &Path, pin: &str, profile: &str) -> Result<Self, CatalogError> {
        let root = canonicalize(root)?;
        let manifest = read_beneath(&root, MANIFEST)?;
        Self::from_reader(&manifest, pin, profile, |name| read_beneath(&root, name))
    }

    pub fn from_reader(
        raw_manifest: &[u8],
        pin: &str,
        profile: &str,
        mut read: impl FnMut(&str) -> Result<Vec<u8>, CatalogError>,
    ) -> Result<Self, CatalogError> {
        let actual = sha256(raw_manifest);
        if actual != pin {
            return Err(CatalogError::Integrity(MANIFEST.into()));
        }
        let manifest: Manifest = json(MANIFEST, raw_manifest)?;
        if manifest.format != "overfield-derived-gamedata/v3"
            || manifest.profile != profile
            || manifest.file_count != manifest.files.len()
        {
            return Err(CatalogError::Integrity(MANIFEST.into()));
        }
        let mut resources = BTreeMap::new();
        let mut forbidden_labels = BTreeSet::new();
        let mut swirl_textures: [Option<png_decode::DecodedPng>; 4] = Default::default();
        for (name, expected) in manifest.files {
            validate_path(&name)?;
            let bytes = read(&name)?;
            if bytes.len() != expected.bytes || sha256(&bytes) != expected.sha256 {
                return Err(CatalogError::Integrity(name));
            }
            if name.starts_with("data/") && name.ends_with(".json") {
                let data = json(&name, &bytes)?;
                collect_ids(&data, &mut forbidden_labels);
                resources.insert(name, data);
            } else if let Some(rest) = name.strip_prefix("swirlnoisetexture/")
                && let Some(num) = rest.strip_suffix(".png")
                && let Ok(idx) = num.parse::<usize>()
                && (1..=4).contains(&idx)
            {
                let tex = png_decode::decode_rgba(&bytes)
                    .map_err(|_| CatalogError::Integrity(name.clone()))?;
                swirl_textures[idx - 1] = Some(tex);
            }
        }
        let levels: Levels = typed(&resources, "data/Level.json")?;
        let mut seen_levels = BTreeSet::new();
        let levels = levels
            .world_level
            .datas
            .into_iter()
            .map(|row| {
                let error = || CatalogError::Integrity("data/Level.json: world_level".into());
                let display = WorldLevelDb::try_from(row.i_d).map_err(|_| error())?;
                let wire = WorldLevelWire::try_from(row.level).map_err(|_| error())?;
                if WorldLevelWire::from(display) != wire || !seen_levels.insert(wire.get()) {
                    return Err(error());
                }
                Ok(WorldLevel {
                    display,
                    wire,
                    monster_level: row.monster_level,
                    requirements: row.world_level_info,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if levels.len() != 6 {
            return Err(CatalogError::Integrity(
                "data/Level.json: world_level".into(),
            ));
        }
        let scenes: Scenes = typed(&resources, "data/Scene.json")?;
        let scenes = scenes
            .scene
            .datas
            .into_iter()
            .map(|row| Scene {
                id: SceneId(row.i_d),
                name: row.scene_name,
            })
            .collect();
        let unlocks: Unlocks = typed(&resources, "data/PlayerUnlock.json")?;
        let item_tags = if resources.contains_key("data/Item.json") {
            let items: Items = typed(&resources, "data/Item.json")?;
            items
                .item
                .datas
                .into_iter()
                .map(|row| (row.i_d, row.new_bag_item_tag))
                .collect()
        } else {
            BTreeMap::new()
        };
        let mut row_index: BTreeMap<
            String,
            BTreeMap<String, std::collections::HashMap<u64, usize>>,
        > = BTreeMap::new();
        for (path, doc) in &resources {
            let Some(file) = path
                .strip_prefix("data/")
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            let Some(tables) = doc.as_object() else {
                continue;
            };
            let mut file_map = BTreeMap::new();
            for (table_name, table_val) in tables {
                if let Some(datas) = table_val.get("datas").and_then(Value::as_array) {
                    let mut ids = std::collections::HashMap::with_capacity(datas.len());
                    for (idx, row) in datas.iter().enumerate() {
                        if let Some(id) = row.get("i_d").and_then(Value::as_u64) {
                            ids.entry(id).or_insert(idx);
                        }
                    }
                    file_map.insert(table_name.clone(), ids);
                }
            }
            row_index.insert(file.to_owned(), file_map);
        }
        Ok(Self {
            manifest_sha256: actual,
            resources,
            row_index,
            levels,
            scenes,
            unlocks: unlocks.player_unlock.datas,
            item_tags,
            swirl_textures,
            progress_index: std::sync::OnceLock::new(),
            forbidden_labels,
        })
    }

    pub fn swirl_texture(&self, id: u32) -> Option<(u32, u32, &[u8])> {
        let idx = usize::try_from(id).ok()?.checked_sub(1)?;
        let tex = self.swirl_textures.get(idx)?.as_ref()?;
        Some((tex.width, tex.height, &tex.rgba))
    }

    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }
    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }
    pub fn world_levels(&self) -> &[WorldLevel] {
        &self.levels
    }
    pub fn world_level(&self, level: WorldLevelWire) -> Option<&WorldLevel> {
        self.levels.iter().find(|row| row.wire == level)
    }
    pub fn scenes(&self) -> &[Scene] {
        &self.scenes
    }
    pub fn player_unlocks(&self) -> &[PlayerUnlock] {
        &self.unlocks
    }
    pub fn is_unlock_id(&self, id: u32) -> bool {
        (100_000_000..=101_000_005).contains(&id) && self.unlocks.iter().any(|row| row.id == id)
    }
    pub fn item_tag(&self, id: u32) -> Option<i32> {
        self.item_tags.get(&id).copied()
    }
    pub fn is_unlock_token(&self, id: u32) -> bool {
        self.is_unlock_id(id) && self.item_tag(id) == Some(22)
    }
    pub fn rows(&self, file: &str, table: &str) -> &[Value] {
        self.resources
            .get(&format!("data/{file}.json"))
            .and_then(|value| value.get(table))
            .and_then(|value| value.get("datas"))
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
    pub fn row(&self, file: &str, table: &str, id: u32) -> Option<&Value> {
        let rows = self.rows(file, table);
        let idx = self
            .row_index
            .get(file)?
            .get(table)?
            .get(&u64::from(id))
            .copied()?;
        rows.get(idx)
    }
    pub fn poster_illustration(&self, id: u32) -> Option<u32> {
        let row = self
            .rows("Poster", "poster")
            .iter()
            .find(|row| row["item_i_d"].as_u64() == Some(u64::from(id)))?;
        let illustration = u32::try_from(row["illustration_i_d"].as_u64()?).ok()?;
        self.row("Poster", "poster_illustration", illustration)?;
        (illustration != 0 && illustration <= i32::MAX as u32).then_some(illustration)
    }
    pub fn armor_slot(&self, id: u32) -> Option<i32> {
        let row = self.row("Armor", "armor", id)?;
        match row.get("new_equip_type") {
            Some(value) => i32::try_from(value.as_i64()?)
                .ok()
                .filter(|slot| (0..4).contains(slot)),
            None => Some(0),
        }
    }
    pub fn forbidden_labels(&self) -> &BTreeSet<PlayerLabel> {
        &self.forbidden_labels
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes).as_slice())
}

fn json<T: serde::de::DeserializeOwned>(path: &str, bytes: &[u8]) -> Result<T, CatalogError> {
    serde_json::from_slice(bytes).map_err(|source| CatalogError::Json {
        path: path.into(),
        source,
    })
}

fn typed<T: serde::de::DeserializeOwned>(
    resources: &BTreeMap<String, Value>,
    path: &str,
) -> Result<T, CatalogError> {
    let value = resources
        .get(path)
        .ok_or_else(|| CatalogError::Integrity(path.into()))?;
    T::deserialize(value).map_err(|source| CatalogError::Json {
        path: path.into(),
        source,
    })
}

fn validate_path(path: &str) -> Result<(), CatalogError> {
    if path.is_empty()
        || path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || path.contains(['\\', ':'])
        || Path::new(path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(CatalogError::Integrity(path.into()));
    }
    Ok(())
}

fn canonicalize(path: &Path) -> Result<PathBuf, CatalogError> {
    fs::canonicalize(path).map_err(|source| CatalogError::Io {
        path: path.into(),
        source,
    })
}

fn read_beneath(root: &Path, path: &str) -> Result<Vec<u8>, CatalogError> {
    validate_path(path)?;
    let resolved = canonicalize(&root.join(path))?;
    if !resolved.starts_with(root) {
        return Err(CatalogError::Integrity(path.into()));
    }
    fs::read(&resolved).map_err(|source| CatalogError::Io {
        path: resolved,
        source,
    })
}

fn collect_ids(value: &Value, labels: &mut BTreeSet<PlayerLabel>) {
    match value {
        Value::Object(fields) => {
            if let Some(id) = fields
                .get("i_d")
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
            {
                labels.insert(PlayerLabel(id));
            }
            for value in fields.values() {
                collect_ids(value, labels);
            }
        }
        Value::Array(rows) => rows.iter().for_each(|row| collect_ids(row, labels)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pins_manifest_and_each_file_before_returning_typed_rows() {
        let fixture = BTreeMap::from([
            (
                "data/Level.json",
                json!({"world_level":{"datas": (1..=6).map(|id| json!({
                "i_d": id, "level": id-1, "monster_level": 10
            })).collect::<Vec<_>>()}}),
            ),
            (
                "data/Scene.json",
                json!({"scene":{"datas":[{"i_d":9999,"scene_name":"Fixture"}]}}),
            ),
            (
                "data/PlayerUnlock.json",
                json!({"player_unlock":{"datas":[{"i_d":1234567}]}}),
            ),
        ])
        .into_iter()
        .map(|(name, value)| (name, serde_json::to_vec(&value).unwrap()))
        .collect::<BTreeMap<_, _>>();
        let pins: BTreeMap<_, _> = fixture
            .iter()
            .map(|(name, bytes)| (*name, json!({"bytes":bytes.len(), "sha256":sha256(bytes)})))
            .collect();
        let manifest = serde_json::to_vec(&json!({"format":"overfield-derived-gamedata/v3",
            "profile":"fixture","file_count":pins.len(),"files":pins}))
        .unwrap();
        let pin = sha256(&manifest);
        let catalog =
            Catalog::from_reader(
                &manifest,
                &pin,
                "fixture",
                |name| Ok(fixture[name].to_vec()),
            )
            .unwrap();
        assert_eq!(catalog.world_levels()[5].wire.get(), 5);
        assert_eq!(catalog.scenes()[0].id, SceneId(9999));
        assert_eq!(catalog.player_unlocks()[0].id, 1_234_567);
        assert!(catalog.forbidden_labels().contains(&PlayerLabel(1_234_567)));
        assert!(
            Catalog::from_reader(&manifest, "", "fixture", |_| panic!(
                "read before verifying manifest"
            ))
            .is_err()
        );
        assert!(Catalog::from_reader(&manifest, &pin, "fixture", |_| Ok(vec![0])).is_err());
        assert!(validate_path("data/../escape").is_err());
        assert!(validate_path("data/a:stream").is_err());
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn swirl_noise_textures_decode_to_94x428_rgba() {
        let path = PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        for id in 1..=4_u32 {
            let (w, h, rgba) = catalog.swirl_texture(id).expect("missing swirl texture");
            assert_eq!((w, h), (94, 428));
            assert_eq!(rgba.len(), 94 * 428 * 4);
        }
    }
}
