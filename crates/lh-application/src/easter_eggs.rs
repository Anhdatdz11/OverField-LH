//! Redemption codes hidden by the project owner (codes and gifts: owner's decision, 2026-12-27).
//!
//! `easter_eggs.bin` holds neither a code nor its gift in readable form. A code is stretched into a
//! key; the key gives the mark that finds the row and the pad that opens the gift. Reading the
//! source or the program shows how many codes there are and nothing more, so they have to be found
//! by playing.
use crate::{handlers::item_ops::NewGear, ports::StoreError};
use lh_catalog::Catalog;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const SALT: &[u8] = b"OverField-LH easter eggs";
/// Makes guessing with a word list slow without being noticeable for one try in the game.
const ROUNDS: u32 = 200_000;
const ROW: usize = 32 + 256;

static SEALED: &[u8] = include_bytes!("easter_eggs.bin");

#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Gift {
    pub(crate) items: Vec<(u32, u32)>,
    pub(crate) weapon: Option<GiftWeapon>,
}

/// A weapon with the owner's own stats instead of rolled ones.
#[derive(Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct GiftWeapon {
    id: u32,
    level: u32,
    attack: u32,
    critical_ratio: u32,
    /// `EPropertyType` and value of each extra line.
    lines: Vec<(u32, u32)>,
}

impl GiftWeapon {
    pub(crate) fn build(&self, catalog: &Catalog) -> Result<NewGear, StoreError> {
        let mut gear = NewGear::level_one_weapon(catalog, self.id)?;
        gear.level = self.level;
        gear.main_stats["attack"] = self.attack.into();
        gear.main_stats["critical_ratio"] = self.critical_ratio.into();
        gear.main_stats["damage_balance"] = 100.into();
        // Tells this weapon from one whose stats went wrong.
        gear.main_stats["gift"] = true.into();
        gear.sub_stats = self
            .lines
            .iter()
            .map(|(kind, value)| serde_json::json!({"property_type": kind, "value": value}))
            .collect();
        Ok(gear)
    }
}

fn sha(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

/// The gift of a trimmed, upper-case code, or `None` for an unknown code.
pub(crate) fn gift(code: &str) -> Option<Gift> {
    open(SEALED, code)
}

fn open(rows: &[u8], code: &str) -> Option<Gift> {
    let mut key = sha(&[SALT, code.as_bytes()]);
    for _ in 0..ROUNDS {
        key = sha(&[&key]);
    }
    let mark = sha(&[&key, b"mark"]);
    let row = rows
        .as_chunks::<ROW>()
        .0
        .iter()
        .find(|row| row.starts_with(&mark))?;
    let mut plain = row[32..].to_vec();
    for (block, bytes) in (0_u8..).zip(plain.chunks_mut(32)) {
        for (byte, pad) in bytes.iter_mut().zip(sha(&[&key, b"gift", &[block]])) {
            *byte ^= pad;
        }
    }
    serde_json::from_slice(&plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sealed with the owner's script from a code that is not one of the real ones.
    static SAMPLE: &[u8] = include_bytes!("easter_eggs_sample.bin");

    #[test]
    fn only_the_right_code_opens_its_gift() {
        let gift_of_sample = Gift {
            items: vec![(101, 7)],
            weapon: Some(GiftWeapon {
                id: 1_401_504,
                level: 9,
                attack: 1,
                critical_ratio: 2,
                lines: vec![(3, 4)],
            }),
        };
        assert_eq!(open(SAMPLE, "SAMPLE"), Some(gift_of_sample));
        assert_eq!(open(SAMPLE, "SAMPLF"), None);
        assert_eq!(gift("SAMPLE"), None);
        assert_eq!(SEALED.len() % ROW, 0);
    }
}
