//! Heuristic eye potential for ordinary move ordering.
use super::{points, Bits, Board, Child, Config, Grid, Move, Side};

pub(super) struct EyeOrder {
    edge_support: [u8; 128],
}

impl EyeOrder {
    pub(super) fn new(grid: &Grid, origin: [usize; 2], board_size: [usize; 2]) -> Self {
        let mut edge_support = [0; 128];
        for (point, support) in edge_support[..grid.edges.len()].iter_mut().enumerate() {
            let x = origin[0] + point % grid.width;
            let y = origin[1] + point / grid.width;
            // An empty margin can be trimmed without creating a physical board edge.
            *support = u8::from(x == 0)
                + u8::from(x + 1 == board_size[0])
                + u8::from(y == 0)
                + u8::from(y + 1 == board_size[1]);
        }
        Self { edge_support }
    }

    pub(super) fn prefer(&self, grid: &Grid, parent: Config, children: &mut [Child]) {
        if children.len() < 2 {
            return;
        }

        let defense = grid.connected(parent.goals, parent.board.stones(Side::Defense));
        let mut keys = [0; 128];
        for (rank, child) in children.iter().enumerate() {
            let Move::Play(point) = child.movement else {
                continue;
            };
            let board = child.config.board;
            // As long as all goals survive, an attacking move leaves the target chains intact.
            let target = if parent.turn == Side::Attack && child.config.goals == parent.goals {
                defense
            } else {
                grid.connected(child.config.goals, board.stones(Side::Defense))
            };
            keys[point] = 2 * rank as i32
                - i32::from(parent.turn.sign()) * self.potential(grid, board, target);
        }
        children.sort_by_key(|child| match child.movement {
            Move::Play(point) => keys[point],
            Move::Pass => i32::MAX,
        });
    }

    fn potential(&self, grid: &Grid, board: Board, target: Bits) -> i32 {
        let empty = grid.on_board & !board.occupied();
        let attack = board.stones(Side::Attack);
        let wall = grid.external_stones(board, empty, Side::Attack);
        let defense = board.stones(Side::Defense);
        // The score can use eyes outside the move area. To acquire support from
        // a separate chain, the target would still need a route through legal points.
        let supporting = if target == defense {
            target
        } else {
            grid.connected(target, (grid.region | defense) & !wall) & defense
        };
        let mut candidates = grid.adjacent(supporting) & empty & !grid.adjacent(wall);
        let west = (attack & grid.has_west) >> 1;
        let east = (attack & grid.has_east) << 1;
        let north = (west | east) >> grid.width;
        let south = (west | east) << grid.width;
        let hostile_diagonal = north | south;
        let two_hostile_diagonals =
            (north & south) | ((west & east) >> grid.width) | ((west & east) << grid.width);

        let (mut best, mut second) = (0, 0);
        while let Some(point) = points(candidates).next() {
            let pocket = grid.block(point, candidates);
            candidates &= !pocket;
            // Nearby points in one potential eye space contribute only once.
            let mut strongest = 0;
            for point in points(pocket) {
                let neighbors = grid.edges[point];
                let edge = i32::from(self.edge_support[point]);
                let bad_diagonals = if edge != 0 {
                    hostile_diagonal
                } else {
                    two_hostile_diagonals
                };
                let supports = edge + (neighbors & supporting).count_ones() as i32;
                let attacks = (neighbors & attack).count_ones() as i32;
                let diagonal_penalty = i32::from(bad_diagonals & (1 << point) != 0);
                let connection_penalty = i32::from(neighbors & target == 0);
                let score = 2 * (supports - 1 - attacks - diagonal_penalty - connection_penalty);
                strongest = strongest.max(score);
            }
            second = second.max(strongest.min(best));
            best = best.max(strongest);
        }
        best + 2 * second
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separated_eyes_score_more_than_two_points_in_one_eye_space() {
        let grid = Grid::new(5, 3, (1 << 15) - 1).unwrap();
        let all = (1 << 15) - 1;
        let order = EyeOrder::new(&grid, [0, 0], [5, 3]);
        let separate = all ^ (1 << 6) ^ (1 << 8);
        let connected = all ^ (1 << 6) ^ (1 << 7);
        assert_eq!(order.potential(&grid, Board([0, separate]), separate), 18);
        assert_eq!(order.potential(&grid, Board([0, connected]), connected), 4);
    }

    #[test]
    fn hostile_diagonal_weakens_a_corner_and_an_external_wall_blocks_an_eye() {
        let target = (1 << 1) | (1 << 4);
        let grid = Grid::new(4, 4, target | 1).unwrap();
        let order = EyeOrder::new(&grid, [0, 0], [4, 4]);
        let clear = order.potential(&grid, Board([0, target]), target);
        let hostile = order.potential(&grid, Board([1 << 5, target]), target);
        assert_eq!(clear, 10);
        assert_eq!(hostile, 4);

        let target = 1 << 1;
        assert_eq!(order.potential(&grid, Board([0, target]), target), 8);
        assert_eq!(order.potential(&grid, Board([1 << 4, target]), target), 2);
    }

    #[test]
    fn counts_an_eye_outside_the_move_area() {
        let target = 0x1ff ^ (1 << 4);
        let grid = Grid::new(3, 3, target).unwrap();
        let order = EyeOrder::new(&grid, [0, 0], [3, 3]);
        assert_eq!(order.potential(&grid, Board([0, target]), target), 6);
    }

    #[test]
    fn separate_stones_contribute_if_the_target_can_reach_them() {
        let target = 1 << 8;
        let board = Board([0, target | (1 << 1) | (1 << 5) | (1 << 6)]);
        let open = Grid::new(5, 5, 1 << 7).unwrap();
        let closed = Grid::new(5, 5, 0).unwrap();
        let order = EyeOrder::new(&open, [0, 0], [5, 5]);
        assert!(order.potential(&open, board, target) > order.potential(&closed, board, target));
    }

    #[test]
    fn trimming_an_empty_margin_does_not_add_edge_support() {
        let target = (1 << 1) | (1 << 4);
        let grid = Grid::new(4, 4, target | 1).unwrap();
        let order = EyeOrder::new(&grid, [2, 2], [9, 9]);
        assert_eq!(order.potential(&grid, Board([0, target]), target), 6);
    }
}
