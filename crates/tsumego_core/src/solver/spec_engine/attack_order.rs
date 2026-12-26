//! Tactical ordering before and after the CNN ranks attacking placements.
use super::{Board, Child, Config, Grid, Move, Side};

pub(super) fn fills_own_eye(grid: &Grid, board: Board, point: usize) -> bool {
    let neighbors = grid.edges[point];
    let stones = board.stones(Side::Attack);
    if neighbors == 0 || neighbors & !stones != 0 {
        return false;
    }
    let chain = grid.block(neighbors.trailing_zeros() as usize, stones);
    let liberties = grid.adjacent(chain) & !board.occupied();
    neighbors & !chain == 0 && liberties & !grid.region == 0
}

pub(super) fn prefer_supported_attacks(grid: &Grid, parent: Config, children: &mut [Child]) {
    if children.len() < 2 {
        return;
    }

    let targets = grid.connected(parent.goals, parent.board.stones(Side::Defense));
    let target_border = grid.adjacent(targets);
    let old_liberties = (target_border & !parent.board.occupied()).count_ones() as i32;
    let wall = grid.walls[Side::Attack as usize];
    let mut preferences = [0; 128];

    for (rank, child) in children.iter().enumerate() {
        let Move::Play(point) = child.movement else {
            continue;
        };
        let placed = 1 << point;
        let board = child.config.board;
        let chain = grid.connected(placed, board.stones(Side::Attack) & !wall.stones);
        let grounded = chain & wall.adjacent != 0;
        let linked = grounded || chain != placed;
        let liberties = grid.adjacent(chain) & !board.occupied();
        let target_liberties = (target_border & !board.occupied()).count_ones() as i32;
        let ko = parent.ban == Some(point as u8) || child.config.ban.is_some();
        // Ko has its own penalty. An immediate reply there costs a threat,
        // unlike a free capture of an ordinary chain in atari.
        let self_atari = !ko && !grounded && liberties.is_power_of_two();

        // A connection to fixed stones provides stronger support than joining
        // a removable chain. One point of preference can move two CNN places.
        let preference = 2 * i32::from(grounded) + i32::from(linked) + old_liberties
            - target_liberties
            - 3 * i32::from(self_atari)
            - i32::from(ko);
        preferences[point] = rank as i32 - 2 * preference;
    }

    children.sort_by_key(|child| match child.movement {
        Move::Play(point) => preferences[point],
        Move::Pass => i32::MAX,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Resources};

    #[test]
    fn a_paid_recapture_demotes_a_suggestion_only_while_ko_is_enabled() {
        let grid = Grid::new(3, 3, (1 << 9) - 1).unwrap();
        let mut child = Child {
            edge_offset: None,
            movement: Move::Play(4),
            node: None,
            config: Config {
                board: Board([
                    (1 << 4) | (1 << 6) | (1 << 8),
                    (1 << 1) | (1 << 3) | (1 << 5),
                ]),
                turn: Side::Defense,
                ban: Some(7),
                goals: 1 << 3,
            },
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        };
        let free_only = Resources {
            pass: true,
            ko: false,
        };
        assert!(!child.can_be_captured_in_reply(&grid, free_only));
        assert!(child.can_be_captured_in_reply(
            &grid,
            Resources {
                ko: true,
                ..free_only
            },
        ));

        child.config.ban = None;
        assert!(child.can_be_captured_in_reply(&grid, free_only));
    }
}
