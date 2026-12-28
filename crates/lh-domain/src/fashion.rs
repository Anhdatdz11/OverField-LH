use crate::DomainError;
use serde::{Deserialize, Serialize};

/// Sentinel value indicating an explicit unequip/clear for a slot in `1671`.
/// `0` remains a delta no-op for backward-compatible partial updates.
pub const CLEAR_APPEARANCE_SLOT: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppearanceSlot {
    Badge,
    Umbrella,
    InsectNet,
    LoggingAxe,
    WaterBottle,
    MiningHammer,
    CollectionGloves,
    FishingRod,
    Vehicle,
    Shovel,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
pub struct DyeColor {
    pub pos: u32,
    pub red: u32,
    pub green: u32,
    pub blue: u32,
}

impl DyeColor {
    pub fn validate(self) -> Result<Self, DomainError> {
        if self.red > 255 || self.green > 255 || self.blue > 255 {
            return Err(DomainError::InvalidInput);
        }
        Ok(self)
    }
}

/// Dyes after which the next one gives the chosen color for certain. Source: the text of the dye
/// page, `Tips_Fashion_Color_Guarantee` (1082): "染色满5次后下一次必定100%染出选中的颜色". Its English
/// and Korean versions say 10, but the Chinese one is the text of this client.
/// `Fashion_dye_ProbabilityAdd` (10) is something else, the percentage that one color gets on top.
pub const DYES_BEFORE_GUARANTEE: u32 = 5;

/// Counts one dye. Returns the new count and whether this dye is the guaranteed one.
pub const fn advance_dye_pity(current: u32) -> (u32, bool) {
    if current >= DYES_BEFORE_GUARANTEE {
        (0, true)
    } else {
        (current + 1, false)
    }
}

pub fn deterministic_dye_color(
    outfit_id: u32,
    pos: u32,
    uvy: f32,
    pity_triggered: bool,
    colorant_id: u32,
) -> Result<DyeColor, DomainError> {
    if !uvy.is_finite() {
        return Err(DomainError::InvalidInput);
    }
    let seed = outfit_id
        .wrapping_mul(1_664_525)
        .wrapping_add(pos.wrapping_mul(31))
        .wrapping_add(colorant_id.wrapping_mul(17))
        .wrapping_add(uvy.to_bits());
    let (red, green, blue) = if pity_triggered {
        (255, 240, 220)
    } else {
        (
            (seed & 0xFF).max(16),
            ((seed >> 8) & 0xFF).max(16),
            ((seed >> 16) & 0xFF).max(16),
        )
    };
    Ok(DyeColor {
        pos,
        red: red.min(255),
        green: green.min(255),
        blue: blue.min(255),
    })
}

/// Samples the 5 preview swatch colors for `(swirl_params, uvy)` using the exact
/// E1 `SwirlNoiseGenHelperFixed.GetColor(uvy, 5)` pipeline (`_RotateCoef=5`, `_RadiusCoef=0.5`,
/// `uv.x = (i+1)/6`, Unity bottom-up `GetPixel` Y-flip, and `ColorPower(1.5 -> 0.2)`).
///
/// Source: the original CN 1.1.12 client, class `Inutan.SwirlNoiseGenHelperFixed`. The constants are
/// declared there (`_RotateCoef`, `_RadiusCoef`, `ParaCount = 16`, `ColorPowerMin`, `ColorPowerMax`).
/// The steps were checked against the machine code of `Swirl`, `GetSwirledUV`, `RepeatedUV`,
/// `UVToPixel`, `CalcColor` and `ColorPower` on 2026-12-27. The client uses 32.32 fixed point, this
/// uses `f64`. The client reads the number of colors from `ClientConstConfigAsset.SwirlCount`; that
/// value has not been read, so the 5 here is not confirmed from the client.
pub fn swirl_preview_colors(
    width: u32,
    height: u32,
    rgba: &[u8],
    swirl_params: &[f64],
    pos: u32,
    uv_y: f32,
) -> Result<[DyeColor; 5], DomainError> {
    if !uv_y.is_finite() || swirl_params.len() != 64 || width == 0 || height == 0 {
        return Err(DomainError::InvalidInput);
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or(DomainError::InvalidInput)?;
    if rgba.len() != expected_len {
        return Err(DomainError::InvalidInput);
    }

    let uv_y_clamped = uv_y.clamp(0.0, 1.0);
    let exp = 1.5_f64 + (0.2_f64 - 1.5_f64) * f64::from(uv_y_clamped);
    let mut out = [DyeColor::default(); 5];

    for (i, slot) in out.iter_mut().enumerate() {
        let mut u = ((i + 1) as f32 / 6.0_f32) as f64;
        let mut v = f64::from(uv_y);
        for &[cx, cy, pz, pw] in swirl_params.as_chunks::<4>().0 {
            let radius = 0.5 * pw;
            if radius <= 1e-9 || pz == 0.0 {
                continue;
            }
            let angle = 5.0 * pz.abs();
            let dir = if pz < 0.0 { -1.0 } else { 1.0 };
            let dx = u - cx;
            let dy = v - cy;
            let dist = dx.hypot(dy);
            let decay = (-dist / radius).exp();
            let a = angle * decay;
            let t = dist.min(radius) / radius;
            let theta = a * (1.0 - t) * dir;
            let (s, c) = theta.sin_cos();
            u = (c * dx - s * dy) + cx;
            v = (s * dx + c * dy) + cy;
        }
        let ru = u - u.floor();
        let rv = v - v.floor();
        let px = ((ru * f64::from(width)).floor() as i32).clamp(0, width as i32 - 1) as usize;
        let py = ((rv * f64::from(height)).floor() as i32).clamp(0, height as i32 - 1) as usize;
        // Unity Texture2D.GetPixel(x, y) uses y=0 at bottom; PNG buffer is top-down.
        let png_row = (height as usize - 1) - py;
        let idx = (png_row * width as usize + px) * 4;
        let power = |ch: u8| -> u32 {
            let linear = f64::from(ch) / 255.0;
            let powered = linear.powf(exp).clamp(0.0, 1.0);
            (powered * 255.0).round().clamp(0.0, 255.0) as u32
        };
        *slot = DyeColor {
            pos,
            red: power(rgba[idx]),
            green: power(rgba[idx + 1]),
            blue: power(rgba[idx + 2]),
        };
    }
    Ok(out)
}

/// Deterministic 5-color fallback preview when minimal unit-test catalogs omit swirl PNGs.
pub fn fallback_preview_colors(
    outfit_id: u32,
    pos: u32,
    uv_y: f32,
    colorant_id: u32,
) -> Result<[DyeColor; 5], DomainError> {
    let mut out = [DyeColor::default(); 5];
    for (i, slot) in out.iter_mut().enumerate() {
        let mut c = deterministic_dye_color(
            outfit_id,
            pos,
            uv_y + (i as f32) * 0.05,
            false,
            colorant_id.wrapping_add(i as u32 * 97),
        )?;
        c.pos = pos;
        *slot = c;
    }
    Ok(out)
}

/// Weighted `+10%` outfit dye roll (`Fashion_dye_ProbabilityAdd`):
/// - 5-color pool (`specify == None`): `add_rate_color_index` in `1..=5` boosts slot `idx - 1`
///   to `30.00%` (`3000` bps) and the remaining 4 slots to `17.50%` (`1750` bps) each.
///   `add_rate_color_index == 0` yields uniform `20.00%` (`2000` bps).
/// - 6-color pool (`specify == Some(custom)`): `add_rate_color_index` in `1..=6` boosts slot
///   `idx - 1` (slot 6 = `custom`) to `26.67%` (`2667` bps) and the other 5 slots to `~14.67%`
///   (`1467/1466` bps) each. `add_rate_color_index == 0` yields uniform `~16.67%`
///   (`1667/1666` bps, sum = `10_000` bps).
///
/// Returns `(chosen_color, hit_boosted_target)`.
pub fn pick_outfit_dye_color(
    preview: &[DyeColor; 5],
    specify: Option<DyeColor>,
    add_rate_color_index: u32,
    pity_triggered: bool,
    roll_bps: u32,
) -> (DyeColor, bool) {
    let r = roll_bps % 10_000;
    if let Some(custom) = specify {
        let candidates = [
            preview[0], preview[1], preview[2], preview[3], preview[4], custom,
        ];
        let target = (1..=6)
            .contains(&add_rate_color_index)
            .then(|| (add_rate_color_index - 1) as usize);
        if pity_triggered && let Some(t) = target {
            return (candidates[t], true);
        }
        let mut non_target_seen = 0_u32;
        let mut acc = 0_u32;
        for (idx, &color) in candidates.iter().enumerate() {
            let w = match target {
                Some(t) if t == idx => 2_667,
                Some(_) => {
                    non_target_seen += 1;
                    if non_target_seen <= 3 { 1_467 } else { 1_466 }
                }
                None => {
                    if idx < 4 {
                        1_667
                    } else {
                        1_666
                    }
                }
            };
            acc += w;
            if r < acc {
                return (color, target == Some(idx));
            }
        }
        return (candidates[target.unwrap_or(5)], target.is_some());
    }

    let target = (1..=5)
        .contains(&add_rate_color_index)
        .then(|| (add_rate_color_index - 1) as usize);
    if pity_triggered && let Some(t) = target {
        return (preview[t], true);
    }
    let mut acc = 0_u32;
    for (idx, &color) in preview.iter().enumerate() {
        let w = match target {
            Some(t) if t == idx => 3_000,
            Some(_) => 1_750,
            None => 2_000,
        };
        acc += w;
        if r < acc {
            return (color, target == Some(idx));
        }
    }
    (preview[target.unwrap_or(0)], target.is_some())
}

/// L: the native renderer consumes 16 fixed-point vectors. Its local generator
/// signs the third component. The seed and distribution here are local policy.
pub struct LocalRules;

impl LocalRules {
    /// `reroll` counts how often the player asked for another pattern.
    pub fn swirl_v1(outfit: u32, dye: u32, reroll: u32) -> (u32, Vec<f64>) {
        let mut state = ((u64::from(outfit) << 32) | u64::from(dye))
            ^ u64::from(reroll).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            state >> 32
        };
        let picture = 1 + (next() % 4) as u32;
        let params = (0..64)
            .map(|i| {
                let sample = next();
                let magnitude = ((sample % 9999) + 1) as f64 / 10000.0;
                if i % 4 == 2 && sample & 1 == 0 {
                    -magnitude
                } else {
                    magnitude
                }
            })
            .collect();
        (picture, params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swirl_has_sixteen_bounded_vectors_and_a_real_texture() {
        for dye in 401..=470 {
            let (texture, params) = LocalRules::swirl_v1(4011044, dye, 0);
            assert!((1..=4).contains(&texture));
            assert_eq!(params.len(), 64);
            assert_eq!(params, LocalRules::swirl_v1(4011044, dye, 0).1);
            assert_ne!(params, LocalRules::swirl_v1(4011044, dye, 1).1);
            for (i, value) in params.iter().enumerate() {
                assert!(value.is_finite() && value.abs() < 1.0);
                assert!(i % 4 == 2 || *value > 0.0);
            }
        }
    }

    #[test]
    fn dye_pity_triggers_at_cap_and_resets() {
        for i in 0..5 {
            assert_eq!(advance_dye_pity(i), (i + 1, false));
        }
        assert_eq!(advance_dye_pity(5), (0, true));
        // A count from before W6.1.0, when the guarantee came with the tenth dye.
        assert_eq!(advance_dye_pity(8), (0, true));
    }

    #[test]
    fn outfit_dye_weights_match_five_and_six_color_plus_10_pct_contract() {
        let preview = [
            DyeColor {
                pos: 0,
                red: 10,
                green: 20,
                blue: 30,
            },
            DyeColor {
                pos: 0,
                red: 40,
                green: 50,
                blue: 60,
            },
            DyeColor {
                pos: 0,
                red: 70,
                green: 80,
                blue: 90,
            },
            DyeColor {
                pos: 0,
                red: 100,
                green: 110,
                blue: 120,
            },
            DyeColor {
                pos: 0,
                red: 130,
                green: 140,
                blue: 150,
            },
        ];
        // 5-color mode with slot 3 boosted -> [0..1750, 1750..3500, 3500..6500, 6500..8250, 8250..10000]
        let mut counts = [0_u32; 5];
        for r in 0..10_000 {
            let (picked, hit) = pick_outfit_dye_color(&preview, None, 3, false, r);
            let idx = preview.iter().position(|c| *c == picked).unwrap();
            counts[idx] += 1;
            assert_eq!(hit, idx == 2);
        }
        assert_eq!(counts, [1750, 1750, 3000, 1750, 1750]);

        // 6-color mode with custom specifyColor boosted (`addRateColorIndex = 6`) -> custom gets 2667/10000
        let custom = DyeColor {
            pos: 0,
            red: 255,
            green: 0,
            blue: 128,
        };
        let mut counts6 = [0_u32; 6];
        for r in 0..10_000 {
            let (picked, hit) = pick_outfit_dye_color(&preview, Some(custom), 6, false, r);
            if picked == custom {
                counts6[5] += 1;
                assert!(hit);
            } else {
                let idx = preview.iter().position(|c| *c == picked).unwrap();
                counts6[idx] += 1;
                assert!(!hit);
            }
        }
        assert_eq!(counts6, [1467, 1467, 1467, 1466, 1466, 2667]);

        // 6-color mode without probability boost (`addRateColorIndex = 0`) -> uniform ~16.67%
        let mut counts6_uniform = [0_u32; 6];
        for r in 0..10_000 {
            let (picked, hit) = pick_outfit_dye_color(&preview, Some(custom), 0, false, r);
            assert!(!hit);
            if picked == custom {
                counts6_uniform[5] += 1;
            } else {
                let idx = preview.iter().position(|c| *c == picked).unwrap();
                counts6_uniform[idx] += 1;
            }
        }
        assert_eq!(counts6_uniform, [1667, 1667, 1667, 1667, 1666, 1666]);

        // Pity guarantees boosted color
        assert_eq!(
            pick_outfit_dye_color(&preview, None, 4, true, 0),
            (preview[3], true)
        );
        assert_eq!(
            pick_outfit_dye_color(&preview, Some(custom), 6, true, 0),
            (custom, true)
        );
    }
}
