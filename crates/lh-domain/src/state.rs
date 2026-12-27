use lh_types::WorldLevelDb;
use serde::Deserialize;

use crate::{CLEAR_APPEARANCE_SLOT, DomainError, OutfitVisibility};

#[derive(Clone, Copy, Debug)]
pub enum AppearanceKind {
    Badge,
    StackTag(i32),
    WeaponType(u32),
}

impl Appearance {
    pub fn changes(&self) -> impl Iterator<Item = (AppearanceKind, u32)> {
        [
            (AppearanceKind::Badge, self.badge),
            (AppearanceKind::StackTag(31), self.umbrella_id),
            (AppearanceKind::WeaponType(7), self.insect_net_instance_id),
            (AppearanceKind::WeaponType(5), self.logging_axe_instance_id),
            (AppearanceKind::WeaponType(8), self.water_bottle_instance_id),
            (
                AppearanceKind::WeaponType(6),
                self.mining_hammer_instance_id,
            ),
            (
                AppearanceKind::WeaponType(4),
                self.collection_gloves_instance_id,
            ),
            (AppearanceKind::WeaponType(18), self.fishing_rod_instance_id),
            (AppearanceKind::WeaponType(21), self.vehicle_instance_id),
            (AppearanceKind::WeaponType(22), self.shovel_instance_id),
        ]
        .into_iter()
        .filter(|&(_, id)| id != 0 && id != CLEAR_APPEARANCE_SLOT)
    }

    pub fn has_mutations(&self) -> bool {
        [
            self.badge,
            self.umbrella_id,
            self.insect_net_instance_id,
            self.logging_axe_instance_id,
            self.water_bottle_instance_id,
            self.mining_hammer_instance_id,
            self.collection_gloves_instance_id,
            self.fishing_rod_instance_id,
            self.vehicle_instance_id,
            self.shovel_instance_id,
        ]
        .into_iter()
        .any(|id| id != 0)
    }

    pub fn clear_slot(&mut self, slot: crate::AppearanceSlot) {
        use crate::AppearanceSlot::*;
        match slot {
            Badge => self.badge = 0,
            Umbrella => self.umbrella_id = 0,
            InsectNet => self.insect_net_instance_id = 0,
            LoggingAxe => self.logging_axe_instance_id = 0,
            WaterBottle => self.water_bottle_instance_id = 0,
            MiningHammer => self.mining_hammer_instance_id = 0,
            CollectionGloves => self.collection_gloves_instance_id = 0,
            FishingRod => self.fishing_rod_instance_id = 0,
            Vehicle => self.vehicle_instance_id = 0,
            Shovel => self.shovel_instance_id = 0,
        }
    }

    pub fn apply(&mut self, delta: &Self) {
        let _ = self.apply_delta_or_clear(delta);
    }

    /// Applies delta fields (`0` untouched, `CLEAR_APPEARANCE_SLOT` clears to `0`,
    /// otherwise sets new value) and returns the exact echo (`0` for cleared/untouched).
    pub fn apply_delta_or_clear(&mut self, incoming: &Self) -> Self {
        let mut echo = Self::default();
        let apply_one = |dst: &mut u32, out: &mut u32, val: u32| {
            if val == CLEAR_APPEARANCE_SLOT {
                *dst = 0;
                *out = 0;
            } else if val != 0 {
                *dst = val;
                *out = val;
            }
        };
        apply_one(&mut self.badge, &mut echo.badge, incoming.badge);
        apply_one(
            &mut self.umbrella_id,
            &mut echo.umbrella_id,
            incoming.umbrella_id,
        );
        apply_one(
            &mut self.insect_net_instance_id,
            &mut echo.insect_net_instance_id,
            incoming.insect_net_instance_id,
        );
        apply_one(
            &mut self.logging_axe_instance_id,
            &mut echo.logging_axe_instance_id,
            incoming.logging_axe_instance_id,
        );
        apply_one(
            &mut self.water_bottle_instance_id,
            &mut echo.water_bottle_instance_id,
            incoming.water_bottle_instance_id,
        );
        apply_one(
            &mut self.mining_hammer_instance_id,
            &mut echo.mining_hammer_instance_id,
            incoming.mining_hammer_instance_id,
        );
        apply_one(
            &mut self.collection_gloves_instance_id,
            &mut echo.collection_gloves_instance_id,
            incoming.collection_gloves_instance_id,
        );
        apply_one(
            &mut self.fishing_rod_instance_id,
            &mut echo.fishing_rod_instance_id,
            incoming.fishing_rod_instance_id,
        );
        apply_one(
            &mut self.vehicle_instance_id,
            &mut echo.vehicle_instance_id,
            incoming.vehicle_instance_id,
        );
        apply_one(
            &mut self.shovel_instance_id,
            &mut echo.shovel_instance_id,
            incoming.shovel_instance_id,
        );
        echo
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorldProgress {
    pub current: WorldLevelDb,
    pub unlocked: WorldLevelDb,
}

impl WorldProgress {
    pub fn new(current: WorldLevelDb, unlocked: WorldLevelDb) -> Result<Self, DomainError> {
        if current.get() > unlocked.get() {
            return Err(DomainError::WorldLevelLocked);
        }
        Ok(Self { current, unlocked })
    }

    pub fn change(&mut self, requested: WorldLevelDb) -> Result<WorldLevelDb, DomainError> {
        *self = Self::new(requested, self.unlocked)?;
        Ok(self.current)
    }

    pub fn unlock(
        &mut self,
        requested: WorldLevelDb,
        eligibility_verified: bool,
    ) -> Result<WorldLevelDb, DomainError> {
        if requested.get() > self.unlocked.get() {
            if requested.get() != self.unlocked.get() + 1 {
                return Err(DomainError::WorldLevelStep);
            }
            if !eligibility_verified {
                return Err(DomainError::WorldEligibilityUnverified);
            }
            self.unlocked = requested;
        }
        Ok(self.unlocked)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Outfit {
    pub preset_index: u32,
    #[serde(rename = "hide_flags")]
    pub visibility: OutfitVisibility,
    pub hat: u32,
    pub hat_dye: u32,
    pub hair: u32,
    pub hair_dye: u32,
    pub clothes: u32,
    pub clothes_dye: u32,
    pub ornament: u32,
    pub ornament_dye: u32,
    pub pend_top: u32,
    pub pend_top_dye: u32,
    pub pend_chest: u32,
    pub pend_chest_dye: u32,
    pub pend_pelvis: u32,
    pub pend_pelvis_dye: u32,
    pub pend_up_face: u32,
    pub pend_up_face_dye: u32,
    pub pend_down_face: u32,
    pub pend_down_face_dye: u32,
    pub pend_left_hand: u32,
    pub pend_left_hand_dye: u32,
    pub pend_right_hand: u32,
    pub pend_right_hand_dye: u32,
    pub pend_left_foot: u32,
    pub pend_left_foot_dye: u32,
    pub pend_right_foot: u32,
    pub pend_right_foot_dye: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(default)]
pub struct Appearance {
    pub badge: u32,
    pub umbrella_id: u32,
    pub insect_net_instance_id: u32,
    pub logging_axe_instance_id: u32,
    pub water_bottle_instance_id: u32,
    pub mining_hammer_instance_id: u32,
    pub collection_gloves_instance_id: u32,
    pub fishing_rod_instance_id: u32,
    pub vehicle_instance_id: u32,
    pub shovel_instance_id: u32,
}
