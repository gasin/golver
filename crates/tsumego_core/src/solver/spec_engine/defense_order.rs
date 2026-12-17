//! Ordering rules for defending placements.
use super::{points, Bits, Board, Child, Grid, Move, Side};

pub(super) fn dame_regions(grid: &Grid, board: Board) -> Bits {
    let empty = grid.on_board & !board.occupied();
    let wall = grid.external_stones(board, empty, Side::Attack);
    dame_regions_matching(grid, board, wall, |_: Bits| true)
}

pub(super) fn target_dame_regions(grid: &Grid, board: Board, goals: Bits, wall: Bits) -> Bits {
    dame_regions_matching(grid, board, wall, |chain| chain & goals != 0)
}

fn dame_regions_matching(grid: &Grid, board: Board, wall: Bits, include_chain: impl Fn(Bits) -> bool) -> Bits {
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
