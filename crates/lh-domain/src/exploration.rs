use crate::DomainError;
use lh_types::ChallengeDurationMs;

pub const GOMOKU_SIZE: usize = 15;
pub const GOMOKU_BOARD_LEN: usize = GOMOKU_SIZE * GOMOKU_SIZE;

pub fn compute_challenge_stars(duration: ChallengeDurationMs, timers_sec: [u32; 3]) -> u32 {
    let ms = u64::from(duration.wire());
    if ms == 0 {
        return 0;
    }
    if ms <= u64::from(timers_sec[2]) * 1_000 {
        3
    } else if ms <= u64::from(timers_sec[1]) * 1_000 {
        2
    } else if ms <= u64::from(timers_sec[0]) * 1_000_000 {
        // Retail get_Star uses a different multiplier for the final band.
        1
    } else {
        0
    }
}

#[cfg(test)]
#[test]
fn challenge_star_boundaries_match_native() {
    let timers = [50, 10, 5];
    for (ms, stars) in [
        (0, 0),
        (2126, 3),
        (4999, 3),
        (5000, 3),
        (5001, 2),
        (9999, 2),
        (10000, 2),
        (10001, 1),
        (50_000_000, 1),
        (50_000_001, 0),
    ] {
        assert_eq!(
            compute_challenge_stars(ChallengeDurationMs::from_wire(ms), timers),
            stars
        );
    }
}

pub fn validate_gather_limit(used: u32, cap: u32) -> Result<u32, DomainError> {
    if cap == 0 || used >= cap {
        return Err(DomainError::LimitReached);
    }
    Ok(used + 1)
}

pub fn validate_moon_spot_pos(pos: [f32; 3], rot: [f32; 3]) -> Result<(), DomainError> {
    if pos
        .into_iter()
        .chain(rot)
        .any(|v| !v.is_finite() || v.abs() > 100_000.0)
    {
        return Err(DomainError::Placement);
    }
    Ok(())
}

pub fn check_gomoku_win(
    board: &[i32],
    player: i32,
    last_row: i32,
    last_col: i32,
) -> Result<bool, DomainError> {
    if (player != 1 && player != 2) || board.len() != GOMOKU_BOARD_LEN {
        return Err(DomainError::InvalidInput);
    }
    if !(0..GOMOKU_SIZE as i32).contains(&last_row) || !(0..GOMOKU_SIZE as i32).contains(&last_col)
    {
        return Err(DomainError::InvalidInput);
    }
    if board
        .iter()
        .any(|&cell| cell != 0 && cell != 1 && cell != 2)
    {
        return Err(DomainError::InvalidInput);
    }
    let r0 = last_row as usize;
    let c0 = last_col as usize;
    if board[r0 * GOMOKU_SIZE + c0] != player {
        return Ok(false);
    }
    for (dr, dc) in [(0_isize, 1_isize), (1, 0), (1, 1), (1, -1)] {
        let mut run = 1_usize;
        for dir in [-1_isize, 1_isize] {
            let mut step = 1_isize;
            loop {
                let nr = r0 as isize + dr * dir * step;
                let nc = c0 as isize + dc * dir * step;
                if !(0..GOMOKU_SIZE as isize).contains(&nr)
                    || !(0..GOMOKU_SIZE as isize).contains(&nc)
                {
                    break;
                }
                if board[nr as usize * GOMOKU_SIZE + nc as usize] == player {
                    run += 1;
                    step += 1;
                } else {
                    break;
                }
            }
        }
        if run >= 5 {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gomoku_and_gather_rules() {
        let mut board = vec![0_i32; GOMOKU_BOARD_LEN];
        for c in 2..=6 {
            board[4 * GOMOKU_SIZE + c] = 1;
        }
        assert!(check_gomoku_win(&board, 1, 4, 6).unwrap());
        assert!(!check_gomoku_win(&board, 1, 0, 0).unwrap());
        assert!(check_gomoku_win(&[0; 10], 1, 0, 0).is_err());

        assert_eq!(validate_gather_limit(0, 15).unwrap(), 1);
        assert_eq!(
            validate_gather_limit(15, 15),
            Err(DomainError::LimitReached)
        );
        assert_eq!(
            compute_challenge_stars(ChallengeDurationMs::from_wire(30_000), [90, 40, 35]),
            3
        );
    }
}
