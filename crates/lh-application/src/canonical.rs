//! Sanitized inputs described by the Schema v3 mapping. This module performs no I/O.
use crate::{
    ProvisionPlayer, ServiceError, allocate_profile, finish,
    handlers::{
        character_and_equipment::CharacterEquipmentRepository, progression::ProgressionRepository,
    },
    ports::{Repository, StoreError, UidRandom, UnitOfWork},
    state::{Character, Equipment, Garden, Gear, RetainedSections, Stackable, Team},
};
use lh_domain::{
    Appearance, Birthday, GardenChannel, HideFlags, Outfit, Placement, PlayerTags, Profile, Sign,
    is_unlock_config_id,
};
use lh_types::{
    FurnitureInstanceId, ItemTemplateId, OWNER_LABEL, PlayerId, UidTier, WorldLevelDb,
    WorldLevelWire,
};
use serde::Deserialize;
use serde_json::Value;
use std::future::Future;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("invalid canonical JSON")]
    Json(#[from] serde_json::Error),
    #[error("canonical input violates the Schema v3 contract for {0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Deserialize)]
struct Observed<T> {
    value: T,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PublicLabel {
    Text(String),
    Number(u32),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SourceBirthday {
    Text(String),
    Observation { value: Option<String> },
}

#[derive(Deserialize)]
struct CanonicalProfile {
    player_id: Observed<u32>,
    player_label: Observed<PublicLabel>,
    player_name: Observed<String>,
    world_level: Observed<u32>,
    birthday_redacted: bool,
    birthday: Option<SourceBirthday>,
    is_hide_birthday: Option<Observed<bool>>,
    hide_value: Option<Observed<u32>>,
    tags: Option<Observed<u32>>,
    #[serde(default)]
    unlock_function_ids: Vec<u32>,
    #[serde(default)]
    level: Option<Observed<u32>>,
    #[serde(default)]
    exp: Option<Observed<u32>>,
    #[serde(default)]
    sex: Option<Observed<u8>>,
    #[serde(default)]
    sign: Option<Observed<String>>,
    #[serde(default)]
    head_id: Option<Observed<u32>>,
    #[serde(default)]
    phone_background_id: Option<Observed<u32>>,
    #[serde(default)]
    phone_case_id: Option<Observed<u32>>,
}

#[derive(Deserialize)]
struct Characters {
    roster: Vec<Character>,
}

#[derive(Deserialize)]
struct OutfitRow {
    character_id: u32,
    #[serde(flatten)]
    outfit: Outfit,
}

#[derive(Deserialize)]
struct AppearanceRow {
    character_id: u32,
    #[serde(flatten)]
    appearance: Appearance,
}

#[derive(Deserialize)]
struct EquipmentRow {
    character_id: u32,
    #[serde(flatten)]
    preset: Equipment,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Outfits {
    character_presets: Vec<OutfitRow>,
    character_appearances: Vec<AppearanceRow>,
    owned_fashion_ids: Vec<u32>,
    unlocked_head_ids: Vec<u32>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct EquipmentSection {
    character_equipment_presets: Vec<EquipmentRow>,
    instanced_gear: Vec<Gear>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Inventory {
    currencies: Vec<Stackable>,
    stackable_items: Vec<Stackable>,
}

#[derive(Deserialize)]
pub struct Ability {
    pub node_id: u32,
    pub level: u32,
}

#[derive(Deserialize)]
pub struct Blessing {
    pub def_id: u32,
    pub level: u32,
    pub unlocked: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Teams {
    teams: Vec<Team>,
    ability_nodes: Vec<Ability>,
    bless_nodes: Vec<Blessing>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pets {
    owned_pets: Vec<Value>,
    active_pet_instance_id: Option<u32>,
}

#[derive(Deserialize)]
struct PlacementRow {
    furniture_instance_id: i64,
    furniture_item_id: u32,
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    rot_x: f64,
    rot_y: f64,
    rot_z: f64,
    layer_num: u32,
}

#[derive(Deserialize)]
struct GardenSection {
    owner_scope: String,
    garden_name: String,
    #[serde(default)]
    is_open: bool,
    like_num: i64,
    access_num: i64,
    furniture_num: u32,
    furniture_limit_num: u32,
    #[serde(default)]
    password_hash: String,
    #[serde(default)]
    password_expire_time: i64,
    placed_furniture: Vec<PlacementRow>,
}

#[derive(Deserialize)]
struct Source {
    schema_version: String,
    profile: CanonicalProfile,
    characters: Characters,
    appearances_and_outfits: Outfits,
    equipment_and_loadouts: EquipmentSection,
    inventory_and_currencies: Inventory,
    garden: GardenSection,
    #[serde(default)]
    teams_and_abilities: Teams,
    #[serde(default)]
    pets: Pets,
    quests_and_story: Option<Value>,
    achievements_and_collections: Option<Value>,
    exploration: Option<Value>,
    manual_and_life_skills: Option<Value>,
    gacha_history: Option<Value>,
    mails_and_modes: Option<Value>,
    #[serde(default)]
    boot_projections: std::collections::BTreeMap<String, Value>,
}

pub struct CanonicalImport {
    pub profile: Profile,
    pub level: u32,
    pub exp: u32,
    pub sex: u8,
    pub sign: Sign,
    pub head_id: u32,
    pub phone_background_id: u32,
    pub phone_case_id: u32,
    pub birthday: String,
    pub is_hide_birthday: bool,
    pub hide_value: HideFlags,
    pub tags: PlayerTags,
    pub characters: Vec<Character>,
    pub stackables: Vec<Stackable>,
    pub gear: Vec<Gear>,
    pub unlock_function_ids: Vec<u32>,
    pub owned_fashion_ids: Vec<u32>,
    pub unlocked_head_ids: Vec<u32>,
    pub teams: Vec<Team>,
    pub ability_nodes: Vec<Ability>,
    pub bless_nodes: Vec<Blessing>,
    pub garden: Garden,
    pub garden_password_hash: String,
    pub retained: RetainedSections,
}

impl CanonicalImport {
    pub fn parse(bytes: &[u8]) -> Result<Self, ImportError> {
        let source: Source = serde_json::from_value(crate::json_strict::parse(bytes)?)?;
        if source.schema_version != "overfield-personal-state/v1" {
            return Err(ImportError::Invalid("schema_version"));
        }
        let p = source.profile;
        let label = match p.player_label.value {
            PublicLabel::Text(raw) => raw
                .parse()
                .map_err(|_| ImportError::Invalid("profile.player_label"))?,
            PublicLabel::Number(raw) => raw,
        };
        if label != OWNER_LABEL.0 || p.player_id.value == 0 {
            return Err(ImportError::Invalid("profile identity"));
        }
        let world = WorldLevelWire::from(
            WorldLevelDb::try_from(p.world_level.value)
                .map_err(|_| ImportError::Invalid("profile.world_level"))?,
        );
        let profile = Profile::new(
            PlayerId(p.player_id.value),
            OWNER_LABEL,
            UidTier::Owner,
            p.player_name.value,
            world,
            GardenChannel::SCENE,
        )
        .map_err(|_| ImportError::Invalid("profile identity"))?;
        let birthday = if p.birthday_redacted {
            String::new()
        } else {
            let value = match p.birthday {
                Some(
                    SourceBirthday::Text(value)
                    | SourceBirthday::Observation { value: Some(value) },
                ) => value,
                Some(SourceBirthday::Observation { value: None }) | None => String::new(),
            };
            Birthday::from_source(value).map_err(|_| ImportError::Invalid("profile.birthday"))?
        };
        if !source.pets.owned_pets.is_empty() || source.pets.active_pet_instance_id.is_some() {
            return Err(ImportError::Invalid("pets"));
        }
        let sign = Sign::new(observed_or(p.sign, String::new()))
            .map_err(|_| ImportError::Invalid("profile.sign"))?;
        let mut characters = std::collections::BTreeMap::new();
        for character in source.characters.roster {
            if characters
                .insert(character.character_id, character)
                .is_some()
            {
                return Err(ImportError::Invalid("characters.roster"));
            }
        }
        for row in source.appearances_and_outfits.character_presets {
            characters
                .get_mut(&row.character_id)
                .ok_or(ImportError::Invalid("character_presets.character_id"))?
                .outfits
                .push(row.outfit);
        }
        for row in source.appearances_and_outfits.character_appearances {
            let character = characters
                .get_mut(&row.character_id)
                .ok_or(ImportError::Invalid("character_appearances.character_id"))?;
            if character.appearance.replace(row.appearance).is_some() {
                return Err(ImportError::Invalid("duplicate character appearance"));
            }
        }
        for row in source.equipment_and_loadouts.character_equipment_presets {
            characters
                .get_mut(&row.character_id)
                .ok_or(ImportError::Invalid(
                    "character_equipment_presets.character_id",
                ))?
                .equipment
                .push(row.preset);
        }
        let garden = source.garden;
        if garden.owner_scope != "operator_own_garden_only" {
            return Err(ImportError::Invalid("garden.owner_scope"));
        }
        let furniture = garden
            .placed_furniture
            .into_iter()
            .map(|row| {
                Placement::new(
                    FurnitureInstanceId(row.furniture_instance_id),
                    ItemTemplateId(row.furniture_item_id),
                    [row.pos_x, row.pos_y, row.pos_z],
                    [row.rot_x, row.rot_y, row.rot_z],
                    row.layer_num,
                )
                .map_err(|_| ImportError::Invalid("garden.placed_furniture"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut stackables: Vec<Stackable> = source
            .inventory_and_currencies
            .currencies
            .into_iter()
            .chain(source.inventory_and_currencies.stackable_items)
            .collect();
        // The game reports the total owned, but bag rows here exclude placed furniture.
        for piece in &furniture {
            if let Some(row) = stackables
                .iter_mut()
                .find(|row| row.item_id == piece.item().0 && row.count > 0)
            {
                row.count -= 1;
            }
        }
        let mut retained: RetainedSections = [
            ("quests_and_story", source.quests_and_story),
            (
                "achievements_and_collections",
                source.achievements_and_collections,
            ),
            ("exploration", source.exploration),
            ("manual_and_life_skills", source.manual_and_life_skills),
            ("gacha_history", source.gacha_history),
            ("mails_and_modes", source.mails_and_modes),
        ]
        .into_iter()
        .filter_map(|(section, value)| value.map(|value| (section, value)))
        .collect();
        for (key, body) in source.boot_projections {
            let section = crate::boot::projection_section(&key)
                .or_else(|| {
                    (key == "full_play_v1.scene_chairs").then_some("full_play_v1.scene_chairs")
                })
                .ok_or(ImportError::Invalid("boot_projections section key/version"))?;
            retained.insert(section, body);
        }
        Ok(Self {
            profile,
            sign,
            level: observed_or(p.level, 1),
            exp: observed_or(p.exp, 0),
            sex: observed_or(p.sex, 0),
            head_id: observed_or(p.head_id, 0),
            phone_background_id: observed_or(p.phone_background_id, 0),
            phone_case_id: observed_or(p.phone_case_id, 0),
            birthday,
            is_hide_birthday: !p.birthday_redacted && observed_or(p.is_hide_birthday, false),
            hide_value: HideFlags::from_bits(observed_or(p.hide_value, 0)),
            tags: PlayerTags::from_bits(observed_or(p.tags, 0)),
            characters: characters.into_values().collect(),
            gear: source.equipment_and_loadouts.instanced_gear,
            stackables,
            unlock_function_ids: p
                .unlock_function_ids
                .into_iter()
                .filter(|&id| is_unlock_config_id(id))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect(),
            owned_fashion_ids: source.appearances_and_outfits.owned_fashion_ids,
            unlocked_head_ids: source.appearances_and_outfits.unlocked_head_ids,
            teams: source.teams_and_abilities.teams,
            ability_nodes: source.teams_and_abilities.ability_nodes,
            bless_nodes: source.teams_and_abilities.bless_nodes,
            garden: Garden {
                name: garden.garden_name,
                is_open: garden.is_open,
                like_num: garden.like_num,
                access_num: garden.access_num,
                furniture_num: garden.furniture_num,
                furniture_limit_num: garden.furniture_limit_num,
                password_expire_time: garden.password_expire_time,
                furniture,
            },
            garden_password_hash: garden.password_hash,
            retained,
        })
    }
}

fn observed_or<T>(value: Option<Observed<T>>, default: T) -> T {
    value.map_or(default, |observed| observed.value)
}

pub trait ImportRepository: Repository {
    fn import_metadata(
        &mut self,
        manifest: &str,
        fingerprint: &str,
        utc: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn insert_canonical(
        &mut self,
        data: &CanonicalImport,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn create_garden(
        &mut self,
        player: PlayerId,
        name: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn insert_retained(
        &mut self,
        player: PlayerId,
        rows: &RetainedSections,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn verify_import(
        &mut self,
        data: &CanonicalImport,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

pub async fn import_canonical<S: UnitOfWork>(
    store: &S,
    data: &CanonicalImport,
    manifest: &str,
    fingerprint: &str,
    utc: &str,
) -> Result<(), ImportError>
where
    for<'a> S::Transaction<'a>: ImportRepository,
{
    let mut tx = store.begin().await?;
    let result = async {
        tx.import_metadata(manifest, fingerprint, utc).await?;
        let sdk_uid = format!("canonical-{}", data.profile.id().0);
        if !tx.insert_profile(&data.profile, 0, &sdk_uid, utc).await? {
            return Err(StoreError::AlreadyImported);
        }
        tx.insert_canonical(data).await?;
        tx.verify_import(data).await
    }
    .await;
    match result {
        Ok(()) => tx.commit().await?,
        Err(error) => {
            tx.rollback().await?;
            return Err(error.into());
        }
    }
    Ok(())
}

pub async fn seed_profile<S: UnitOfWork>(
    store: &S,
    catalog: &lh_catalog::Catalog,
    rng: &mut (impl UidRandom + Send),
    request: ProvisionPlayer,
) -> Result<Profile, ServiceError>
where
    for<'a> S::Transaction<'a>:
        ImportRepository + CharacterEquipmentRepository + ProgressionRepository,
{
    if request.player.0 == 0 || request.name.trim().is_empty() {
        return Err(lh_domain::DomainError::InvalidInput.into());
    }
    let spec = crate::onboarding::StarterCharacterSpec::resolve(catalog)?;
    let mut tx = store.begin().await?;
    let result = async {
        let profile = allocate_profile(&mut tx, catalog, rng, &request).await?;
        let player = profile.id();
        tx.create_garden(player, profile.name()).await?;
        spec.grant_to_player(&mut tx, catalog, player).await?;
        crate::starter::seed_access(&mut tx, catalog, player, &[spec.hair, spec.clothes]).await?;
        tx.insert_retained(player, &crate::boot::fresh_coverage(catalog, player))
            .await?;
        Ok(profile)
    }
    .await;
    finish(tx, result).await
}
