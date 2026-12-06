use super::{points, Bits, Board, Grid, Side};

impl Grid {
    /// The attacker can kill the enclosed chain, even if the defender plays first.
    pub(super) fn enclosed_dead(&self, board: Board) -> bool {
        let attackers = board.stones(Side::Attack);
        let target = board.stones(Side::Defense);
        let touching = self.adjacent(target);
        let empty = self.on_board & !board.occupied();
        let liberties = touching & empty;
        if liberties == 0
            || liberties & !self.region != 0
            || target & self.walls[Side::Defense as usize].stones != 0
        {
            return false;
        }
        let outside = self.external_stones(board, empty, Side::Attack);
        let next_to_outside = self.adjacent(outside);
        if liberties & next_to_outside == 0
            || self.block(target.trailing_zeros() as usize, target) != target
        {
            return false;
        }

        // Include every capturable attacking stone, even away from the target.
        // These stones are allowed only inside a pocket bounded by the defender.
        let intruders = attackers & !outside;
        let interior = empty | intruders;
        let mut remaining = liberties | intruders;
        let mut has_eye = false;
        while let Some(point) = points(remaining).next() {
            let area = self.block(point, interior);
            let border = self.adjacent(area) & !(area | target);
            if area & !self.region != 0 {
                return false;
            }
            if border == 0 {
                if has_eye
                    || area & !touching != 0
                    || !self.enclosed_eye_is_dead(area, area & intruders)
                {
                    return false;
                }
                has_eye = true;
            } else if area & (intruders | !next_to_outside) != 0 {
                return false;
            }
            remaining &= !area;
        }

        // Defense cannot move the permanent boundary. Any remaining dame
        // still touches the wall, so filling them with attack stones is legal.
        // The attacker can reduce the pocket to at most two adjacent points
        // and fill the remaining liberties to capture the target.
        true
    }

    fn enclosed_eye_is_dead(&self, area: Bits, attackers: Bits) -> bool {
        match area.count_ones() {
            1 | 2 => true,
            3 => points(attackers).any(|p| (self.edges[p] & area).count_ones() == 2),
            4 => {
                let square = points(area).all(|p| (self.edges[p] & area).count_ones() == 2);
                if square {
                    // Diagonal attackers may both be captured at once, leaving two eyes.
                    attackers.count_ones() != 2 || self.adjacent(attackers) & attackers != 0
                } else {
                    // In a T, a defensive play at an empty arm leaves a three-point
                    // pocket with the attacking center still on the board.
                    points(attackers).any(|p| {
                        let neighbors = self.edges[p] & area;
                        neighbors.count_ones() == 3 && (neighbors & !attackers).count_ones() >= 2
                    })
                }
            }
            _ => false,
        }
    }

    /// The target cannot reach an outside liberty or leave even one eye.
    pub(super) fn has_closed_eyeless_target(&self, board: Board, goals: Bits) -> bool {
        let Some(goal) = points(goals).next() else {
            return false;
        };
        let defenders = board.stones(Side::Defense);
        let target = self.block(goal, defenders);
        let empty = self.on_board & !board.occupied();
        if goals & !target != 0 || self.adjacent(target) & empty & !self.region != 0 {
            return false;
        }

        // Treat all removable stones outside the target as playable space.
        // Conservatively allow any unanchored point outside the move area to
        // become an outside liberty, even if a stone currently occupies it.
        let attack_wall = self.external_stones(board, empty, Side::Attack);
        let reachable = self.connected(target, self.region & !attack_wall);
        let outside = self.adjacent(reachable) & !(self.region | target | attack_wall);
        if outside != 0 || reachable & self.external_stones(board, empty, Side::Defense) != 0 {
            return false;
        }

        // Leaving one point unfilled also covers larger eyes: keep a leaf of
        // a spanning tree of the eye attached to the chain, and fill the rest.
        // An articulation point needed to join its own boundary is a false eye.
        let candidates = reachable & !(target | self.adjacent(attack_wall));
        !points(candidates).any(|point| {
            let filled = self.connected(target, reachable & !(1 << point));
            self.edges[point] & !filled == 0
        })
    }

    fn external_stones(&self, board: Board, empty: Bits, side: Side) -> Bits {
        let stones = board.stones(side);
        let anchored = self.walls[side as usize].stones;
        self.connected(
            anchored | (self.adjacent(empty & !self.region) & stones),
            stones,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{
        BoardBuilder, Config, Ending, Epoch, Inspection, Position, ReplyOrder, Search, Value,
    };
    use std::collections::HashSet;

    fn surrounded_target() -> Config {
        let mut wall = 0;
        let mut target = 0;
        for y in 1..=5 {
            for x in 1..=6 {
                let point = y * 8 + x;
                if x == 1 || x == 6 || y == 1 || y == 5 {
                    wall |= 1 << point;
                } else if ![18, 27, 28].contains(&point) {
                    target |= 1 << point;
                }
            }
        }
        Config {
            board: Board([wall, target]),
            turn: Side::Attack,
            ban: None,
            goals: 1 << 19,
        }
    }

    fn target_with_eye(width: usize, eye: Bits, intruders: Bits) -> (Grid, Config) {
        let mut wall = 0;
        let mut target = 0;
        let dame = 1 << (2 * width + 2);
        for y in 1..=6 {
            for x in 1..=width - 2 {
                let point = 1 << (y * width + x);
                if x == 1 || x == width - 2 || y == 1 || y == 6 {
                    wall |= point;
                } else if point & (eye | dame) == 0 {
                    target |= point;
                }
            }
        }
        let config = Config {
            board: Board([wall | intruders, target]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << (2 * width + 3),
        };
        let mut grid = Grid::new(width, 8, eye | dame).unwrap();
        grid.validate(config.board, config.goals).unwrap();
        grid.anchor_walls(config.board, config.goals);
        (grid, config)
    }

    fn assert_defense_cannot_live(grid: &Grid, config: Config) {
        let mut search = Search::new(grid.clone(), 100_000, true, true);
        let mut pending = vec![config.board];
        let mut visited = HashSet::new();
        while let Some(board) = pending.pop() {
            if visited.insert(board) {
                assert_eq!(search.evaluate_board_life(board, config.goals), Ok(None));
                let plays = points(grid.region & !board.occupied())
                    .filter_map(|point| grid.place(board, Side::Defense, point));
                pending.extend(plays);
            }
        }
        assert!(visited.len() > 1);
    }

    #[test]
    fn a_straight_or_bent_three_point_eye_with_an_attacking_center_is_dead() {
        let center = 1 << 31;
        let first_endpoint = 1 << 30;
        for last_endpoint in [1 << 32, 1 << 40] {
            let eye = center | first_endpoint | last_endpoint;
            for intruders in [center, center | first_endpoint] {
                let (grid, config) = target_with_eye(9, eye, intruders);
                assert!(grid.enclosed_dead(config.board));
                assert_defense_cannot_live(&grid, config);
                let mut search = Search::new(grid, 100, true, true);
                for turn in [Side::Attack, Side::Defense] {
                    assert_eq!(
                        search.board_end(Config { turn, ..config }, true),
                        Ok(Some(Side::Attack))
                    );
                }
            }
        }
    }

    #[test]
    fn an_open_three_point_eye_center_can_be_split_into_two_eyes() {
        let first_endpoint = 1 << 30;
        for last_endpoint in [1 << 32, 1 << 40] {
            let eye = first_endpoint | (1 << 31) | last_endpoint;
            for intruders in [0, first_endpoint, first_endpoint | last_endpoint] {
                let (grid, config) = target_with_eye(9, eye, intruders);
                assert!(!grid.enclosed_dead(config.board));
                let split = grid.place(config.board, Side::Defense, 31).unwrap();
                let mut search = Search::new(grid, 100, true, true);
                assert_eq!(
                    search.evaluate_board_life(split, config.goals),
                    Ok(Some(Side::Defense))
                );
            }
        }
    }

    #[test]
    fn an_empty_square_requires_unanswered_defensive_moves_to_make_two_eyes() {
        let eye = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
        let (grid, config) = target_with_eye(10, eye, 0);
        assert!(grid.enclosed_dead(config.board));
        let first = grid.place(config.board, Side::Defense, 33).unwrap();
        let two_eyes = grid.place(first, Side::Defense, 44).unwrap();
        let reply = grid.place(first, Side::Attack, 44).unwrap();
        assert!(grid.enclosed_dead(reply));
        let mut search = Search::new(grid, 100, true, true);
        assert_eq!(
            search.evaluate_board_life(two_eyes, config.goals),
            Ok(Some(Side::Defense))
        );
        for turn in [Side::Attack, Side::Defense] {
            assert_eq!(
                search.board_end(Config { turn, ..config }, true),
                Ok(Some(Side::Attack))
            );
        }
    }

    #[test]
    fn a_four_point_t_with_an_attacking_center_and_two_empty_arms_is_dead() {
        let center = 1 << 34;
        let eye = (1 << 33) | center | (1 << 35) | (1 << 44);
        for intruders in [center, center | (1 << 44)] {
            let (grid, config) = target_with_eye(10, eye, intruders);
            assert!(grid.enclosed_dead(config.board));
            let next = grid.place(config.board, Side::Defense, 33).unwrap();
            assert!(grid.enclosed_dead(next));
        }
    }

    #[test]
    fn diagonal_attackers_in_a_square_and_an_attacked_straight_four_can_live() {
        let square = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
        let straight = (1 << 33) | (1 << 34) | (1 << 35) | (1 << 36);
        for (eye, intruders, first, second) in [
            (square, (1 << 33) | (1 << 44), 34, 43),
            (straight, 1 << 34, 35, 33),
        ] {
            let (grid, config) = target_with_eye(10, eye, intruders);
            assert!(!grid.enclosed_dead(config.board));
            let first = grid.place(config.board, Side::Defense, first).unwrap();
            let reply = grid.place(first, Side::Attack, 22).unwrap();
            let two_eyes = grid.place(reply, Side::Defense, second).unwrap();
            let mut search = Search::new(grid, 100, true, true);
            assert_eq!(
                search.evaluate_board_life(two_eyes, config.goals),
                Ok(Some(Side::Defense))
            );
        }
    }

    fn corner_false_eye() -> Config {
        Config {
            board: Board([
                (1 << 2) | (1 << 5) | (1 << 6) | (1 << 10) | (1 << 12) | (1 << 13),
                (1 << 1) | (1 << 4) | (1 << 8),
            ]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 4,
        }
    }

    #[test]
    fn a_corner_false_eye_and_a_dame_are_board_death() {
        let config = corner_false_eye();
        let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 9)).unwrap();
        grid.validate(config.board, config.goals).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_dead(config.board));
        assert!(grid.has_closed_eyeless_target(config.board, config.goals));

        let captured_rim = grid.place(config.board, Side::Attack, 0).unwrap();
        assert!(grid.has_closed_eyeless_target(captured_rim, config.goals));

        for turn in [Side::Attack, Side::Defense] {
            let config = Config { turn, ..config };
            let mut search = Search::new(grid.clone(), 100, true, true);
            let mut graph = BoardBuilder::new(&mut search, config, true).unwrap();
            graph.expand(&mut search, 0).unwrap();
            assert_eq!(graph.nodes[0].terminal(), Some(Side::Attack));
            assert!(graph.nodes[0].edges().is_empty());
        }
        assert_defense_cannot_live(&grid, config);
    }

    #[test]
    fn a_corner_false_eye_can_be_repaired_by_connecting_around_it() {
        let mut config = corner_false_eye();
        config.board.0[Side::Attack as usize] &= !(1 << 5);
        let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 5) | (1 << 9)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.has_closed_eyeless_target(config.board, config.goals));
    }

    #[test]
    fn an_outside_defender_reachable_through_the_false_eye_can_live() {
        let mut config = corner_false_eye();
        config.board.0[Side::Attack as usize] &= !(1 << 2);
        let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 9)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.has_closed_eyeless_target(config.board, config.goals));
    }

    #[test]
    fn an_eye_beyond_the_current_liberties_is_still_possible() {
        let mut wall = 0;
        let mut region = 0;
        for y in 1..=5 {
            for x in 1..=5 {
                let point = 1 << (y * 7 + x);
                if x == 1 || x == 5 || y == 1 || y == 5 {
                    wall |= point;
                } else {
                    region |= point;
                }
            }
        }
        let target = 1 << 16;
        let board = Board([wall, target]);
        let mut grid = Grid::new(7, 7, region).unwrap();
        grid.anchor_walls(board, target);
        assert_eq!(grid.adjacent(target) & (1 << 24), 0);
        assert!(!grid.has_closed_eyeless_target(board, target));
    }

    #[test]
    fn the_enclosure_is_a_board_terminal_for_either_turn_and_ko_ban() {
        let config = surrounded_target();
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        for turn in [Side::Attack, Side::Defense] {
            for ban in [None, Some(18), Some(27)] {
                let config = Config {
                    turn,
                    ban,
                    ..config
                };
                let mut search = Search::new(grid.clone(), 100_000, true, true);
                assert_eq!(search.board_end(config, true), Ok(Some(Side::Attack)));
                let position = Position::root(config);
                let mut epoch = Epoch::default();
                epoch.push(position, None);
                assert!(matches!(
                    search.inspect(position, &epoch),
                    Ok(Inspection::Finish(Ending::Board(Value::Dead)))
                ));
                let mut graph = BoardBuilder::new(&mut search, config, true).unwrap();
                graph.expand(&mut search, 0).unwrap();
                assert_eq!(graph.nodes[0].terminal(), Some(Side::Attack));
                assert!(graph.nodes[0].edges().is_empty());
            }
        }
        assert_defense_cannot_live(&grid, config);
    }

    #[test]
    fn a_capturable_attacker_inside_the_eye_is_allowed() {
        let mut config = surrounded_target();
        config.board.0[Side::Attack as usize] |= 1 << 27;
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.validate(config.board, config.goals).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(grid.enclosed_dead(config.board));
        assert_defense_cannot_live(&grid, config);
    }

    #[test]
    fn a_capturable_attacker_away_from_the_target_is_excluded() {
        let mut config = surrounded_target();
        let corner = 1 | (1 << 1) | (1 << 8);
        let mut grid = Grid::new(8, 7, corner | (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(grid.enclosed_dead(config.board));

        config.board.0[Side::Attack as usize] |= 1;
        grid.validate(config.board, config.goals).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_dead(config.board));
    }

    #[test]
    fn an_empty_region_reaching_an_outside_point_is_excluded() {
        let mut config = surrounded_target();
        config.board.0[Side::Attack as usize] &= !(1 << 17);
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_dead(config.board));
    }

    #[test]
    fn a_region_with_an_empty_point_not_touching_the_wall_is_excluded() {
        let mut config = surrounded_target();
        config.board.0[Side::Defense as usize] &= !(1 << 26);
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 26) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_dead(config.board));
    }

    #[test]
    fn a_capturable_attacker_can_open_an_escape_despite_the_dame() {
        let mut grid = Grid::new(4, 4, (1 << 0) | (1 << 1) | (1 << 8)).unwrap();
        let config = Config {
            board: Board([(1 << 0) | (1 << 5) | (1 << 9) | (1 << 12), 1 << 4]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 4,
        };
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_dead(config.board));
        let mut search = Search::new(grid, 100_000, true, true);
        let value = search.value(
            Position::root(config),
            &mut Epoch::default(),
            &mut ReplyOrder::default(),
            None,
            None,
        );
        assert_eq!(value, Ok(Value::Alive));
    }
}
