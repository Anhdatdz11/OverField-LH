use lh_types::PlayerId;

pub const ARCHIVE_KEY_BYTES: usize = 128;
pub const ARCHIVE_VALUE_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScenePose {
    position: Option<[f64; 3]>,
    yaw: Option<f64>,
}

impl ScenePose {
    pub fn new(position: Option<[f64; 3]>, yaw: Option<f64>) -> Option<Self> {
        position
            .into_iter()
            .flatten()
            .chain(yaw)
            .all(f64::is_finite)
            .then_some(Self { position, yaw })
    }

    pub const fn position(self) -> Option<[f64; 3]> {
        self.position
    }
    pub const fn yaw(self) -> Option<f64> {
        self.yaw
    }

    pub fn merge(self, newer: Self) -> Self {
        Self {
            position: newer.position.or(self.position),
            yaw: newer.yaw.or(self.yaw),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GlobalWorldThemeConfig {
    /// Tier-1 Seed/Global theme override toggle. Disabled by default so stale
    /// seasonal events (e.g. Halloween) never leak into Scene 9999 channels.
    pub allow_event_theme_override: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct SceneRoom {
    pub scene_id: u32,
    pub channel_id: u32,
    pub channel_label: u32,
    pub garden_owner: Option<PlayerId>,
}

impl SceneRoom {
    pub fn is_public_home(self) -> bool {
        self.scene_id == crate::GardenChannel::SCENE.0
            && self.garden_owner.is_none()
            && matches!(
                crate::GardenChannel::classify_channel(self.channel_label),
                crate::World9999ChannelBand::Public
            )
    }

    pub fn is_showcase_home(self) -> bool {
        self.scene_id == crate::GardenChannel::SCENE.0
            && self.garden_owner.is_none()
            && matches!(
                crate::GardenChannel::classify_channel(self.channel_label),
                crate::World9999ChannelBand::Garden
            )
    }

    pub fn is_registry_home(self) -> bool {
        self.is_public_home() || self.is_showcase_home()
    }

    pub fn can_save(self, player: PlayerId) -> bool {
        // Both rooms use scene 9999. Public and showcase visits must never
        // overwrite the personal pose or recorder (keyed by player and scene).
        !self.is_registry_home() && self.garden_owner.is_none_or(|owner| owner == player)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SceneSeat {
    pub furniture_id: i64,
    pub seat_id: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum HomeStageTheme {
    Default,
    Halloween,
    Christmas,
    Sakura,
    Hotpot,
    FerrisWheel,
    Cake,
    BandRecruit,
    HalfAnniversary,
    SpringFestival,
    Anniversary,
    ClubRecruit,
}

impl HomeStageTheme {
    pub const ALL: &'static [Self] = &[
        Self::Default,
        Self::Halloween,
        Self::Christmas,
        Self::Sakura,
        Self::Hotpot,
        Self::FerrisWheel,
        Self::Cake,
        Self::BandRecruit,
        Self::HalfAnniversary,
        Self::SpringFestival,
        Self::Anniversary,
        Self::ClubRecruit,
    ];

    pub fn from_asset_path(path: &str) -> Option<Self> {
        if path.contains("万圣节") {
            Some(Self::Halloween)
        } else if path.contains("圣诞节") {
            Some(Self::Christmas)
        } else if path.contains("樱花季") {
            Some(Self::Sakura)
        } else if path.contains("火锅") {
            Some(Self::Hotpot)
        } else if path.contains("摩天轮") {
            Some(Self::FerrisWheel)
        } else if path.contains("蛋糕") {
            Some(Self::Cake)
        } else if path.contains("乐队招募") {
            Some(Self::BandRecruit)
        } else if path.contains("半周年庆") {
            Some(Self::HalfAnniversary)
        } else if path.contains("新年") || path.contains("春节") {
            Some(Self::SpringFestival)
        } else if path.contains("周年庆典") {
            Some(Self::Anniversary)
        } else if path.contains("社团") {
            Some(Self::ClubRecruit)
        } else if path.contains("默认舞台") {
            Some(Self::Default)
        } else {
            None
        }
    }
}

/// ChairController.Index and Seats.Count in the 1.1.12.0 Home scene
/// (`assets_scenes_home_scene.bundle`, MD5 `eed3f283524a651edf1432edb1f7b058`,
/// SHA-256 `f49f84e678f583ff4ea06994ed94cb57f68a3092c2e85adb670ea155c306ebf5`),
/// locking base scene IDs to `1..=83` (`140` seats).
pub fn home_static_seat(id: i64, seat: i32) -> bool {
    let count = match id {
        27
        | 29
        | 32..=34
        | 36
        | 39
        | 43
        | 44
        | 46
        | 47
        | 50
        | 54..=56
        | 58
        | 60
        | 62..=65
        | 68
        | 69
        | 74
        | 76..=78
        | 81 => 3,
        51 => 2,
        1..=83 => 1,
        _ => 0,
    };
    (0..count).contains(&seat)
}

/// Seat count for each `HomeStage` theme extracted from the 12 shipped `HomeStage` bundles.
pub const fn home_stage_seat_count(theme: HomeStageTheme, id: i64) -> Option<i32> {
    match theme {
        HomeStageTheme::Halloween => match id {
            10_015 | 10_018 => Some(1),
            10_016 | 10_017 => Some(3),
            _ => None,
        },
        HomeStageTheme::Christmas => match id {
            30_001 | 30_004 | 130_001 => Some(2),
            30_002 | 30_003 | 130_002 | 130_003 | 130_004 => Some(1),
            _ => None,
        },
        HomeStageTheme::FerrisWheel => {
            if id >= 10_084 && id <= 10_230 {
                if (id - 10_084) % 21 < 15 {
                    Some(4)
                } else {
                    Some(1)
                }
            } else {
                None
            }
        }
        HomeStageTheme::Hotpot => match id {
            10_075..=10_078 => Some(1),
            _ => None,
        },
        HomeStageTheme::Cake => match id {
            10_084..=10_089 => Some(1),
            _ => None,
        },
        HomeStageTheme::BandRecruit => match id {
            210_001..=210_003 => Some(1),
            _ => None,
        },
        HomeStageTheme::HalfAnniversary => match id {
            220_001..=220_005 => Some(1),
            _ => None,
        },
        HomeStageTheme::SpringFestival => match id {
            230_001..=230_008 => Some(1),
            _ => None,
        },
        HomeStageTheme::Anniversary => match id {
            240_001..=240_015 => Some(1),
            _ => None,
        },
        HomeStageTheme::ClubRecruit => match id {
            20_025 => Some(1),
            _ => None,
        },
        HomeStageTheme::Default | HomeStageTheme::Sakura => None,
    }
}

pub fn is_valid_home_stage_seat_for_theme(theme: HomeStageTheme, id: i64, seat: i32) -> bool {
    home_stage_seat_count(theme, id).is_some_and(|count| (0..count).contains(&seat))
}

/// Validates a `HomeStage` static chair ID and seat index against the currently active
/// calendar theme (`active_theme = Some(...)`), or across the full union of all `HomeStage`
/// bundles when no calendar theme is provided.
pub fn home_stage_static_seat_for_theme(
    active_theme: Option<HomeStageTheme>,
    id: i64,
    seat: i32,
) -> bool {
    if let Some(theme) = active_theme {
        return is_valid_home_stage_seat_for_theme(theme, id, seat);
    }
    HomeStageTheme::ALL
        .iter()
        .any(|&theme| is_valid_home_stage_seat_for_theme(theme, id, seat))
}

/// Dynamic `HomeStage` chairs (such as Christmas sofas `30001..=30004`, Ferris wheel cabins
/// `10084..=10230`, Halloween seats `10015..=10018`, etc.) present on `Scene 9999`.
pub fn home_stage_static_seat(id: i64, seat: i32) -> bool {
    home_stage_static_seat_for_theme(None, id, seat)
}

/// Sub-chair seat mapping for multi-`ChairRoot` `HomeItem` prefabs extracted from bundles.
pub const fn home_item_subchair_seat_count(item_id: u32, chair_id: i64) -> Option<i32> {
    match item_id {
        5_043_910 => match chair_id {
            20_009..=20_011 => Some(2),
            _ => None,
        },
        5_044_306 => match chair_id {
            2 => Some(2),
            _ => None,
        },
        5_044_307 => match chair_id {
            2 => Some(3),
            _ => None,
        },
        _ => None,
    }
}

pub fn home_item_max_seats(item_id: u32) -> i32 {
    match item_id {
        5_043_910 | 5_044_306 => 2,
        5_044_307 => 3,
        _ => 16,
    }
}

pub fn is_valid_home_static_seat(id: i64, seat: i32) -> bool {
    home_static_seat(id, seat) || home_stage_static_seat(id, seat)
}

#[test]
fn home_bundle_has_83_positive_chairs_and_140_seats() {
    let counts: Vec<_> = (1..=83)
        .map(|id| (0..16).filter(|&seat| home_static_seat(id, seat)).count())
        .collect();
    assert_eq!(counts.iter().sum::<usize>(), 140);
    assert_eq!(counts.iter().filter(|&&n| n == 3).count(), 28);
    assert_eq!(counts.iter().filter(|&&n| n == 2).count(), 1);
    assert!(!home_static_seat(84, 0));
    assert!(!home_static_seat(87, 0));
    assert!(!home_static_seat(1, -1));
}
