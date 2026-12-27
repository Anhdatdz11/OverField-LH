//! Local rule for taking gear apart.

/// Top-quality module and weapon chips (`模块驱动IV`, `武装驱动IV`).
const GOLD_GEAR_CHIPS: [u32; 2] = [260, 280];

/// Dismantling follows the catalog, except that gold gear always returns its top chip. The catalog
/// rate of 5% belongs to the late game version, whose other sources of these chips are gone here.
pub fn disassemble_drop(drop: lh_catalog::DisassembleDrop) -> lh_catalog::DisassembleDrop {
    if GOLD_GEAR_CHIPS.contains(&drop.item_id) {
        lh_catalog::DisassembleDrop {
            rate_bps: 10_000,
            ..drop
        }
    } else {
        drop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_gold_chips_are_guaranteed() {
        let drop = |item_id| {
            disassemble_drop(lh_catalog::DisassembleDrop {
                item_id,
                min: 1,
                max: 1,
                rate_bps: 500,
            })
            .rate_bps
        };
        assert_eq!([260, 280].map(drop), [10_000; 2]);
        assert_eq!([250, 252, 272, 205].map(drop), [500; 4]);
    }
}
