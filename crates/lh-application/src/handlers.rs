//! Independently owned Full-Play handler modules.
pub mod ability_systems;
pub mod account_and_social;
pub mod character_and_equipment;
pub mod combat_and_dungeon;
pub mod companions_and_dispatch;
pub mod economy_and_inventory;
pub mod events_and_activities;
pub mod exploration;
pub mod fashion_and_appearance;
pub mod gacha;
pub mod garden_and_housing;
pub(crate) mod generic_game;
pub mod item_ops;
pub mod life_and_crafting;
pub mod progression;
pub mod wish_list;
pub mod world_and_scene;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Subsystem {
    WorldAndScene,
    CombatAndDungeon,
    CharacterAndEquipment,
    EconomyAndInventory,
    Gacha,
    FashionAndAppearance,
    Exploration,
    Progression,
    AbilitySystems,
    LifeAndCrafting,
    GardenAndHousing,
    EventsAndActivities,
    CompanionsAndDispatch,
    AccountAndSocial,
}

impl Subsystem {
    pub const ALL: [Self; 14] = [
        Self::WorldAndScene,
        Self::CombatAndDungeon,
        Self::CharacterAndEquipment,
        Self::EconomyAndInventory,
        Self::Gacha,
        Self::FashionAndAppearance,
        Self::Exploration,
        Self::Progression,
        Self::AbilitySystems,
        Self::LifeAndCrafting,
        Self::GardenAndHousing,
        Self::EventsAndActivities,
        Self::CompanionsAndDispatch,
        Self::AccountAndSocial,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::WorldAndScene => "01_world_and_scene",
            Self::CombatAndDungeon => "02_combat_and_dungeon",
            Self::CharacterAndEquipment => "03_character_and_equipment",
            Self::EconomyAndInventory => "04_economy_and_inventory",
            Self::Gacha => "05_gacha",
            Self::FashionAndAppearance => "06_fashion_and_appearance",
            Self::Exploration => "07_exploration",
            Self::Progression => "08_progression",
            Self::AbilitySystems => "09_ability_systems",
            Self::LifeAndCrafting => "10_life_and_crafting",
            Self::GardenAndHousing => "11_garden_and_housing",
            Self::EventsAndActivities => "12_events_and_activities",
            Self::CompanionsAndDispatch => "13_companions_and_dispatch",
            Self::AccountAndSocial => "14_account_and_social",
        }
    }
}
