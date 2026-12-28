#![forbid(unsafe_code)]

pub mod ability;
pub mod character;
pub mod combat;
pub mod companions;
pub mod economy;
pub mod exploration;
pub mod fashion;
pub mod food;
pub mod gacha;
pub mod garden_activity;
pub mod life;
pub mod potion;
pub mod progress_fact;
pub mod progression;
pub mod scene;
pub mod settlement;
pub mod world_clock;

pub use fashion::{AppearanceSlot, CLEAR_APPEARANCE_SLOT, DyeColor};
mod state;
pub use state::{Appearance, AppearanceKind, Outfit, WorldProgress};
mod profile_fields;
pub use profile_fields::{Birthday, HideFlags, PlayerTags, is_birthday, is_unlock_config_id};

use lh_types::{
    FurnitureInstanceId, ItemTemplateId, PlayerId, PlayerLabel, SceneId, UidAllocationError,
    UidPolicy, UidTier, WorldLevelWire,
};

#[derive(Clone, Debug)]
pub struct Profile {
    id: PlayerId,
    label: PlayerLabel,
    tier: UidTier,
    name: String,
    pub world_level: WorldLevelWire,
    pub scene: SceneId,
}

impl Profile {
    pub fn new(
        id: PlayerId,
        label: PlayerLabel,
        tier: UidTier,
        name: String,
        world_level: WorldLevelWire,
        scene: SceneId,
    ) -> Result<Self, UidAllocationError> {
        UidPolicy::validate(tier, &name, label)?;
        Ok(Self {
            id,
            label,
            tier,
            name,
            world_level,
            scene,
        })
    }

    pub const fn id(&self) -> PlayerId {
        self.id
    }
    pub const fn label(&self) -> PlayerLabel {
        self.label
    }
    pub const fn tier(&self) -> UidTier {
        self.tier
    }
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn garden_channel(&self) -> GardenChannel {
        GardenChannel { owner: self.label }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum World9999ChannelBand {
    Public,
    Reserved,
    Garden,
    Invalid,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GardenChannel {
    owner: PlayerLabel,
}

impl GardenChannel {
    pub const SCENE: SceneId = SceneId(9999);
    pub const PUBLIC_MIN: u32 = 1;
    pub const PUBLIC_MAX: u32 = 99_999;
    pub const RESERVED_MIN: u32 = 100_000;
    pub const RESERVED_MAX: u32 = 999_999;
    pub const GARDEN_MIN: u32 = 1_000_001;
    pub const GARDEN_MAX: u32 = i32::MAX as u32;

    pub const fn classify_channel(channel_label: u32) -> World9999ChannelBand {
        match channel_label {
            Self::PUBLIC_MIN..=Self::PUBLIC_MAX => World9999ChannelBand::Public,
            Self::RESERVED_MIN..=Self::RESERVED_MAX => World9999ChannelBand::Reserved,
            Self::GARDEN_MIN..=Self::GARDEN_MAX => World9999ChannelBand::Garden,
            _ => World9999ChannelBand::Invalid,
        }
    }

    pub const fn owner(self) -> PlayerLabel {
        self.owner
    }

    pub fn new(owner: PlayerLabel) -> Result<Self, DomainError> {
        if (Self::GARDEN_MIN..=Self::GARDEN_MAX).contains(&owner.0) {
            Ok(Self { owner })
        } else {
            Err(DomainError::InvalidGardenOwner)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct OutfitVisibility {
    pub hide_orn: bool,
    pub hide_braid: bool,
}

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum DomainError {
    #[error("sign length exceeds the local M0 policy")]
    SignLength,
    #[error("invalid furniture placement")]
    Placement,
    #[error("world level is outside the supported range or is still locked")]
    WorldLevelLocked,
    #[error("the next world level must be unlocked in order")]
    WorldLevelStep,
    #[error("the world level eligibility requirements cannot be verified")]
    WorldEligibilityUnverified,
    #[error("birthday must be a valid YYYY-MM-DD date")]
    InvalidBirthday,
    #[error("the display nickname is empty")]
    EmptyNickname,
    #[error("unknown visibility flag")]
    InvalidHideFlag,
    #[error("invalid Garden owner label")]
    InvalidGardenOwner,
    #[error("the appearance selection is not owned or is ineligible for this slot")]
    AppearanceIneligible,
    #[error("insufficient items or currency")]
    InsufficientItems,
    #[error("limit reached")]
    LimitReached,
    #[error("temp pack is full")]
    TempPackFull,
    #[error("reward or action already claimed")]
    AlreadyClaimed,
    #[error("requirements are not satisfied")]
    NotEligible,
    #[error("invalid domain input")]
    InvalidInput,
    #[error("equipment item is locked")]
    EquipLocked,
    #[error("equipment item is currently equipped")]
    EquipInUse,
    #[error("maximum level or star rank reached")]
    MaxLevelReached,
    #[error("duplicate item identifier")]
    DuplicateItem,
    #[error("required catalog entry is missing")]
    MissingConfig,
    #[error("character was not found")]
    CharacterNotFound,
}

pub struct Sign(String);

impl Sign {
    pub fn new(value: String) -> Result<Self, DomainError> {
        if value.chars().count() > 160 {
            return Err(DomainError::SignLength);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    id: FurnitureInstanceId,
    item: ItemTemplateId,
    position: [f64; 3],
    rotation: [f64; 3],
    layer: u32,
}

impl Placement {
    pub fn new(
        id: FurnitureInstanceId,
        item: ItemTemplateId,
        position: [f64; 3],
        rotation: [f64; 3],
        layer: u32,
    ) -> Result<Self, DomainError> {
        if id.0 <= 0
            || item.0 == 0
            || position
                .into_iter()
                .chain(rotation)
                .any(|value| !value.is_finite())
        {
            return Err(DomainError::Placement);
        }
        Ok(Self {
            id,
            item,
            position,
            rotation,
            layer,
        })
    }

    pub const fn id(self) -> FurnitureInstanceId {
        self.id
    }
    pub const fn item(self) -> ItemTemplateId {
        self.item
    }
    pub const fn position(self) -> [f64; 3] {
        self.position
    }
    pub const fn rotation(self) -> [f64; 3] {
        self.rotation
    }
    pub const fn layer(self) -> u32 {
        self.layer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn world_level_changes_use_display_values_and_require_unlock() {
        let mut progress =
            WorldProgress::new(1.try_into().unwrap(), 3.try_into().unwrap()).unwrap();
        assert_eq!(progress.change(3.try_into().unwrap()).unwrap().get(), 3);
        assert_eq!(
            progress.change(4.try_into().unwrap()),
            Err(DomainError::WorldLevelLocked)
        );
        assert_eq!(
            progress.unlock(6.try_into().unwrap(), true),
            Err(DomainError::WorldLevelStep)
        );
        assert_eq!(
            progress.unlock(4.try_into().unwrap(), false),
            Err(DomainError::WorldEligibilityUnverified)
        );
        assert_eq!(progress.unlocked.get(), 3);
        for level in 4..=6 {
            assert_eq!(
                progress
                    .unlock(level.try_into().unwrap(), true)
                    .unwrap()
                    .get(),
                level as u8
            );
        }
        assert_eq!(
            WorldLevelWire::from(progress.change(6.try_into().unwrap()).unwrap()).get(),
            5
        );
    }

    proptest! {
        #[test]
        fn nonfinite_coordinates_are_rejected(coordinate in any::<f64>()) {
            let placed = Placement::new(FurnitureInstanceId(1), ItemTemplateId(1),
                [coordinate, 0.0, 0.0], [0.0; 3], 0);
            prop_assert_eq!(placed.is_ok(), coordinate.is_finite());
        }
    }

    #[test]
    fn appearance_delta_preserves_zeros_and_clears_sentinel() {
        let mut cur = Appearance {
            badge: 11,
            umbrella_id: 4051,
            shovel_instance_id: 900,
            ..Default::default()
        };
        let echo = cur.apply_delta_or_clear(&Appearance {
            umbrella_id: CLEAR_APPEARANCE_SLOT,
            badge: 12,
            ..Default::default()
        });
        assert_eq!(cur.badge, 12);
        assert_eq!(cur.umbrella_id, 0);
        assert_eq!(cur.shovel_instance_id, 900);
        assert_eq!(echo.badge, 12);
        assert_eq!(echo.umbrella_id, 0);
        assert_eq!(echo.shovel_instance_id, 0);
    }

    #[test]
    fn world9999_channel_bands_and_garden_owner_boundaries() {
        assert_eq!(
            GardenChannel::classify_channel(0),
            World9999ChannelBand::Invalid
        );
        assert_eq!(
            GardenChannel::classify_channel(1),
            World9999ChannelBand::Public
        );
        assert_eq!(
            GardenChannel::classify_channel(99_999),
            World9999ChannelBand::Public
        );
        assert_eq!(
            GardenChannel::classify_channel(100_000),
            World9999ChannelBand::Reserved
        );
        assert_eq!(
            GardenChannel::classify_channel(999_999),
            World9999ChannelBand::Reserved
        );
        assert_eq!(
            GardenChannel::classify_channel(1_000_000),
            World9999ChannelBand::Invalid
        );
        assert_eq!(
            GardenChannel::classify_channel(1_000_001),
            World9999ChannelBand::Garden
        );
        assert_eq!(
            GardenChannel::classify_channel(8_150_155),
            World9999ChannelBand::Garden
        );
        assert_eq!(
            GardenChannel::classify_channel(i32::MAX as u32),
            World9999ChannelBand::Garden
        );
        assert_eq!(
            GardenChannel::classify_channel((i32::MAX as u32) + 1),
            World9999ChannelBand::Invalid
        );

        assert!(GardenChannel::new(PlayerLabel(1_000_000)).is_err());
        assert!(GardenChannel::new(PlayerLabel(99_999)).is_err());
        assert!(GardenChannel::new(PlayerLabel(1_000_001)).is_ok());
        assert!(GardenChannel::new(PlayerLabel(8_150_155)).is_ok());
        assert!(GardenChannel::new(PlayerLabel(i32::MAX as u32)).is_ok());
    }
}
