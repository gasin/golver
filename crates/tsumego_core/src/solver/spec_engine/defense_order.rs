//! Candidate restrictions and ordering rules for defending placements.
use super::{points, Bits, Board, Child, Grid, Move, Side};

pub(super) fn dame_regions(grid: &Grid, board: Board) -> Bits {
    let empty = grid.on_board & !board.occupied();
    let wall = grid.external_stones(board, empty, Side::Attack);
    dame_regions_matching(grid, board, wall, |_: Bits| true)
}

pub(super) fn target_dame_regions(grid: &Grid, board: Board, goals: Bits, wall: Bits) -> Bits {
    dame_regions_matching(grid, board, wall, |chain| chain & goals != 0)
}

/// Empty plays in a one- or two-point pocket of a single target chain.
/// The second point may hold an attacker. Count it even for a capture.
pub(super) fn small_target_eyes(grid: &Grid, board: Board, goals: Bits) -> Bits {
    let defenders = board.stones(Side::Defense);
    let empty = grid.region & !board.occupied();
    let mut remaining = empty;
    let mut eyes = 0;
    while let Some(p) = points(remaining).next() {
        let point = 1 << p;
        remaining &= !point;
        // Check all on-board neighbors, including those beyond the move region.
        let neighbors = grid.edges[p];
        let other = neighbors & !defenders;
        let area = point | other;
        let boundary = if other == 0 {
            neighbors
        } else {
            if !other.is_power_of_two() || other & grid.region == 0 {
                continue;
            }
            let border = (neighbors | grid.edges[other.trailing_zeros() as usize]) & !area;
            if border & !defenders != 0 {
                continue;
            }
            remaining &= !other;
            border
        };
        if boundary == 0 {
            continue;
        }
        let chain = grid.block(boundary.trailing_zeros() as usize, defenders);
        if chain & goals != 0 && boundary & !chain == 0 {
            eyes |= area & empty;
        }
    }
    eyes
}

fn dame_regions_matching(
    grid: &Grid,
    board: Board,
    wall: Bits,
    include_chain: impl Fn(Bits) -> bool,
) -> Bits {
    let empty = grid.on_board & !board.occupied();
    let wall_neighbors = grid.adjacent(wall);
    let defenders = board.stones(Side::Defense);
    let available = empty & grid.region;
    let mut remaining = available & wall_neighbors;
    let mut dame = 0;
    while let Some(point) = points(remaining).next() {
        let area = grid.block(point, available);
        remaining &= !area;
        if area & !wall_neighbors != 0 {
            continue;
        }
        let boundary = grid.adjacent(area) & !area;
        let surrounding_defenders = boundary & defenders;
        if surrounding_defenders == 0 || boundary & !(defenders | wall) != 0 {
            continue;
        }
        let first = surrounding_defenders.trailing_zeros() as usize;
        let chain = grid.block(first, defenders);
        if surrounding_defenders & !chain == 0
            && include_chain(chain)
            && area & !grid.adjacent(chain) == 0
        {
            dame |= area;
        }
    }
    dame
}

pub(super) fn prefer_defensive_progress(grid: &Grid, children: &mut [Child]) {
    if children.len() < 2 {
        return;
    }

    let mut preferences = [0; 128];
    for (rank, child) in children.iter().enumerate() {
        let Move::Play(point) = child.movement else {
            continue;
        };
        let board = child.config.board;
        let targets = grid.connected(child.config.goals, board.stones(Side::Defense));
        let liberties = (grid.adjacent(targets) & !board.occupied()).count_ones() as i32;
        preferences[point] = rank as i32 - 2 * liberties;
    }

    children.sort_by_key(|child| match child.movement {
        Move::Play(point) => preferences[point],
        Move::Pass => i32::MAX,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_eyes_match_full_non_defender_components() {
        // Include split boundaries, intruders, and empty paths leaving XQ.
        let mut grid = Grid::new(3, 3, 511).unwrap();
        for layout in 0..3u32.pow(9) {
            let mut board = Board([0; 2]);
            let mut code = layout;
            for p in 0..9 {
                if code % 3 != 0 {
                    board.0[(code % 3 - 1) as usize] |= 1 << p;
                }
                code /= 3;
            }
            let defenders = board.stones(Side::Defense);
            let empty = grid.on_board & !board.occupied();
            for goals in [defenders, defenders & defenders.wrapping_neg()] {
                let mut rest = grid.on_board & !defenders;
                let mut eyes = 0;
                while let Some(p) = points(rest).next() {
                    let area = grid.block(p, grid.on_board & !defenders);
                    rest &= !area;
                    let boundary = grid.adjacent(area) & !area;
                    if area.count_ones() <= 2
                        && boundary != 0
                        && points(goals).any(|q| boundary & !grid.block(q, defenders) == 0)
                    {
                        eyes |= area;
                    }
                }
                grid.region = grid.on_board;
                assert_eq!(small_target_eyes(&grid, board, goals), eyes & empty);
                grid.region = 0b101_010_101;
                let isolated = eyes & !grid.adjacent(eyes);
                assert_eq!(
                    small_target_eyes(&grid, board, goals),
                    isolated & grid.region & empty
                );
            }
        }
    }

    #[test]
    fn a_dame_region_requires_wall_contact_at_every_point_and_one_defending_chain() {
        // .....
        // XXOO.
        // ..OO.
        // OOOO.
        // .....
        let domain = 0x7fff << 5;
        let grid = Grid::new(5, 5, domain).unwrap();
        let wall = (1 << 5) | (1 << 6);
        let defenders = (0b11 << 7) | (0b11 << 12) | (0b1111 << 15);
        let board = Board([wall, defenders]);
        assert_eq!(dame_regions(&grid, board), 0b11 << 10);

        let wider = Board([wall, defenders & !(1 << 12)]);
        assert_eq!(dame_regions(&grid, wider), 0);

        let split = Board([wall | (1 << 16), defenders & !(1 << 16)]);
        assert_eq!(dame_regions(&grid, split), 0);

        let no_external_liberty = Grid::new(5, 5, domain | 0x1f).unwrap();
        assert_eq!(dame_regions(&no_external_liberty, board), 0);
    }
}
