//! The reason for the payout, when to charge, and where the assets go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewardSource {
    OutfitDye {
        outfit_id: u32,
    },
    ProgressClaim {
        id: u32,
    },
    FloorDrop {
        drop_index: u32,
    },
    WorldChest {
        box_index: u32,
    },
    DungeonCoin {
        dungeon_id: u32,
        index: u32,
    },
    Gameplay {
        reward_id: u32,
    },
    ItemSweep {
        item_id: u32,
    },
    ShopPurchase {
        shop_id: u32,
        grid_id: u32,
    },
    ActivityTurntable {
        activity_id: u32,
    },
    DungeonEntry {
        dungeon_id: u32,
    },
    DungeonChest {
        dungeon_id: u32,
    },
    TrainingRewardV1 {
        dungeon_id: u32,
    },
    CatalogPool {
        dungeon_id: u32,
        pool_id: u32,
    },
    AbilityLevelUp {
        ability_id: u32,
        level: u32,
    },
    LifeCraft {
        life_type: u32,
        recipe_id: u32,
    },
    LifeSkillStudy {
        life_type: u32,
        skill_id: u32,
        level: u32,
    },
    Fishing {
        pond_id: u32,
        fish_id: u32,
    },
    TreasureDig {
        treasure_id: u32,
        shovel_id: u32,
    },
    RestaurantOperate {
        activity_id: u32,
        op_type: i32,
    },
    RestaurantQuest {
        activity_id: u32,
        quest_id: u32,
    },
    SandbagReward {
        activity_id: u32,
        reward_type: i32,
    },
    BattlePassBuyExp {
        bp_id: u32,
    },
    BattlePassLevelReward {
        bp_id: u32,
        level: u32,
    },
    BlessTreeUnlock {
        def_id: u32,
        tree_id: u32,
    },
    ExploreQuickFinish {
        is_activity: bool,
        explore_id: u32,
    },
    ExploreCollectReward {
        is_activity: bool,
        explore_id: u32,
    },
    IntervalClaim {
        interval_id: u32,
        explore_id: u32,
    },
    PetRelease {
        count: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostTrigger {
    OutfitDye,
    ProgressClaim,
    Entry,
    DungeonSucceed,
    Sweep,
    TurntableDraw,
    ShopPurchase,
    ChestPickup,
    FloorPickup,
    CoinPickup,
    GameplayClaim,
    AbilityLevelUp,
    LifeCraft,
    LifeSkillStudy,
    Fishing,
    TreasureDig,
    RestaurantOperate,
    RestaurantQuest,
    SandbagReward,
    BattlePassBuyExp,
    BattlePassLevelReward,
    BlessTreeUnlock,
    ExploreQuickFinish,
    ExploreCollectReward,
    IntervalClaim,
    PetRelease,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    None,
    Inventory,
    BattleBag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettlementPlan {
    pub source: RewardSource,
    pub trigger: CostTrigger,
    pub delivery: Delivery,
    pub cost: Option<(u32, u32)>,
}
