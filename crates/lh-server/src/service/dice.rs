//! Dice games between players who stand together.
//!
//! The client throws the die itself and reports it with `ThrowDiceReq` once it lies still. When a
//! die that lay still is pushed, the client reports it again with 0 pips, and once more with the
//! new face (`SyncFrameControllerDice.SetStable`). It shows `ThrowDiceResultNotice` as the names of
//! the winners, or that nobody won, and colours the winning dice
//! (`DiceGameSystem.OnDiceGameResultCallback`).
//!
//! `GlobalConfig.DiceDetectionRadius` is the size of one game. Nothing in the client, its data or
//! the Wiki tells how long a game lasts or who wins, so these are the project's own rules, set by
//! the owner on 28/12/2026: throws within five seconds of the first one count together, the most
//! pips win, and equal pips are a draw.
use super::world::SceneEvent;
use crate::fixture::OK;
use lh_domain::scene::SceneRoom;
use lh_proto::{
    commands as cmd,
    pb::{self, throw_dice_result::DiceWonResult},
};
use lh_types::PlayerId;
use prost::Message;
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::sync::broadcast;

pub(super) const GAME_LENGTH: Duration = Duration::from_secs(5);
/// No session has this number, so the result also reaches the player who threw first.
const NO_SESSION: u64 = 0;

pub(super) struct Throw {
    pub player: PlayerId,
    pub name: String,
    pub dice_id: u32,
    /// 0 while the die is moving.
    pub pips: u32,
}

struct Game {
    id: u64,
    room: SceneRoom,
    centre: [f64; 3],
    throws: Vec<Throw>,
}

#[derive(Default)]
struct Games {
    last_id: u64,
    open: Vec<Game>,
}

impl Games {
    /// Adds a report to the game it belongs to. Returns the number of the game if it started one.
    fn add(&mut self, room: SceneRoom, at: [f64; 3], radius: f64, throw: Throw) -> Option<u64> {
        // A die that was pushed stays in its game, wherever it rolls to.
        if let Some(earlier) = self
            .open
            .iter_mut()
            .filter(|game| game.room == room)
            .flat_map(|game| &mut game.throws)
            .find(|earlier| earlier.player == throw.player && earlier.dice_id == throw.dice_id)
        {
            earlier.pips = throw.pips;
            return None;
        }
        if throw.pips == 0 {
            return None;
        }
        if let Some(game) = self
            .open
            .iter_mut()
            .find(|game| game.room == room && distance(game.centre, at) <= radius)
        {
            // Only the first die of a player counts, so throwing more of them is no advantage.
            if game.throws.iter().all(|t| t.player != throw.player) {
                game.throws.push(throw);
            }
            return None;
        }
        self.last_id += 1;
        self.open.push(Game {
            id: self.last_id,
            room,
            centre: at,
            throws: vec![throw],
        });
        Some(self.last_id)
    }

    /// Ends a game. There is no result unless two players have a die that lies still.
    fn close(&mut self, id: u64) -> Option<pb::ThrowDiceResultNotice> {
        let index = self.open.iter().position(|game| game.id == id)?;
        let mut throws = self.open.swap_remove(index).throws;
        throws.retain(|throw| throw.pips != 0);
        if throws.len() < 2 {
            return None;
        }
        let best = throws.iter().map(|throw| throw.pips).max()?;
        let leaders = throws.iter().filter(|throw| throw.pips == best).count();
        let result_lst = throws
            .into_iter()
            .map(|throw| {
                let result = match (throw.pips == best, leaders) {
                    (false, _) => DiceWonResult::Loss,
                    (true, 1) => DiceWonResult::Win,
                    (true, _) => DiceWonResult::Draw,
                };
                pb::ThrowDiceResult {
                    dice_id: throw.dice_id,
                    pips: throw.pips,
                    player_name: throw.name,
                    won_result: result as i32,
                    player_id: throw.player.0,
                }
            })
            .collect();
        Some(pb::ThrowDiceResultNotice {
            status: OK,
            zone_result_lst: vec![pb::ThrowDiceResultListByZone { result_lst }],
        })
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// The dice games of every room.
#[derive(Clone, Default)]
pub(super) struct DiceTable(Arc<Mutex<Games>>);

impl DiceTable {
    pub(super) fn report(
        &self,
        events: &broadcast::Sender<SceneEvent>,
        room: SceneRoom,
        at: [f64; 3],
        radius: f64,
        throw: Throw,
    ) {
        let Some(id) = self.lock().add(room, at, radius, throw) else {
            return;
        };
        // The game ends on its own, even if the player who started it has left.
        let (table, events) = (self.clone(), events.clone());
        tokio::spawn(async move {
            tokio::time::sleep(GAME_LENGTH).await;
            let Some(result) = table.lock().close(id) else {
                return;
            };
            let _ = events.send(SceneEvent {
                origin: NO_SESSION,
                room,
                message: cmd::THROW_DICE_RESULT_NOTICE,
                body: result.encode_to_vec(),
                exclude_player: None,
            });
        });
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Games> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: SceneRoom = SceneRoom {
        scene_id: 9999,
        channel_id: 1,
        channel_label: 1,
        garden_owner: None,
    };

    fn throw(player: u32, dice_id: u32, pips: u32) -> Throw {
        Throw {
            player: PlayerId(player),
            name: format!("p{player}"),
            dice_id,
            pips,
        }
    }

    fn results(games: &mut Games, id: u64) -> Option<Vec<(u32, u32, DiceWonResult)>> {
        let mut zones = games.close(id)?.zone_result_lst;
        assert_eq!(zones.len(), 1);
        let list = zones.remove(0).result_lst;
        let rows = list.iter().map(|r| (r.player_id, r.pips, r.won_result()));
        Some(rows.collect())
    }

    #[test]
    fn the_most_pips_win_and_equal_pips_draw() {
        use DiceWonResult::{Draw, Loss, Win};
        for (pips, expected) in [
            ([3, 5, 2], [Loss, Win, Loss]),
            ([5, 5, 2], [Draw, Draw, Loss]),
            ([4, 4, 4], [Draw, Draw, Draw]),
        ] {
            let mut games = Games::default();
            let id = games.add(ROOM, [0.; 3], 10., throw(1, 7, pips[0])).unwrap();
            for (player, pips) in [(2, pips[1]), (3, pips[2])] {
                assert!(
                    games
                        .add(ROOM, [6., 0., 8.], 10., throw(player, 7, pips))
                        .is_none()
                );
            }
            let rows = results(&mut games, id).unwrap();
            assert_eq!(rows.iter().map(|r| r.2).collect::<Vec<_>>(), expected);
            assert!(results(&mut games, id).is_none(), "a game ends once");
        }
    }

    #[test]
    fn far_dice_other_rooms_and_lonely_players_do_not_share_a_game() {
        let mut games = Games::default();
        let near = games.add(ROOM, [0.; 3], 10., throw(1, 1, 6)).unwrap();
        let far = games.add(ROOM, [10.1, 0., 0.], 10., throw(2, 1, 6));
        let other = SceneRoom {
            channel_id: 2,
            ..ROOM
        };
        let elsewhere = games.add(other, [0.; 3], 10., throw(3, 1, 6));
        for id in [near, far.unwrap(), elsewhere.unwrap()] {
            assert!(results(&mut games, id).is_none());
        }
        assert!(games.open.is_empty());
    }

    #[test]
    fn a_pushed_die_counts_with_its_new_face_and_a_second_die_does_not() {
        let mut games = Games::default();
        // A die that is still moving starts nothing.
        assert!(games.add(ROOM, [0.; 3], 10., throw(1, 1, 0)).is_none());
        let id = games.add(ROOM, [0.; 3], 10., throw(1, 1, 6)).unwrap();
        for report in [
            throw(2, 1, 4),
            throw(1, 1, 0),
            throw(1, 1, 2),
            throw(1, 2, 6),
        ] {
            assert!(games.add(ROOM, [1.; 3], 10., report).is_none());
        }
        let rows = results(&mut games, id).unwrap();
        assert_eq!(
            rows,
            [(1, 2, DiceWonResult::Loss), (2, 4, DiceWonResult::Win)]
        );

        // Still moving at the end: only one die is left, so nobody plays against it.
        let id = games.add(ROOM, [0.; 3], 10., throw(1, 3, 6)).unwrap();
        games.add(ROOM, [0.; 3], 10., throw(2, 3, 4));
        games.add(ROOM, [0.; 3], 10., throw(2, 3, 0));
        assert!(results(&mut games, id).is_none());
    }
}
