#![forbid(unsafe_code)]

mod uid;

pub use uid::{
    DEV_FIRST, DEV_LAST, OWNER_LABEL, STANDARD_FIRST, STANDARD_LAST, UidAllocationError, UidPolicy,
    UidRandom, UidTier,
};

macro_rules! id {
    ($name:ident, $repr:ty) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(pub $repr);
    };
}

id!(PlayerId, u32);
id!(PlayerLabel, u32);
id!(SceneId, u32);
id!(ChannelId, u32);
id!(CharacterId, u32);
id!(ItemTemplateId, u32);
id!(ItemInstanceId, u32);
id!(FurnitureInstanceId, i64);
id!(MsgId, u32);

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct DurationMs(pub u64);

impl DurationMs {
    pub const fn saturating_add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CombatTick {
    pub clock_id: u64,
    pub millis: u64,
}

impl CombatTick {
    pub fn duration_since(self, start: Self) -> Option<DurationMs> {
        (self.clock_id == start.clock_id)
            .then(|| self.millis.checked_sub(start.millis).map(DurationMs))
            .flatten()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct ChallengeDurationMs(u32);

impl ChallengeDurationMs {
    pub const fn from_wire(milliseconds: u32) -> Self {
        Self(milliseconds)
    }

    pub const fn wire(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorldLevelWire(u8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorldLevelDb(u8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidWorldLevel(pub u32);

impl std::fmt::Display for InvalidWorldLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "world level {} is outside the supported range", self.0)
    }
}

impl std::error::Error for InvalidWorldLevel {}

impl WorldLevelWire {
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl WorldLevelDb {
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<u32> for WorldLevelWire {
    type Error = InvalidWorldLevel;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        u8::try_from(value)
            .ok()
            .filter(|value| *value <= 5)
            .map(Self)
            .ok_or(InvalidWorldLevel(value))
    }
}

impl TryFrom<u32> for WorldLevelDb {
    type Error = InvalidWorldLevel;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        u8::try_from(value)
            .ok()
            .filter(|value| (1..=6).contains(value))
            .map(Self)
            .ok_or(InvalidWorldLevel(value))
    }
}

impl From<WorldLevelWire> for WorldLevelDb {
    fn from(value: WorldLevelWire) -> Self {
        Self(value.0 + 1)
    }
}

impl From<WorldLevelDb> for WorldLevelWire {
    fn from(value: WorldLevelDb) -> Self {
        Self(value.0 - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn world_level_round_trips(wire in 0u32..=5) {
            let level = WorldLevelWire::try_from(wire).unwrap();
            prop_assert_eq!(u32::from(WorldLevelDb::from(level).get()), wire + 1);
            prop_assert_eq!(WorldLevelWire::from(WorldLevelDb::from(level)), level);
        }

        #[test]
        fn world_level_checks_both_ranges(raw in any::<u32>()) {
            prop_assert_eq!(WorldLevelWire::try_from(raw).is_ok(), raw <= 5);
            prop_assert_eq!(WorldLevelDb::try_from(raw).is_ok(), (1..=6).contains(&raw));
        }
    }
}
