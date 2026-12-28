//! Completed business facts. Producers use the receipt key for same-action identity.
use lh_types::{ChallengeDurationMs, DurationMs, PlayerId};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgressFact {
    pub player: PlayerId,
    pub action: String,
    pub event: ProgressEvent,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProgressEvent {
    GachaDrawn {
        banner_id: u32,
        quantity: u32,
    },
    ChestCollected {
        count: u32,
    },
    Gathered {
        scene_id: u32,
        tool: u32,
        items: Vec<(u32, u32)>,
    },
    FishCaught {
        item_id: u32,
        quantity: u32,
    },
    MonsterKilled {
        scene_id: u32,
        dungeon_id: Option<u32>,
        monster_id: u32,
    },
    ItemSpent {
        item_id: u32,
        quantity: u32,
    },
    ActionPerformed {
        action_id: u32,
        emotion: bool,
    },
    GardenLiked,
    MechanismUsed {
        mechanism_id: u32,
    },
    QuestTalked {
        npc_id: u32,
        dialog_id: u32,
    },
    SceneEntered {
        scene_id: u32,
    },
    AreaUnlocked {
        scene_id: u32,
        area_id: u32,
    },
    ItemReceived {
        item_id: u32,
        quantity: u32,
    },
    SideQuestClaimed {
        quest_id: u32,
        scene_id: u32,
    },
    DungeonChestOpened {
        dungeon_id: u32,
        reward_type: u32,
    },
    MissionFinished {
        scene_id: u32,
        battle_id: u32,
        mission_type: i32,
    },
    EncounterWon {
        scene_id: u32,
        encounter_id: u32,
    },
    RiddleFinished {
        scene_id: u32,
        riddle_id: u32,
        won: bool,
        first_win: bool,
    },
    ChallengeFinished {
        scene_id: u32,
        challenge_id: u32,
        duration: ChallengeDurationMs,
        stars: u32,
        first_clear: bool,
    },
    DungeonCleared {
        dungeon_id: u32,
        abyss_season_id: Option<u32>,
        run_id: String,
        duration: DurationMs,
        stars: u32,
    },
    DungeonCoinCollected {
        dungeon_id: u32,
    },
    AbilityPromoted {
        ability_id: u32,
        level: u32,
    },
    ItemCrafted {
        profession: u32,
        recipe_id: u32,
        item_id: u32,
        quantity: u32,
    },
    QuestClaimed {
        quest_id: u32,
    },
    PlayerLevelReached {
        level: u32,
    },
    ExplorePointRecorded {
        scene_id: u32,
        point_key: String,
    },
    Talked {
        id: u32,
    },
    SceneChestOpened {
        scene_id: u32,
        count: u32,
    },
    FloorDropPickedUp {
        count: u32,
    },
    EquipDisassembled {
        weapon_count: u32,
        armor_count: u32,
    },
    FoodEaten {
        item_id: u32,
        quantity: u32,
    },
    InteractItemUsed {
        item_id: u32,
        quantity: u32,
    },
    OutfitWorn,
    FurniturePlaced,
    FriendAdded,
    CollectiblePickedUp {
        scene_id: u32,
        item_id: u32,
        collection_type: u32,
    },
    AreaLeveledUp {
        area_id: u32,
        level: u32,
    },
    /// Level, star or level cap changed.
    CharacterGrowthUpdated {
        character_id: u32,
    },
    /// One won fight, with the characters that took part. The captain comes first.
    FightWon {
        team: Vec<u32>,
    },
    CharacterBroke,
    /// A character fell in a fight.
    CharacterDied,
    CookingFailed,
    SkillUpgraded {
        ultimate: bool,
    },
    LifeSkillUpgraded,
    TeamSaved {
        members: u32,
        captain_changed: bool,
    },
    /// Pieces that were not worn before.
    GearWorn {
        weapon: bool,
        armors: u32,
        posters: u32,
    },
    GearStrengthened {
        armor: bool,
    },
    PosterStarRaised,
    PosterRewardClaimed,
    StarSymbolUnlocked,
    CaptainLookChanged,
    UmbrellaChanged,
    OutfitDyed,
    VitalityRefilled,
    EnergyRefilled,
    ShopPurchased {
        currency_id: u32,
    },
    ChannelSwitched,
}

/// `EAchieveCondition` that counts how much of an item was spent: `UseVitality` (80), `UseEnergy`
/// (81) and `UseGoldNum` (85) of client 1.1.12.
pub const fn spending_condition(item_id: u32) -> Option<u32> {
    match item_id {
        10 => Some(80),
        11 => Some(81),
        101 => Some(85),
        _ => None,
    }
}
