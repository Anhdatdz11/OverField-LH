use crate::fixture::OK;
use lh_application::handlers::garden_and_housing::furniture_details;
use lh_catalog::Catalog;
use lh_domain::{GardenChannel, Placement, scene::SceneRoom};
use lh_proto::pb;
use lh_types::{FurnitureInstanceId, ItemTemplateId};
use std::collections::BTreeMap;

/// Maximum per-channel serialized `SceneGardenData` budget (`<= 40 KiB`) inside `1016 SceneDataNotice`.
pub const FURNITURE_BUDGET_BYTES: usize = 40 * 1024;

/// 36 mismatched trophy item IDs (`5046031..=5046114`) excluded from all World `9999` presets.
pub const TROPHY_EXCLUDED_RANGE: std::ops::RangeInclusive<u32> = 5_046_031..=5_046_114;

/// A single furniture placement belonging to a World `9999` channel/seed preset.
#[derive(Clone, Debug, PartialEq)]
pub struct World9999PresetFurniture {
    pub instance_id: i64,
    pub item_id: u32,
    pub position: [f64; 3],
    pub rotation: [f64; 3],
    pub layer: u32,
}

/// Server-authoritative theme/structure preset bound to a World `9999` channel/seed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World9999ChannelPreset {
    pub channel_id: u32,
    pub channel_label: u32,
    pub seed_id: String,
    pub theme_tag: String,
    pub display_name: String,
    pub is_showcase: bool,
    pub scene_clusters: &'static str,
    pub recommend_image_url: Option<String>,
    pub recommend_image_id: Option<String>,
    pub furniture: Vec<World9999PresetFurniture>,
    pub room_decor: Vec<(u32, u32, u32)>,
}

/// Validates a `2630 GMRecommendChannel` preview pair (`image_url`, `image_id`).
///
/// Rejects empty/whitespace/malformed URLs (which trigger Unity `Curl error 3` + atlas
/// unload storms and blank overlay tiles in `UIChangeChannelSystem.SetRecommendChannel`)
/// and rejects PhotoWall `/photos/` or `/thumb/` URLs (`A15` isolation).
pub fn is_valid_recommend_preview(image_url: &str, image_id: &str) -> bool {
    if image_url.is_empty()
        || image_id.is_empty()
        || image_url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        || image_id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some(rest) = image_url
        .strip_prefix("https://")
        .or_else(|| image_url.strip_prefix("http://"))
    else {
        return false;
    };
    let Some((host, path_and_query)) = rest.split_once('/') else {
        return false;
    };
    if host.is_empty() || path_and_query.is_empty() {
        return false;
    }
    let path_lower = format!("/{path_and_query}").to_ascii_lowercase();
    let path_only = path_lower.split('?').next().unwrap_or(&path_lower);
    !path_only.starts_with("/photos/") && !path_only.starts_with("/thumb/")
}

/// Registry mapping World `9999` `channel_label`s to isolated public or read-only showcase presets.
///
/// Layer separation for `Scene 9999`:
/// 1. Calendar-driven stage (`SceneTheme` / `HomeStageTheme`, evaluated client+server by UTC+8 clock).
/// 2. Channel/seed orchestration (`World9999ChannelRegistry` + W4.3.2 client `活动家具` cluster visibility).
/// 3. Personal garden placements (`garden_placed_furniture` + transient `ChannelHub` plaza props in `1..=99999`).
#[derive(Clone, Debug)]
pub struct World9999ChannelRegistry {
    presets: BTreeMap<u32, World9999ChannelPreset>,
}

impl Default for World9999ChannelRegistry {
    fn default() -> Self {
        Self::default_presets()
    }
}

type PresetItemTuple = (u32, [f64; 3], [f64; 3], u32);

fn build_furniture(channel_id: u32, items: &[PresetItemTuple]) -> Vec<World9999PresetFurniture> {
    items
        .iter()
        .enumerate()
        .map(|(index, &(item_id, position, rotation, layer))| {
            let slot = u16::try_from(index + 1).expect("preset furniture index fits u16");
            World9999PresetFurniture {
                instance_id: World9999ChannelRegistry::preset_instance_id(channel_id, slot),
                item_id,
                position,
                rotation,
                layer,
            }
        })
        .collect()
}

const DMP_1168688_FURNITURE: &[PresetItemTuple] = &[
    (5043347, [27.57, -5.72, 29.87], [0.00, 133.77, 0.00], 0), // #1 dmp_fid=27038038899034166
    (5043347, [22.19, -5.70, 35.03], [0.00, 133.77, 0.00], 0), // #2 dmp_fid=27038038899034167
    (5043347, [38.15, -5.89, 30.01], [0.00, 133.77, 0.00], 0), // #3 dmp_fid=27038038899034172
    (5043347, [27.45, -5.73, 40.40], [0.00, 133.77, 0.00], 0), // #4 dmp_fid=27038038899034176
    (5043347, [21.95, -5.77, 45.54], [0.00, 133.24, 0.00], 0), // #5 dmp_fid=27038038899034179
    (5043347, [16.56, -5.81, 50.77], [0.00, 133.95, 0.00], 0), // #6 dmp_fid=27038038899034181
    (5043347, [43.29, -6.05, 35.38], [0.00, 133.77, 0.00], 0), // #7 dmp_fid=27038038899034182
    (5043347, [32.54, -5.92, 45.82], [0.00, 133.77, 0.00], 0), // #8 dmp_fid=27038038899034184
    (5043347, [27.01, -5.93, 50.99], [0.00, 133.24, 0.00], 0), // #9 dmp_fid=27038038899034185
    (5043347, [21.63, -5.98, 56.25], [0.00, 133.42, 0.00], 0), // #10 dmp_fid=27038038899034186
    (5043347, [11.26, -5.76, 45.33], [0.00, 133.40, 0.00], 0), // #11 dmp_fid=27038038899034196
    (5044129, [18.02, 1.50, 31.09], [0.00, 314.71, 0.00], 0),  // #12 dmp_fid=27038038899034197
    (5043167, [14.25, -5.73, 32.09], [0.00, 314.05, 0.00], 0), // #13 dmp_fid=27038038899034206
    (5042934, [16.81, -3.51, 30.52], [0.00, 322.24, 0.00], 0), // #14 dmp_fid=27038038899034209
    (5042934, [17.73, -5.70, 29.11], [0.00, 316.35, 0.00], 0), // #15 dmp_fid=27038038899034210
    (5042901, [28.14, 1.47, 41.15], [0.00, 41.35, 0.00], 0),   // #16 dmp_fid=27038038899034236
    (5042901, [34.25, 1.41, 36.48], [0.00, 46.68, 0.00], 0),   // #17 dmp_fid=27038038899034237
    (5042934, [21.74, 2.57, 43.60], [0.00, 47.56, 0.00], 0),   // #18 dmp_fid=27038038899034240
    (5042901, [21.38, 1.43, 48.03], [0.00, 42.87, 0.00], 0),   // #19 dmp_fid=27038038899034243
    (5042934, [30.36, 7.32, 40.55], [0.00, 45.34, 0.00], 0),   // #20 dmp_fid=27038038899034276
    (5042934, [22.80, 8.12, 48.73], [0.00, 48.43, 0.00], 0),   // #21 dmp_fid=27038038899034280
    (5042933, [23.76, 10.24, 49.81], [0.00, 47.95, 0.00], 0),  // #22 dmp_fid=27038038899034284
    (5042934, [34.82, 8.17, 37.34], [0.00, 47.80, 0.00], 0),   // #23 dmp_fid=27038038899034285
    (5042934, [26.83, 7.17, 43.94], [0.00, 44.37, 0.00], 0),   // #24 dmp_fid=27038038899034290
    (5042934, [23.39, 1.50, 38.52], [0.00, 47.07, 0.00], 0),   // #25 dmp_fid=27038038899034297
    (5042934, [27.91, 2.61, 37.47], [0.00, 42.59, 0.00], 0),   // #26 dmp_fid=27038038899034303
    (5043215, [30.04, 2.54, 32.48], [0.00, 161.35, 0.00], 0),  // #27 dmp_fid=27038038899034305
    (5043421, [30.61, 3.52, 34.70], [0.00, 219.57, 0.00], 0),  // #28 dmp_fid=27038038899034306
    (5043422, [21.76, 3.62, 43.43], [0.00, 223.08, 0.00], 0),  // #29 dmp_fid=27038038899034307
    (5043916, [23.35, 2.56, 38.70], [0.00, 224.14, 0.00], 0),  // #30 dmp_fid=27038038899034311
    (5043916, [27.22, 2.55, 34.93], [0.00, 220.92, 0.00], 0),  // #31 dmp_fid=27038038899034314
    (5043916, [24.17, 2.56, 37.82], [0.00, 220.11, 0.00], 0),  // #32 dmp_fid=27038038899034315
    (5043916, [22.35, 2.56, 39.62], [0.00, 224.14, 0.00], 0),  // #33 dmp_fid=27038038899034316
    (5041607, [2.66, 4.28, 41.71], [0.00, 43.59, 0.00], 0),    // #34 dmp_fid=27038038899034335
    (5041607, [3.66, 4.28, 40.70], [0.00, 313.59, 0.00], 0),   // #35 dmp_fid=27038038899034338
    (5041607, [2.69, 4.28, 39.67], [0.00, 313.59, 0.00], 0),   // #36 dmp_fid=27038038899034339
    (5041607, [3.76, 4.28, 38.73], [0.00, 43.59, 0.00], 0),    // #37 dmp_fid=27038038899034342
    (5040015, [1.77, -4.82, 53.53], [0.00, 134.48, 0.00], 0),  // #38 dmp_fid=27038038899034357
    (5040015, [0.98, -4.85, 52.70], [0.00, 134.48, 0.00], 0),  // #39 dmp_fid=27038038899034358
    (5040015, [0.16, -4.85, 51.91], [0.00, 134.48, 0.00], 0),  // #40 dmp_fid=27038038899034359
    (5040015, [0.93, -4.85, 51.07], [0.00, 44.48, 0.00], 0),   // #41 dmp_fid=27038038899034363
    (5040015, [1.00, -3.70, 50.98], [0.00, 133.67, 0.00], 0),  // #42 dmp_fid=27038038899034364
    (5040015, [2.54, -3.70, 52.67], [0.00, 133.67, 0.00], 0),  // #43 dmp_fid=27038038899034366
    (5040015, [3.36, -3.70, 53.47], [0.00, 133.67, 0.00], 0),  // #44 dmp_fid=27038038899034367
    (5040015, [4.15, -3.70, 54.29], [0.00, 133.67, 0.00], 0),  // #45 dmp_fid=27038038899034368
    (5040015, [1.81, -2.55, 50.31], [0.00, 133.67, 0.00], 0),  // #46 dmp_fid=27038038899034370
    (5040015, [3.42, -2.56, 51.93], [0.00, 133.67, 0.00], 0),  // #47 dmp_fid=27038038899034372
    (5040015, [5.02, -2.56, 53.56], [0.00, 133.67, 0.00], 0),  // #48 dmp_fid=27038038899034374
    (5040015, [2.62, -2.56, 49.51], [0.00, 313.67, 0.00], 0),  // #49 dmp_fid=27038038899034375
    (5040015, [2.66, -1.41, 49.45], [0.00, 132.62, 0.00], 0),  // #50 dmp_fid=27038038899034377
    (5040015, [3.46, -1.41, 50.27], [0.00, 132.62, 0.00], 0),  // #51 dmp_fid=27038038899034378
    (5040015, [4.25, -1.41, 51.09], [0.00, 132.62, 0.00], 0),  // #52 dmp_fid=27038038899034379
    (5040015, [5.82, -1.41, 52.76], [0.00, 132.62, 0.00], 0),  // #53 dmp_fid=27038038899034381
    (5040015, [5.85, -0.26, 50.95], [0.00, 136.67, 0.00], 0),  // #54 dmp_fid=27038038899034387
    (5040015, [6.67, -0.26, 50.10], [0.00, 316.67, 0.00], 0),  // #55 dmp_fid=27038038899034390
    (5040015, [5.85, -0.26, 49.30], [0.00, 316.67, 0.00], 0),  // #56 dmp_fid=27038038899034391
    (5040015, [5.00, -0.26, 48.54], [0.00, 316.67, 0.00], 0),  // #57 dmp_fid=27038038899034392
    (5040015, [4.20, -0.26, 47.72], [0.00, 316.67, 0.00], 0),  // #58 dmp_fid=27038038899034393
    (5040015, [4.97, -0.26, 46.88], [0.00, 316.67, 0.00], 0),  // #59 dmp_fid=27038038899034394
    (5040015, [5.85, -0.26, 47.61], [0.00, 316.67, 0.00], 0),  // #60 dmp_fid=27038038899034395
    (5040015, [8.31, -0.26, 50.00], [0.00, 316.67, 0.00], 0),  // #61 dmp_fid=27038038899034398
    (5040015, [5.69, -0.26, 45.99], [0.00, 46.67, 0.00], 0),   // #62 dmp_fid=27038038899034403
    (5040015, [0.08, -5.98, 53.55], [0.00, 134.84, 0.00], 0),  // #63 dmp_fid=27038038899034406
    (5040015, [-0.67, -5.97, 52.70], [0.00, 134.84, 0.00], 0), // #64 dmp_fid=27038038899034407
    (5040015, [2.57, -5.99, 55.91], [0.00, 134.84, 0.00], 0),  // #65 dmp_fid=27038038899034409
];

impl World9999ChannelRegistry {
    pub fn new() -> Self {
        Self {
            presets: BTreeMap::new(),
        }
    }

    /// Synthetic high-bit instance ID distinct from player furniture IDs and `ChannelHub` plaza IDs (`1 << 52`).
    pub const fn preset_instance_id(channel_id: u32, index: u16) -> i64 {
        (1_i64 << 53) | ((channel_id as i64) << 16) | (index as i64)
    }

    pub fn register(&mut self, preset: World9999ChannelPreset) {
        self.presets.insert(preset.channel_label, preset);
    }

    pub fn preset(&self, channel_label: u32) -> Option<&World9999ChannelPreset> {
        self.presets.get(&channel_label)
    }

    pub fn showcase_preset(&self, channel_label: u32) -> Option<&World9999ChannelPreset> {
        self.presets
            .get(&channel_label)
            .filter(|preset| preset.is_showcase)
    }

    #[cfg(test)]
    pub fn all(&self) -> impl Iterator<Item = &World9999ChannelPreset> {
        self.presets.values()
    }

    /// Build `2630 GMRecommendChannelNotice` ONLY for featured channels that carry a
    /// verified valid preview (`image_url` + `image_id`). Never emits empty preview rows.
    pub fn recommend_channels(&self) -> pb::GmRecommendChannelNotice {
        const FEATURED_CHANNELS: [u32; 9] = [
            1_581_112, 1_538_147, 7_545_691, 1_168_688, 514, 8888, 1000, 2000, 3000,
        ];
        let mut channel_list = Vec::new();
        for &channel_id in &FEATURED_CHANNELS {
            let Some(preset) = self.preset(channel_id) else {
                continue;
            };
            let (Some(image_url), Some(image_id)) = (
                preset.recommend_image_url.as_deref(),
                preset.recommend_image_id.as_deref(),
            ) else {
                continue;
            };
            if !is_valid_recommend_preview(image_url, image_id) {
                continue;
            }
            let index = (channel_list.len() + 1) as u32;
            channel_list.push(pb::GmRecommendChannel {
                index,
                channel_id: preset.channel_label,
                image_url: image_url.to_owned(),
                image_id: image_id.to_owned(),
                title: preset.display_name.clone(),
            });
        }
        pb::GmRecommendChannelNotice {
            status: OK,
            channel_list,
        }
    }

    pub fn recommend_channels_if_non_empty(&self) -> Option<pb::GmRecommendChannelNotice> {
        let notice = self.recommend_channels();
        (!notice.channel_list.is_empty()).then_some(notice)
    }

    pub fn default_presets() -> Self {
        let mut registry = Self::new();

        // --- Public channels 1..=99999 (all placed cleanly in the open front plaza, outside 活动家具 A/B/C) ---
        registry.register(World9999ChannelPreset {
            channel_id: 39,
            channel_label: 39,
            seed_id: "music_plaza".to_owned(),
            theme_tag: "music".to_owned(),
            display_name: "最初的声音".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            recommend_image_url: None,
            recommend_image_id: None,
            furniture: build_furniture(
                39,
                &[
                    (5_044_128, [34.0, -5.73, -2.0], [0.0, 0.0, 0.0], 0),
                    (5_044_129, [42.0, -6.48, -2.0], [0.0, 0.0, 0.0], 0),
                    (5_045_001, [33.0, -5.64, -4.5], [0.0, 15.0, 0.0], 0),
                    (5_045_002, [36.0, -5.89, -4.5], [0.0, 0.0, 0.0], 0),
                    (5_045_003, [40.0, -6.25, -4.5], [0.0, -15.0, 0.0], 0),
                    (5_045_004, [38.0, -5.77, -6.5], [0.0, 0.0, 0.0], 0),
                    (5_045_005, [38.0, -6.12, -3.0], [0.0, 0.0, 0.0], 0),
                    (5_044_121, [43.0, -6.53, -4.5], [0.0, 180.0, 0.0], 0),
                    (5_044_123, [45.0, -6.73, -3.0], [0.0, 0.0, 0.0], 0),
                    (5_044_126, [31.5, -5.52, -1.5], [0.0, 45.0, 0.0], 0),
                    (5_044_127, [44.5, -6.75, -1.5], [0.0, 315.0, 0.0], 0),
                    (5_044_130, [38.0, -5.54, -9.0], [0.0, 0.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
        });

        registry.register(World9999ChannelPreset {
            channel_id: 2333,
            channel_label: 2333,
            seed_id: "hotpot_festival".to_owned(),
            theme_tag: "hotpot".to_owned(),
            display_name: "(^-^)つロ 干杯~".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                2333,
                &[
                    (5_043_509, [38.0, -6.12, -4.0], [0.0, 0.0, 0.0], 0),
                    (5_043_507, [38.0, -6.01, 0.5], [0.0, 0.0, 0.0], 0),
                    (5_043_505, [36.2, -5.97, -4.0], [0.0, 90.0, 0.0], 0),
                    (5_043_505, [39.8, -6.30, -4.0], [0.0, 270.0, 0.0], 0),
                    (5_043_505, [38.0, -6.09, -2.2], [0.0, 180.0, 0.0], 0),
                    (5_043_505, [38.0, -5.87, -5.8], [0.0, 0.0, 0.0], 0),
                    (5_043_504, [33.5, -5.66, -1.5], [0.0, 0.0, 0.0], 0),
                    (5_043_506, [42.5, -6.52, -1.5], [0.0, 0.0, 0.0], 0),
                    (5_043_501, [33.5, -5.43, -6.5], [0.0, 30.0, 0.0], 0),
                    (5_043_502, [42.5, -6.11, -6.5], [0.0, 330.0, 0.0], 0),
                    (5_043_508, [46.0, -6.82, -4.0], [0.0, 270.0, 0.0], 0),
                    (5_043_439, [31.5, -5.60, -4.0], [0.0, 90.0, 0.0], 0),
                ],
            ),
            room_decor: vec![
                (5_050_998, 1, 5_050_998),
                (5_050_998, 2, 5_050_998),
                (5_050_998, 3, 5_050_998),
                (5_050_998, 4, 5_050_998),
            ],
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 1314,
            channel_label: 1314,
            seed_id: "sakura_wedding".to_owned(),
            theme_tag: "sakura_wedding".to_owned(),
            display_name: "樱之花嫁".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                1314,
                &[
                    (5_042_901, [38.0, -6.00, 0.0], [0.0, 0.0, 0.0], 0),
                    (5_043_915, [38.0, -6.05, -4.5], [0.0, 0.0, 0.0], 0),
                    (5_042_307, [38.0, -5.60, -8.0], [0.0, 0.0, 0.0], 0),
                    (5_042_304, [33.5, -5.76, -3.5], [0.0, 45.0, 0.0], 0),
                    (5_042_305, [42.5, -6.58, -3.5], [0.0, 315.0, 0.0], 0),
                    (5_042_306, [33.5, -5.37, -7.0], [0.0, 60.0, 0.0], 0),
                    (5_042_302, [34.5, -5.70, -0.5], [0.0, 0.0, 0.0], 0),
                    (5_042_302, [41.5, -6.38, -0.5], [0.0, 0.0, 0.0], 0),
                    (5_042_308, [43.0, -6.08, -7.0], [0.0, 300.0, 0.0], 0),
                    (5_042_912, [46.5, -6.86, -4.5], [0.0, 270.0, 0.0], 0),
                    (5_042_915, [31.0, -5.51, -2.0], [0.0, 0.0, 0.0], 0),
                    (5_042_915, [45.0, -6.72, -2.0], [0.0, 0.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 404,
            channel_label: 404,
            seed_id: "halloween_error_cluster".to_owned(),
            theme_tag: "halloween".to_owned(),
            display_name: "ERROR".to_owned(),
            is_showcase: false,
            scene_clusters: "C+D",
            furniture: Vec::new(),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 1225,
            channel_label: 1225,
            seed_id: "christmas_snow".to_owned(),
            theme_tag: "christmas".to_owned(),
            display_name: "麻辣鸡丝".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                1225,
                &[
                    (5_043_165, [38.0, -6.04, -1.0], [0.0, 0.0, 0.0], 0),
                    (5_042_707, [34.5, -5.80, -2.5], [0.0, 20.0, 0.0], 0),
                    (5_043_141, [41.5, -6.45, -2.5], [0.0, 340.0, 0.0], 0),
                    (5_043_142, [33.0, -5.52, -5.5], [0.0, 35.0, 0.0], 0),
                    (5_043_143, [43.0, -6.35, -5.5], [0.0, 325.0, 0.0], 0),
                    (5_043_135, [47.5, -6.96, -3.5], [0.0, 270.0, 0.0], 0),
                    (5_043_133, [50.5, -7.06, -3.5], [0.0, 270.0, 0.0], 0),
                    (5_042_701, [38.0, -5.77, -6.5], [0.0, 0.0, 0.0], 0),
                    (5_042_705, [38.0, -6.05, -4.5], [0.0, 0.0, 0.0], 0),
                    (5_042_706, [38.0, -6.09, -4.2], [0.0, 0.0, 0.0], 0),
                    (5_043_158, [36.0, -5.84, -0.5], [0.0, 15.0, 0.0], 0),
                    (5_043_167, [40.0, -6.22, -0.5], [0.0, 345.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 514,
            channel_label: 514,
            seed_id: "voxel_north_public".to_owned(),
            theme_tag: "voxel".to_owned(),
            display_name: "北方体素区".to_owned(),
            is_showcase: false,
            scene_clusters: "B",
            furniture: Vec::new(),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 8888,
            channel_label: 8888,
            seed_id: "fireworks_newyear".to_owned(),
            theme_tag: "newyear".to_owned(),
            display_name: "烟花新年会".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                8888,
                &[
                    (5_043_606, [38.0, -6.01, 0.5], [0.0, 0.0, 0.0], 0),
                    (5_042_801, [33.5, -5.76, -3.5], [0.0, 30.0, 0.0], 0),
                    (5_042_802, [42.5, -6.58, -3.5], [0.0, 330.0, 0.0], 0),
                    (5_042_803, [34.5, -5.38, -7.5], [0.0, 0.0, 0.0], 0),
                    (5_042_804, [38.0, -5.63, -7.5], [0.0, 0.0, 0.0], 0),
                    (5_042_805, [41.5, -5.88, -7.5], [0.0, 0.0, 0.0], 0),
                    (5_042_808, [48.0, -6.98, -4.5], [0.0, 270.0, 0.0], 0),
                    (5_043_601, [31.5, -5.49, -1.0], [0.0, 0.0, 0.0], 0),
                    (5_043_602, [44.5, -6.73, -1.0], [0.0, 0.0, 0.0], 0),
                    (5_043_611, [31.5, -5.41, -6.0], [0.0, 20.0, 0.0], 0),
                    (5_043_612, [44.5, -6.42, -6.0], [0.0, 340.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 1000,
            channel_label: 1000,
            seed_id: "cake_world_expo".to_owned(),
            theme_tag: "cake".to_owned(),
            display_name: "蛋糕世界展".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                1000,
                &[
                    (5_043_347, [35.0, -5.82, -2.0], [0.0, 0.0, 0.0], 0),
                    (5_043_347, [41.0, -6.39, -2.0], [0.0, 0.0, 0.0], 0),
                    (5_043_213, [38.0, -6.05, -4.5], [0.0, 0.0, 0.0], 0),
                    (5_043_218, [38.0, -4.78, -4.5], [0.0, 45.0, 0.0], 0),
                    (5_043_259, [38.0, -3.38, -4.5], [0.0, 0.0, 0.0], 0),
                    (5_043_204, [33.5, -5.61, -5.0], [0.0, 25.0, 0.0], 0),
                    (5_043_205, [42.5, -6.39, -5.0], [0.0, 335.0, 0.0], 0),
                    (5_043_701, [47.0, -6.91, -3.5], [0.0, 270.0, 0.0], 0),
                    (5_043_707, [31.5, -5.49, -1.0], [0.0, 0.0, 0.0], 0),
                    (5_043_708, [44.5, -6.73, -1.0], [0.0, 0.0, 0.0], 0),
                    (5_043_730, [38.0, -5.60, -8.0], [0.0, 0.0, 0.0], 0),
                    (5_043_718, [38.0, -4.78, -8.0], [0.0, 0.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 2000,
            channel_label: 2000,
            seed_id: "clock_classic_city".to_owned(),
            theme_tag: "clock".to_owned(),
            display_name: "时钟古典城".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                2000,
                &[
                    (5_043_005, [38.0, -6.00, 0.0], [0.0, 180.0, 0.0], 0),
                    (5_043_006, [32.5, -5.59, -1.5], [0.0, 150.0, 0.0], 0),
                    (5_043_004, [43.5, -6.66, -2.5], [0.0, 210.0, 0.0], 0),
                    (5_043_001, [38.0, -5.98, -5.0], [0.0, 0.0, 0.0], 0),
                    (5_043_003, [34.0, -5.59, -5.5], [0.0, 45.0, 0.0], 0),
                    (5_043_008, [42.0, -6.08, -6.5], [0.0, 0.0, 0.0], 0),
                    (5_043_010, [34.5, -5.70, -0.5], [0.0, 0.0, 0.0], 0),
                    (5_043_010, [41.5, -6.38, -0.5], [0.0, 0.0, 0.0], 0),
                    (5_042_101, [48.5, -7.04, -3.5], [0.0, 270.0, 0.0], 0),
                    (5_042_103, [31.5, -5.23, -7.5], [0.0, 45.0, 0.0], 0),
                    (5_042_107, [45.0, -6.19, -7.5], [0.0, 315.0, 0.0], 0),
                    (5_043_011, [38.0, -5.54, -9.0], [0.0, 0.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry.register(World9999ChannelPreset {
            channel_id: 3000,
            channel_label: 3000,
            seed_id: "amusement_academy".to_owned(),
            theme_tag: "amusement".to_owned(),
            display_name: "学院游乐园".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                3000,
                &[
                    (5_043_914, [38.0, -6.12, -3.0], [0.0, 0.0, 0.0], 0),
                    (5_043_902, [31.5, -5.49, -1.0], [0.0, 30.0, 0.0], 0),
                    (5_043_913, [44.5, -6.73, -1.0], [0.0, 330.0, 0.0], 0),
                    (5_044_301, [32.5, -5.39, -6.5], [0.0, 0.0, 0.0], 0),
                    (5_044_305, [48.5, -7.02, -4.5], [0.0, 270.0, 0.0], 0),
                    (5_044_306, [37.0, -5.52, -8.5], [0.0, 0.0, 0.0], 0),
                    (5_044_307, [43.5, -6.05, -7.5], [0.0, 320.0, 0.0], 0),
                    (5_044_308, [33.5, -5.26, -9.5], [0.0, 20.0, 0.0], 0),
                    (5_044_201, [40.5, -5.72, -9.0], [0.0, 180.0, 0.0], 0),
                    (5_044_202, [35.0, -5.74, 0.5], [0.0, 0.0, 0.0], 0),
                    (5_044_203, [41.0, -6.30, 0.5], [0.0, 0.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        // Minimal baseline reference presets preserved from W4.2
        registry.register(World9999ChannelPreset {
            channel_id: 9001,
            channel_label: 9001,
            seed_id: "halloween_pumpkin".to_owned(),
            theme_tag: "halloween".to_owned(),
            display_name: "Halloween Pumpkin Plaza".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                9001,
                &[
                    (5_042_601, [36.0, 0.0, 12.0], [0.0, 0.0, 0.0], 0),
                    (5_042_608, [38.0, 0.0, 12.0], [0.0, 45.0, 0.0], 0),
                    (5_042_609, [40.0, 0.0, 12.0], [0.0, 90.0, 0.0], 0),
                    (5_042_610, [42.0, 0.0, 12.0], [0.0, 180.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });
        registry.register(World9999ChannelPreset {
            channel_id: 9002,
            channel_label: 9002,
            seed_id: "cake_tower".to_owned(),
            theme_tag: "cake".to_owned(),
            display_name: "Cake Tower Plaza".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                9002,
                &[
                    (5_043_213, [44.0, 0.0, 14.0], [0.0, 0.0, 0.0], 0),
                    (5_043_218, [46.0, 0.5, 14.0], [0.0, 0.0, 0.0], 0),
                    (5_043_259, [48.0, 1.0, 14.0], [0.0, 30.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });
        registry.register(World9999ChannelPreset {
            channel_id: 9003,
            channel_label: 9003,
            seed_id: "festival_lantern".to_owned(),
            theme_tag: "lantern".to_owned(),
            display_name: "Lantern Courtyard Plaza".to_owned(),
            is_showcase: false,
            scene_clusters: "none",
            furniture: build_furniture(
                9003,
                &[
                    (5_042_906, [30.0, 0.0, 10.0], [0.0, 0.0, 0.0], 0),
                    (5_042_915, [32.0, 0.0, 10.0], [0.0, 90.0, 0.0], 0),
                    (5_042_937, [34.0, 0.0, 10.0], [0.0, 180.0, 0.0], 0),
                ],
            ),
            room_decor: Vec::new(),
            ..Default::default()
        });

        // --- Read-only Showcase Million channels (> 1_000_000) ---
        registry.register(World9999ChannelPreset {
            channel_id: 1_581_112,
            channel_label: 1_581_112,
            seed_id: "showcase_cloud_cake_tower".to_owned(),
            theme_tag: "cake_tower".to_owned(),
            display_name: "云端蛋糕塔".to_owned(),
            is_showcase: true,
            scene_clusters: "A",
            furniture: Vec::new(),
            room_decor: Vec::new(),
            ..Default::default()
        });
        registry.register(World9999ChannelPreset {
            channel_id: 1_538_147,
            channel_label: 1_538_147,
            seed_id: "showcase_voxel_north".to_owned(),
            theme_tag: "voxel".to_owned(),
            display_name: "北方体素工坊".to_owned(),
            is_showcase: true,
            scene_clusters: "B",
            furniture: Vec::new(),
            room_decor: Vec::new(),
            ..Default::default()
        });
        registry.register(World9999ChannelPreset {
            channel_id: 7_545_691,
            channel_label: 7_545_691,
            seed_id: "showcase_halloween_voxel".to_owned(),
            theme_tag: "halloween".to_owned(),
            display_name: "万圣体素广场".to_owned(),
            is_showcase: true,
            scene_clusters: "C+D",
            furniture: Vec::new(),
            room_decor: Vec::new(),
            ..Default::default()
        });
        registry.register(World9999ChannelPreset {
            channel_id: 1_168_688,
            channel_label: 1_168_688,
            seed_id: "showcase_dmp_1168688".to_owned(),
            theme_tag: "dmp_restored".to_owned(),
            display_name: "经典复原庭院".to_owned(),
            is_showcase: true,
            scene_clusters: "none",
            furniture: build_furniture(1_168_688, DMP_1168688_FURNITURE),
            room_decor: Vec::new(),
            ..Default::default()
        });

        registry
    }

    pub fn showcase_points(&self, preset: &World9999ChannelPreset, catalog: &Catalog) -> u32 {
        let has_home_catalog = !catalog.rows("HomeItem", "home_item").is_empty();
        if !has_home_catalog {
            return 0;
        }
        preset
            .furniture
            .iter()
            .filter(|item| !TROPHY_EXCLUDED_RANGE.contains(&item.item_id))
            .filter_map(|item| {
                catalog
                    .home_item_row(item.item_id)
                    .and_then(|row| row.get("home_item_point_num"))
                    .and_then(|n| n.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
            })
            .fold(0_u32, u32::saturating_add)
    }

    /// Project a public or read-only showcase World `9999` channel preset.
    /// Never projects onto personal garden rooms (`garden_owner.is_some()`) or non-9999 scenes.
    pub fn project_channel(
        &self,
        room: SceneRoom,
        catalog: &Catalog,
        plaza_overlay: Option<pb::SceneGardenData>,
    ) -> (Option<pb::SceneGardenData>, Vec<pb::RoomDecorData>) {
        if room.scene_id != GardenChannel::SCENE.0 || room.garden_owner.is_some() {
            return (None, Vec::new());
        }
        let Some(preset) = self.preset(room.channel_label) else {
            return (
                if room.is_public_home() {
                    plaza_overlay
                } else {
                    None
                },
                Vec::new(),
            );
        };
        let has_home_catalog = !catalog.rows("HomeItem", "home_item").is_empty();
        let mut garden = if preset.is_showcase {
            pb::SceneGardenData::default()
        } else {
            plaza_overlay.unwrap_or_default()
        };
        garden.garden_name = preset.display_name.clone();
        let mut total_points = 0_u32;
        for item in &preset.furniture {
            if TROPHY_EXCLUDED_RANGE.contains(&item.item_id) {
                continue;
            }
            if has_home_catalog {
                let Some(row) = catalog.home_item_row(item.item_id) else {
                    continue;
                };
                if let Some(pts) = row
                    .get("home_item_point_num")
                    .and_then(|n| n.as_u64())
                    .and_then(|n| u32::try_from(n).ok())
                {
                    total_points = total_points.saturating_add(pts);
                }
            }
            let Ok(placement) = Placement::new(
                FurnitureInstanceId(item.instance_id),
                ItemTemplateId(item.item_id),
                item.position,
                item.rotation,
                item.layer,
            ) else {
                continue;
            };
            if let Ok(details) = furniture_details(placement) {
                garden
                    .garden_furniture_info_map
                    .insert(item.instance_id, details);
            }
        }
        garden.furniture_current_point_num = total_points;
        {
            use prost::Message;
            while garden.encoded_len() > FURNITURE_BUDGET_BYTES {
                let Some(&last_key) = garden.garden_furniture_info_map.keys().next_back() else {
                    break;
                };
                tracing::warn!(
                    channel_label = room.channel_label,
                    garden_bytes = garden.encoded_len(),
                    budget = FURNITURE_BUDGET_BYTES,
                    "World 9999 preset furniture exceeded 40 KiB budget; trimming tail placement"
                );
                garden.garden_furniture_info_map.remove(&last_key);
            }
        }
        let decor: Vec<pb::RoomDecorData> = preset
            .room_decor
            .iter()
            .filter(|&&(decor_id, pos_id, _)| {
                catalog.rows("HomeItem", "room_decor").is_empty()
                    || catalog.room_decor_valid(decor_id, pos_id)
            })
            .map(|&(decor_id, pos_id, item_id)| pb::RoomDecorData {
                decor_id,
                pos_id,
                item_id,
            })
            .collect();
        let has_data = !garden.garden_furniture_info_map.is_empty()
            || !garden.other_player_furniture_info_map.is_empty();
        (has_data.then_some(garden), decor)
    }

    #[cfg(test)]
    pub fn project_public_channel(
        &self,
        room: SceneRoom,
        catalog: &Catalog,
        plaza_overlay: Option<pb::SceneGardenData>,
    ) -> (Option<pb::SceneGardenData>, Vec<pb::RoomDecorData>) {
        self.project_channel(room, catalog, plaza_overlay)
    }
}
