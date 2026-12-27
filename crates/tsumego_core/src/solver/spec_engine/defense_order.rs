//! Dame for both sides, defensive move restrictions and ordering.
use super::{points, Bits, Board, Child, Grid, Move, Side};

/// Evaluate the full move area before intersecting with the search candidates.
/// A point is shared when it touches both this chain and the attacking wall.
fn for_each_dame_chain(
    grid: &Grid,
    board: Board,
    wall: Bits,
    goals: Bits,
    candidates: Bits,
    mut visit: impl FnMut(Bits, Bits, Bits),
) {
    let available = grid.region & !board.occupied() & grid.adjacent(wall);
    let defenders = board.stones(Side::Defense);
    let mut remaining = grid.adjacent(available & candidates) & defenders;
    while let Some(point) = points(remaining).next() {
        let chain = grid.block(point, defenders);
        remaining &= !chain;
        let shared = available & grid.adjacent(chain);
        let outside = grid.on_board & !(chain | wall | shared);
        let exposed = shared & grid.adjacent(outside);
        // All chains qualify for whole-region dame. Only the sole target
        // gets the point test. Merged chains can carry several markers.
        let sole_target = goals != 0 && goals & !chain == 0;
        let excluded = if exposed != 0 && !sole_target {
            grid.connected(exposed, shared)
        } else {
            exposed
        };
        let dame = shared & !excluded;
        if dame & candidates != 0 {
            // A wall reply may also affect points beyond the adjacent seeds.
            visit(dame, shared & excluded, chain);
        }
    }
}

/// Defense cannot fill dame in the reduced search, even on unmarked chains.
pub(super) fn defensive_dame(
    grid: &Grid,
    board: Board,
    wall: Bits,
    goals: Bits,
    region: Bits,
) -> Bits {
    let mut omitted = 0;
    for_each_dame_chain(grid, board, wall, goals, region, |dame, _, _| {
        omitted |= dame & region
    });
    omitted
}

/// Keep the first dame only when no other wall liberty of this chain survives.
pub(super) fn redundant_attack_dame(
    grid: &Grid,
    board: Board,
    wall: Bits,
    goals: Bits,
    region: Bits,
) -> Bits {
    let mut omitted = 0;
    for_each_dame_chain(grid, board, wall, goals, region, |dame, other, _| {
        let dame = dame & region;
        let other = other & region;
        omitted |= if other == 0 { dame & (dame - 1) } else { dame };
    });
    omitted
}

/// Additional defensive omissions after the single-exit cases. Candidates
/// already exclude all current dame. The reply itself need not be a candidate.
#[cfg(feature = "wall-dame-areas")]
pub(super) fn new_wall_dame(
    grid: &Grid,
    c: super::Config,
    wall: Bits,
    kept: Bits,
    region: Bits,
) -> Bits {
    debug_assert!(c.turn == Side::Defense && c.ban.is_none());
    let board = c.board;
    let white = board.stones(Side::Defense);
    let mutable = board.stones(Side::Attack) & !wall;
    let empty = grid.region & !board.occupied();
    let near = empty & grid.adjacent(white);
    let mut pending = kept & near;
    if pending == 0 {
        return 0;
    }
    // A new component touches y or an attacker newly connected to y.
    // A singleton touching y was already tested by wall_dame_omissions.
    let pairs = near & grid.adjacent(near);
    let replies = region & empty & grid.adjacent(wall) & grid.adjacent(pairs | mutable);
    let mut omitted = 0;
    for y in points(replies) {
        let bit = 1 << y;
        let joined = grid.connected(bit, mutable) & mutable;
        let seeds = (grid.edges[y] & pairs | grid.adjacent(joined) & near) & !bit;
        if seeds == 0 {
            continue;
        }
        let mut first = board;
        first.0[Side::Attack as usize] |= bit;
        let mut found = 0;
        // Expand complete shared regions from the affected chains. Retain D1's
        // full-region test for unmarked chains, never the sole-target shortcut.
        for_each_dame_chain(
            grid,
            first,
            wall | bit | joined,
            c.goals,
            seeds,
            |dame, _, chain| {
                if chain & c.goals == 0 {
                    let liberties = grid.adjacent(chain) & !first.occupied();
                    if !liberties.is_power_of_two() {
                        found |= dame & pending;
                    }
                }
            },
        );
        // Reject replies capturing old defenders. Any mutable attacker
        // bordering a found area has liberty y before the reply, so x
        // captures nothing and both orders leave identical stones.
        if found != 0 && grid.place(board, Side::Attack, y) == Some(first) {
            omitted |= found;
            pending &= !found;
            if pending == 0 {
                break;
            }
        }
    }
    omitted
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

    #[cfg(feature = "wall-dame-areas")]
    #[test]
    fn a_distant_dame_can_appear_when_an_attacker_joins_the_wall() {
        // The top row is outside. y connects all three B stones to #.
        // ....
        // #...
        // yBBB
        // Q.Wx
        let mut grid = Grid::new(4, 4, 0xfff0).unwrap();
        let board = Board([(1 << 4) | (7 << 9), (1 << 12) | (1 << 14)]);
        let c = super::super::Config {
            board,
            turn: Side::Defense,
            goals: 1 << 12,
            ban: None,
        };
        grid.anchor_walls(board, c.goals);
        let wall = grid.current_walls(board)[0];
        let x = 1 << 15;
        assert_eq!(wall, 1 << 4);
        assert_eq!(defensive_dame(&grid, board, wall, c.goals, x), 0);
        assert_eq!(new_wall_dame(&grid, c, wall, x, 1 << 8), x);
        let after = grid.place(board, Side::Attack, 8).unwrap();
        assert_eq!(
            defensive_dame(&grid, after, grid.current_walls(after)[0], c.goals, x),
            x
        );
        let w = grid.place(board, Side::Defense, 15).unwrap();
        assert_eq!(
            grid.place(w, Side::Attack, 8),
            grid.place(after, Side::Defense, 15)
        );
    }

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

    fn dame_regions(grid: &Grid, board: Board) -> Bits {
        let wall = grid.current_walls(board)[Side::Attack as usize];
        defensive_dame(grid, board, wall, 0, grid.region)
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
