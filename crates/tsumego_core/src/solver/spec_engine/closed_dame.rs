use super::{points, Bits, Board, Config, Grid, Side};

#[cfg(test)]
mod pocket_oracle;

const MAX_POCKET: u32 = 6;
static LIVE_POCKETS: &[(u32, u64)] = include!(concat!(env!("OUT_DIR"), "/live_pocket_table.rs"));
static POCKET_TABLE: &[(u32, u64)] = include!(concat!(env!("OUT_DIR"), "/pocket_table.rs"));

// Local to the replies of one attacking position. A surviving target
// chain cannot split, and extending a wall can only shrink its room.
#[derive(Default)]
pub(super) struct AttackRoom {
    target: Bits,
    base: Option<(Bits, bool, bool)>,
}

impl Grid {
    /// The attacker can kill the enclosed target, even if the defender plays first.
    pub(super) fn enclosed_target_is_dead(&self, board: Board, goals: Bits) -> bool {
        let wall = self.external_stones(board, self.on_board & !board.occupied(), Side::Attack);
        self.attack_encloses(board, goals, wall, wall, &mut AttackRoom::default())
    }

    pub(super) fn attack_encloses(
        &self,
        board: Board,
        goals: Bits,
        wall: Bits,
        original: Bits,
        cache: &mut AttackRoom,
    ) -> bool {
        if goals == 0 {
            return false;
        }
        if cache.target & goals == 0 {
            cache.target = self.block(goals.trailing_zeros() as usize, board.stones(Side::Defense));
            cache.base = None;
        }
        let target = cache.target;
        let empty = self.on_board & !board.occupied();
        let liberties = self.adjacent(target) & empty;
        if goals & !target != 0 || liberties & !self.region != 0 {
            return false;
        }

        // Working assumption: in this enclosed domain, insufficient eye
        // candidates imply the attacker can force capture, including in ko.
        let wall_neighbors = self.adjacent(wall);
        // The union is local to this board. Sibling moves can change the
        // shared liberties even when the real target and wall do not change.
        let joined = self.virtual_target(board, target, liberties, wall, wall_neighbors);
        let joined_liberties = if joined == target {
            liberties
        } else {
            self.adjacent(joined) & empty
        };
        if let Some((outside, has_inner_eye)) =
            self.enclosure_shape(board, joined, empty, joined_liberties, wall)
        {
            return !self.has_enough_eyes(joined, outside, wall_neighbors, has_inner_eye);
        }
        // The shape test above and the connection test below depend on
        // the stones in the room. Only this geometric test is shareable.
        let inspect = |area: Bits| {
            let reachable = self.connected(target, area & !wall);
            let enclosed = self.target_is_enclosed(target, reachable, wall);
            let dead = enclosed
                && !self.has_enough_eyes(target, reachable & !target, wall_neighbors, false);
            (reachable, enclosed, dead)
        };
        let (reachable, enclosed, dead) = if wall == original {
            *cache.base.get_or_insert_with(|| inspect(self.region))
        } else {
            inspect(
                cache
                    .base
                    .map_or(self.region, |(area, _, _)| area & self.region),
            )
        };
        if dead {
            return true;
        }

        // Reserve direct, unplayable bridges before the ordinary pairs.
        // Keep every reservation, even for chains outside the reduced room.
        let mut available = empty;
        let mut area = reachable;
        let mut wall = wall;
        if enclosed {
            let (added, reserved) = self.reserve_suicide_bridges(board, empty, area, wall);
            if added != 0 {
                wall |= added;
                available &= !reserved;
                area = self.connected(target, area & self.region & !wall);
            }
        }
        loop {
            let (added, links) = self.reserve_wall_connections(board, available, area, wall);
            if added == 0 {
                break;
            }
            wall |= added;
            available &= !links;
            area = self.connected(target, area & self.region & !wall);

            // If the room was open, keep only the original one-round shortcut.
            // Later rounds cannot be used to rule out an escape to the outside.
            if !enclosed {
                let room = area & !target;
                let neighbors = self.adjacent(wall);
                return area == reachable & !added
                    && links & !room == 0
                    && room & !self.adjacent(target) == 0
                    && (room & neighbors & empty).count_ones() >= 2
                    && self.target_is_enclosed(target, area, wall)
                    && !self.has_enough_eyes(target, room, neighbors, false);
            }
            if area & board.stones(Side::Attack) == 0 || (area & available).count_ones() < 2 {
                break;
            }
        }
        // A closed room only shrinks. Check the final wall once, without
        // searching defensive replies or changing the actual board.
        available != empty
            && !self.has_enough_eyes(target, area & !target, self.adjacent(wall), false)
    }

    // Test each component before joining any defenders. Even a false eye
    // can keep the target alive while another chain in that component falls.
    fn eye_region_liberties(
        &self,
        target: Bits,
        room: Bits,
        mut liberties: Bits,
        wall_neighbors: Bits,
    ) -> Bits {
        let mut keep = 0;
        while let Some(p) = points(liberties).next() {
            let area = self.block(p, room);
            if area & !self.region != 0
                || self
                    .eye_candidates(target, area, wall_neighbors)
                    .next()
                    .is_some()
            {
                keep |= area & liberties;
            }
            liberties &= !area;
        }
        keep
    }

    // Use the original liberties once, never chain the test on the union.
    fn virtual_target(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
        wall: Bits,
        wall_neighbors: Bits,
    ) -> Bits {
        let detached = board.stones(Side::Defense) & !target;
        if detached == 0 || self.adjacent(liberties) & detached == 0 {
            return target;
        }
        let room = self.on_board & !(target | wall);
        let liberties = self.eye_region_liberties(target, room, liberties, wall_neighbors);
        if liberties == 0 {
            return target;
        }
        let mut adjacent = self.edges[liberties.trailing_zeros() as usize] & detached;
        let mut retained = 0;
        while let Some(p) = points(adjacent).next() {
            let chain = self.block(p, detached);
            if liberties & !self.adjacent(chain) == 0 {
                retained |= chain;
            }
            adjacent &= !chain;
        }
        if retained & !self.region != 0 {
            return target;
        }
        target | retained
    }

    fn enclosure_shape(
        &self,
        board: Board,
        target: Bits,
        empty: Bits,
        liberties: Bits,
        wall: Bits,
    ) -> Option<(Bits, bool)> {
        if liberties == 0 || target & self.walls[Side::Defense as usize].stones != 0 {
            return None;
        }

        let intruders = board.stones(Side::Attack) & !wall;
        // A separate defender can join the target or be captured. Its points
        // cannot block a route to an outside liberty in this test.
        let detached_defenders = board.stones(Side::Defense) & !target;
        let interior = empty | intruders | detached_defenders;
        // Only components touching the target can affect this enclosure.
        // A removable attacker may touch it without sharing a liberty.
        let mut remaining = liberties | (self.adjacent(target) & intruders);
        let mut outside = 0;
        let mut pocket = 0;
        while let Some(point) = points(remaining).next() {
            // Any path out of the region has a first exterior point.
            // Check the seed and the border instead of filling beyond it.
            let area = self.block(point, interior & self.region);
            let border = self.adjacent(area) & !(area | target);
            if (area | (border & interior)) & !self.region != 0 {
                return None;
            }
            if border == 0 {
                if pocket != 0 || area & detached_defenders != 0 || area.count_ones() > MAX_POCKET {
                    return None;
                }
                pocket = area;
            } else {
                // Even after capture, an eyeless component cannot supply
                // another eye. Test the whole component, including the stones.
                if area & intruders != 0
                    && self
                        .eye_candidates(target, area, self.adjacent(wall))
                        .next()
                        .is_some()
                {
                    return None;
                }
                outside |= area;
            }
            remaining &= !area;
        }

        // Classify the pocket independently of the exterior. The caller
        // checks the remaining eye candidates in both cases.
        if pocket != 0 && !self.at_most_one_eye(pocket, pocket & intruders) {
            return None;
        }
        Some((outside, pocket != 0))
    }

    // X2's ordinary table ignores the board edge. These corner positions
    // instead require a fresh history, no ko ban and no other playable space.
    // Use only for a minimax value, never as a board terminal or graph proof.
    pub(super) fn x2_bent_four_dead(&self, c: Config) -> bool {
        let free = self.region & !c.board.occupied();
        let n = free.count_ones();
        if c.ban.is_some() || !matches!(n, 2 | 3) {
            return false;
        }
        let defenders = c.board.stones(Side::Defense);
        let area = self.block(free.trailing_zeros() as usize, self.on_board & !defenders);
        if area.count_ones() != 5
            || free & !area != 0
            || area & !self.region != 0
            || self.spans_opposite_edges(area)
        {
            return false;
        }

        // Both arms run along edges from one corner, ending before the
        // next corner. The arms have lengths 1+3 or 2+2.
        let mut corner = 0;
        let mut ends: Bits = 0;
        for q in points(area) {
            match self.edges[q].count_ones() {
                2 if corner == 0 && self.edges[q] & !area == 0 => corner = 1 << q,
                3 => {}
                _ => return false,
            }
            if (self.edges[q] & area).is_power_of_two() {
                ends |= 1 << q;
            }
        }
        if corner == 0 || ends.count_ones() != 2 {
            return false;
        }
        // A and B have two open ends. Only B (equal arms) also
        // qualifies with the corner empty and two separated attackers.
        let open_corner = free == (ends | corner) && self.adjacent(corner) & ends == 0;
        if (free != ends && !open_corner) || c.goals == 0 {
            return false;
        }
        let target = self.block(c.goals.trailing_zeros() as usize, defenders);
        c.goals & !target == 0
            && self.adjacent(area) & !(area | target) == 0
            && self.adjacent(target) & !c.board.occupied() & !area == 0
    }

    fn at_most_one_eye(&self, area: Bits, attackers: Bits) -> bool {
        self.enclosed_eye_is_dead(area, attackers) || self.pocket_lookup(area, attackers)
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
                } else if attackers.count_ones() == 2
                    && points(attackers).all(|p| (self.edges[p] & area).count_ones() == 2)
                {
                    // A non-square four with two degree-two points is a path.
                    // Either end joins the target and leaves a bent or
                    // straight three with an attacker on the center.
                    true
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

    fn spans_opposite_edges(&self, area: Bits) -> bool {
        let top = (1 << self.width) - 1;
        let bottom = top << (self.edges.len() - self.width);
        (area & top != 0 && area & bottom != 0)
            || (area & !self.has_west != 0 && area & !self.has_east != 0)
    }

    // The same pattern applies in the center, on a side or in a corner.
    // A room spanning opposite sides has no such representative.
    fn pocket_lookup(&self, area: Bits, attackers: Bits) -> bool {
        debug_assert!((1..=MAX_POCKET).contains(&area.count_ones()));
        if self.spans_opposite_edges(area) {
            return false;
        }
        self.matches_pocket(area, attackers, POCKET_TABLE)
    }

    // Unlike X2, L2 needs a real connection to the target at every
    // intersection, including those which can open up after capture.
    pub(super) fn live_pocket(&self, target: Bits, area: Bits, attackers: Bits) -> bool {
        (4..=MAX_POCKET).contains(&area.count_ones())
            && area & !self.region == 0
            && area & !self.adjacent(target) == 0
            && self.matches_pocket(area, attackers, LIVE_POCKETS)
    }

    fn matches_pocket(&self, area: Bits, attackers: Bits, table: &[(u32, u64)]) -> bool {
        let mut key = 1u32;
        let mut stones = 0u32;
        let mut prior = 0;
        for (i, p) in points(area).enumerate() {
            let point = 1u128 << p;
            key <<= 5;
            for neighbor in points(self.edges[p] & prior) {
                let rank = (prior & ((1u128 << neighbor) - 1)).count_ones();
                key |= 1 << rank;
            }
            stones |= u32::from(attackers & point != 0) << i;
            prior |= point;
        }
        table
            .binary_search_by_key(&key, |&(k, _)| k)
            .is_ok_and(|i| table[i].1 & (1u64 << stones) != 0)
    }

    fn target_is_enclosed(&self, target: Bits, reachable: Bits, attack_wall: Bits) -> bool {
        // A path to a permanent defending chain would also reach an outside
        // liberty, or leave the move region before getting there.
        self.adjacent(reachable) & !(self.region | target | attack_wall) == 0
    }

    fn has_enough_eyes(
        &self,
        target: Bits,
        room: Bits,
        excluded: Bits,
        has_inner_eye: bool,
    ) -> bool {
        let mut eyes = self.eye_candidates(target, room, excluded);
        let Some(first) = eyes.next() else {
            return false;
        };
        if has_inner_eye {
            return true;
        }
        let Some(second) = eyes.next() else {
            return false;
        };
        // No three intersections on the square grid are pairwise adjacent.
        self.edges[first] & (1 << second) == 0 || eyes.next().is_some()
    }

    fn eye_candidates(
        &self,
        target: Bits,
        room: Bits,
        excluded: Bits,
    ) -> impl Iterator<Item = usize> + '_ {
        // Filling all other points starts with the same first layer around
        // the target. Each candidate excludes only itself from that layer.
        let reachable = target | room;
        let first = target | (self.adjacent(target) & room);
        points(room & !excluded).filter(move |&point| {
            let neighbors = self.edges[point];
            if neighbors & !first == 0 {
                return true;
            }
            if neighbors & !reachable != 0 {
                return false;
            }
            let keep = !(1 << point);
            let filled = self.fill_until(first & keep, reachable & keep, neighbors);
            neighbors & !filled == 0
        })
    }

    // A bridge to the real wall surrounded by attackers is suicidal for
    // defense while each neighboring chain has a spare liberty. Answer
    // the first play on any reserved spare at the bridge, joining them all.
    fn reserve_suicide_bridges(
        &self,
        board: Board,
        empty: Bits,
        area: Bits,
        wall: Bits,
    ) -> (Bits, Bits) {
        let attack = board.stones(Side::Attack);
        let mut available = empty & area & self.region;
        let bridges = available & self.adjacent(wall) & !self.adjacent(self.on_board & !attack);
        // A single-chain bridge can spend the liberty needed to protect
        // several chains at once. Keep point order within each group.
        let mut shared = 0;
        if bridges & bridges.wrapping_sub(1) != 0 {
            for p in points(bridges) {
                let neighbors = self.edges[p] & !wall;
                if neighbors.count_ones() > 1 {
                    let first = self.block(neighbors.trailing_zeros() as usize, attack);
                    if neighbors & !first != 0 {
                        shared |= 1u128 << p;
                    }
                }
            }
        }
        let mut protected = 0;
        let mut reserved = 0;
        'bridge: for p in points(shared).chain(points(bridges & !shared)) {
            let mut chains = self.edges[p] & !wall;
            let mut required = 1u128 << p;
            if chains == 0 || chains & protected != 0 || required & reserved != 0 {
                continue;
            }
            let mut added = 0;
            while let Some(q) = points(chains).next() {
                let chain = self.block(q, attack);
                let spare = self.adjacent(chain) & available & !required;
                if spare == 0 {
                    continue 'bridge;
                }
                required |= spare & spare.wrapping_neg();
                added |= chain;
                chains &= !chain;
            }
            // Commit only after every chain has a distinct spare. Neither
            // the bridge nor the spares can then be used by a later pair.
            protected |= added;
            reserved |= required;
            available &= !required;
        }
        (protected, reserved)
    }

    fn reserve_wall_connections(
        &self,
        board: Board,
        empty: Bits,
        reachable: Bits,
        attack_wall: Bits,
    ) -> (Bits, Bits) {
        let mut available = self.adjacent(attack_wall) & empty & self.region & reachable;
        let attackers = board.stones(Side::Attack) & !attack_wall;
        let mut remaining = attackers & reachable;
        let (mut protected, mut reserved) = (0, 0);
        while available.count_ones() >= 2 {
            let Some(point) = points(remaining).next() else {
                break;
            };
            let chain = self.block(point, attackers);
            remaining &= !chain;
            let bridges = self.adjacent(chain) & available;
            if bridges.count_ones() >= 2 {
                let pair = points(bridges)
                    .take(2)
                    .fold(0, |bits, point| bits | (1 << point));
                protected |= chain;
                reserved |= pair;
                available &= !pair;
            }
        }
        (protected, reserved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{
        BoardBuilder, BoardContext, Ending, Epoch, Inspection, OutputMode, Position, Search, Value,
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
        let mut ctx = BoardContext::new(grid.clone(), 100_000);
        let mut pending = vec![config.board];
        let mut visited = HashSet::new();
        while let Some(board) = pending.pop() {
            if visited.insert(board) {
                assert_eq!(ctx.evaluate_board_life(board, config.goals), Ok(None));
                let plays = points(grid.region & !board.occupied())
                    .filter_map(|point| grid.place(board, Side::Defense, point));
                pending.extend(plays);
            }
        }
        assert!(visited.len() > 1);
    }

    // Four-by-four corner with a permanent attacking wall to the right
    // and below. X is an attacker, O a defender, T the defending target.
    fn corner(rows: [&str; 4]) -> (Grid, Board, Bits) {
        let mut region = 0;
        let mut board = Board([0, 0]);
        let mut goals = 0;
        for (y, row) in rows.iter().enumerate() {
            assert_eq!(row.len(), 4);
            for (x, cell) in row.bytes().enumerate() {
                let bit = 1 << (6 * y + x);
                region |= bit;
                match cell {
                    b'X' => board.0[0] |= bit,
                    b'O' => board.0[1] |= bit,
                    b'T' => {
                        goals |= bit;
                        board.0[1] |= bit;
                    }
                    b'.' => {}
                    _ => panic!("invalid test cell"),
                }
            }
            board.0[0] |= (1 << (6 * y + 4)) | (1 << (24 + y));
        }
        let mut grid = Grid::new(6, 6, region).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        (grid, board, goals)
    }

    #[test]
    fn shared_defenders_support_an_eye_but_are_not_eye_points() {
        let (grid, board, goal) = corner(["OOOX", ".OOX", "T.XX", "XXXX"]);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let liberties = grid.adjacent(goal) & empty;
        let (room, inner) = grid
            .enclosure_shape(board, goal, empty, liberties, wall)
            .unwrap();
        assert!(!inner);
        let retained =
            grid.virtual_target(board, goal, liberties, wall, grid.adjacent(wall)) & !goal;
        assert_eq!(retained, board.stones(Side::Defense) & !goal);
        let excluded = grid.adjacent(wall);
        assert!(grid.has_enough_eyes(goal, room, excluded, false));
        // The five stones remain available to surround ab via bc.
        assert!(grid.eye_candidates(goal, room, excluded | retained).eq([6]));
        assert!(grid.enclosed_target_is_dead(board, goal));
    }

    #[test]
    fn shared_defenders_close_a_four_point_pocket() {
        // The separate pair at aa-ba shares ca and ab with the target.
        // The only other possible target liberty is independent dame.
        for bottom in ["XXXX", "XXX."] {
            let (grid, board, goal) = corner(["OO.T", ".XXO", "OOOO", bottom]);
            let wall = grid.current_walls(board)[0];
            let empty = grid.on_board & !board.occupied();
            let target = grid.connected(goal, board.stones(Side::Defense));
            let liberties = grid.adjacent(target) & empty;
            let joined = grid.virtual_target(board, target, liberties, wall, grid.adjacent(wall));
            assert_eq!(joined, target | 3);
            assert_eq!(
                grid.enclosure_shape(board, target, empty, liberties, wall),
                None
            );
            let outside = if bottom == "XXXX" { 0 } else { 1 << 21 };
            assert_eq!(
                grid.enclosure_shape(board, joined, empty, liberties, wall),
                Some((outside, true))
            );
            assert!(grid.enclosed_target_is_dead(board, goal));
        }
    }

    #[test]
    fn virtual_target_keeps_the_other_chains_private_eye() {
        // Both chains touch da and cb. Only the upper chain touches aa.
        // Connecting at da leaves two eyes, aa and cb.
        let (grid, board, goal) = corner([".OO.", "OO.T", "XXOO", "XXXX"]);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let target = grid.connected(goal, board.stones(Side::Defense));
        let liberties = grid.adjacent(target) & empty;
        let joined = grid.virtual_target(board, target, liberties, wall, grid.adjacent(wall));
        assert_eq!(joined, board.stones(Side::Defense));
        assert_eq!(grid.adjacent(joined) & empty, liberties | 1);
        assert!(!grid.enclosed_target_is_dead(board, goal));
        let connected = grid.place(board, Side::Defense, 3).unwrap();
        let mut ctx = BoardContext::new(grid, 100);
        assert_eq!(
            ctx.evaluate_board_life(connected, goal),
            Ok(Some(Side::Defense))
        );
    }

    #[test]
    fn independent_target_dame_does_not_prevent_retaining_a_chain() {
        // The lower chain shares ab, bb, cb with the upper one. Only dc
        // can be filled independently, by extending the real wall.
        let (grid, board, goal) = corner(["OOOX", "...X", "TOO.", "XXXX"]);
        let target = grid.connected(goal, board.stones(Side::Defense));
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let liberties = grid.adjacent(target) & empty;
        let (room, inner) = grid
            .enclosure_shape(board, target, empty, liberties, wall)
            .unwrap();
        assert!(!inner);
        let neighbors = grid.adjacent(wall);
        let shared = (1 << 6) | (1 << 7) | (1 << 8);
        assert_eq!(liberties, shared | (1 << 15));
        assert_eq!(
            grid.eye_region_liberties(target, room, liberties, neighbors),
            shared
        );
        let retained = grid.virtual_target(board, target, liberties, wall, neighbors) & !target;
        assert_eq!(retained, board.stones(Side::Defense) & !target);
        assert!(grid.has_enough_eyes(target, room, neighbors, false));
        assert!(grid.enclosed_target_is_dead(board, goal));
    }

    #[test]
    fn an_independent_eyeless_region_with_a_defender_does_not_block_the_join() {
        // dc touches the separate dd stone, so it is not target dame. Neither
        // point can be an eye. Only ab, bb and cb matter for joining the top row.
        let (grid, board, goal) = corner(["OOOX", "...X", "TOO.", "XXXO"]);
        let target = grid.connected(goal, board.stones(Side::Defense));
        let wall = grid.current_walls(board)[0];
        let liberties = grid.adjacent(target) & !board.occupied();
        let room = grid.on_board & !(target | wall);
        let neighbors = grid.adjacent(wall);
        let shared = (1 << 6) | (1 << 7) | (1 << 8);
        assert_eq!(liberties, shared | (1 << 15));
        assert_eq!(
            grid.eye_region_liberties(target, room, liberties, neighbors),
            shared
        );
        assert_eq!(
            grid.virtual_target(board, target, liberties, wall, neighbors),
            target | 7
        );
        assert!(grid.enclosed_target_is_dead(board, goal));
    }

    #[test]
    fn a_false_eye_cannot_connect_its_own_boundary() {
        // Leaving bb open isolates bc. There is no eye even though bb
        // itself does not touch the attacking wall.
        let (grid, board, goal) = corner(["OTOO", "O.OO", "XOXO", "XXXX"]);
        let target = grid.connected(goal, board.stones(Side::Defense));
        let wall = grid.current_walls(board)[0];
        let liberties = grid.adjacent(target) & !board.occupied();
        let room = grid.on_board & !(target | wall);
        let neighbors = grid.adjacent(wall);
        assert_eq!(liberties & !neighbors, 1 << 7);
        assert_eq!(
            grid.eye_region_liberties(target, room, liberties, neighbors),
            0
        );
        assert_eq!(
            grid.virtual_target(board, target, liberties, wall, neighbors),
            target
        );
    }

    #[test]
    fn a_non_eye_liberty_can_keep_the_target_alive_during_a_capture() {
        let (grid, board, goal) = corner(["T.OO", "...X", "XXXX", "XXXX"]);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let liberties = grid.adjacent(goal) & empty;
        let (room, _) = grid
            .enclosure_shape(board, goal, empty, liberties, wall)
            .unwrap();
        let eyes = grid
            .eye_candidates(goal, room, grid.adjacent(wall))
            .fold(0, |mask, p| mask | (1 << p));
        assert_eq!(liberties & eyes, 1 << 1);
        // ab is next to the wall, but reaches the other chain through bb and cb.
        assert_eq!(
            grid.eye_region_liberties(goal, room, liberties, grid.adjacent(wall)),
            liberties
        );
        // ca-da shares ba, but not ab. Attack can play ba and then cb
        // after a pass, capturing ca-da while the target still has ab.
        assert_eq!(
            grid.virtual_target(board, goal, liberties, wall, grid.adjacent(wall)),
            goal
        );
        let after = grid.place(board, Side::Attack, 1).unwrap();
        let after = grid.place(after, Side::Attack, 8).unwrap();
        assert_eq!(after.stones(Side::Defense), goal);
    }

    // Replay the pairing strategy on the real board. No virtual wall or
    // recursive dead shortcut is used to check that the strategy succeeds.
    fn check_pairs(grid: &Grid, board: Board, goal: Bits, protected: Bits, pairs: &[Bits]) {
        if board.stones(Side::Defense) & goal == 0 {
            return;
        }
        let mut ctx = BoardContext::new(grid.clone(), u64::MAX);
        assert_eq!(ctx.evaluate_board_life(board, goal), Ok(None));
        let wall = grid.current_walls(board)[0];
        assert_eq!(protected & !board.stones(Side::Attack), 0);
        if protected & !wall == 0 {
            let target = grid.connected(goal, board.stones(Side::Defense));
            let area = grid.connected(target, grid.region & !wall);
            assert!(grid.target_is_enclosed(target, area, wall));
            assert!(!grid.has_enough_eyes(target, area & !target, grid.adjacent(wall), false));
            return;
        }
        let plays = points(grid.region & !board.occupied())
            .filter_map(|p| grid.place(board, Side::Defense, p));
        for reply in std::iter::once(board).chain(plays) {
            assert_eq!(ctx.evaluate_board_life(reply, goal), Ok(None));
            assert_eq!(protected & !reply.stones(Side::Attack), 0);
            let mut pending = pairs.to_vec();
            let index = pairs
                .iter()
                .position(|pair| pair & reply.occupied() != 0)
                .unwrap_or(0);
            let free = pending.remove(index) & !reply.occupied();
            let point = points(free).next().expect("there must be a free bridge");
            let after = grid
                .place(reply, Side::Attack, point)
                .expect("bridge must be legal");
            check_pairs(grid, after, goal, protected | (1 << point), &pending);
        }
    }

    #[test]
    fn suicide_bridge_protects_two_chains_with_one_reply() {
        let (grid, board, goal) = corner(["XX.X", "..XT", "O.XO", "O..O"]);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let target = grid.connected(goal, board.stones(Side::Defense));
        let area = grid.connected(target, grid.region & !wall);
        let (added, reserved) = grid.reserve_suicide_bridges(board, empty, area, wall);
        // ca connects aa-ba and cb-cc. Keep ab and bb as distinct spares.
        assert_eq!(added, (1 << 0) | (1 << 1) | (1 << 8) | (1 << 14));
        assert_eq!(reserved, (1 << 2) | (1 << 6) | (1 << 7));
        assert!(grid.place(board, Side::Defense, 2).is_none());
        assert!(grid.has_enough_eyes(target, area & !target, grid.adjacent(wall), false));
        assert!(grid.enclosed_target_is_dead(board, goal));

        check_bridge_replies(&grid, board, 2, added);
    }

    #[test]
    fn shared_suicide_bridge_precedes_a_competing_single_chain_bridge() {
        let (grid, board, goal) = corner(["T.X.", ".X.X", "..XX", "...X"]);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let area = grid.connected(goal, grid.region & !wall);
        // Choosing da first protects only ca and spends ba. Instead cb
        // connects both ca and bb, using ba and ab as distinct spares.
        let (added, reserved) = grid.reserve_suicide_bridges(board, empty, area, wall);
        assert_eq!(added, (1 << 2) | (1 << 7));
        assert_eq!(reserved, (1 << 8) | (1 << 1) | (1 << 6));
        assert!(grid.enclosed_target_is_dead(board, goal));

        check_bridge_replies(&grid, board, 8, added);
    }

    fn check_bridge_replies(grid: &Grid, board: Board, bridge: usize, added: Bits) {
        let moves = points(grid.region & !board.occupied())
            .filter_map(|p| grid.place(board, Side::Defense, p));
        for reply in std::iter::once(board).chain(moves) {
            let after = grid
                .place(reply, Side::Attack, bridge)
                .expect("bridge must be legal");
            assert_eq!(grid.current_walls(after)[0] & added, added);
        }
    }

    #[test]
    fn suicide_bridge_rejects_capture_and_double_booking() {
        for (rows, captures) in [
            (["XX.X", "OOXT", "O.XO", "O..O"], true),
            (["XX.X", "O.XT", "OOXO", "..OO"], false),
        ] {
            let (grid, board, goal) = corner(rows);
            let wall = grid.current_walls(board)[0];
            let empty = grid.on_board & !board.occupied();
            let area = grid.connected(goal, grid.region & !wall);
            // In the first shape ca captures aa-ba. In the second it is
            // suicidal but bb is the only spare for both chains.
            assert_eq!(grid.place(board, Side::Defense, 2).is_some(), captures);
            assert_eq!(
                grid.reserve_suicide_bridges(board, empty, area, wall),
                (0, 0)
            );
        }
    }

    #[test]
    fn a_third_round_can_close_the_target_room() {
        let (grid, board, goal) = corner(["..X.", ".X..", "..X.", ".T.X"]);
        let empty = grid.on_board & !board.occupied();
        let mut wall = grid.external_stones(board, empty, Side::Attack);
        let mut used = 0;
        let mut pairs = Vec::new();
        // cc via dc/cd, ca via da/cb, then bb via ba/bc.
        for (chain, a, b) in [(14, 15, 20), (2, 3, 8), (7, 1, 13)] {
            let area = grid.connected(goal, grid.region & !wall);
            let pair = grid.reserve_wall_connections(board, empty & !used, area, wall);
            assert_eq!(pair, (1 << chain, (1 << a) | (1 << b)));
            wall |= pair.0;
            used |= pair.1;
            pairs.push(pair.1);
            let room = grid.connected(goal, grid.region & !wall) & !goal;
            assert_eq!(
                grid.has_enough_eyes(goal, room, grid.adjacent(wall), false),
                chain != 7
            );
        }
        check_pairs(&grid, board, goal, wall, &pairs);
        assert!(grid.enclosed_target_is_dead(board, goal));
        assert!(grid.attack_encloses(
            board,
            goal,
            grid.current_walls(board)[0],
            grid.current_walls(board)[0],
            &mut AttackRoom::default(),
        ));
    }

    #[test]
    fn later_rounds_cannot_borrow_an_earlier_connection() {
        let (grid, board, goal) = corner([".X..", ".X..", "X.TX", ".X.."]);
        let empty = grid.on_board & !board.occupied();
        let wall = grid.external_stones(board, empty, Side::Attack);
        let area = grid.connected(goal, grid.region & !wall);
        let (first, links) = grid.reserve_wall_connections(board, empty, area, wall);
        assert_eq!(first, 1 << 12);
        let connected = grid.connected(goal, area & !first);
        // bc can connect either ac or ba–bb, but not both.
        let (_, reused) = grid.reserve_wall_connections(board, empty, connected, wall | first);
        assert_eq!(reused & links, 1 << 13);
        assert_eq!(
            grid.reserve_wall_connections(board, empty & !links, connected, wall | first),
            (0, 0),
        );
        assert!(!grid.enclosed_target_is_dead(board, goal));
    }

    #[test]
    fn two_chains_can_connect_through_the_same_predecessor() {
        let (grid, board, goal) = corner(["..X.", "TO.O", "X.X.", "...."]);
        let target = grid.connected(goal, board.stones(Side::Defense));
        let empty = grid.on_board & !board.occupied();
        let wall = grid.external_stones(board, empty, Side::Attack);
        let area = grid.connected(target, grid.region & !wall);
        let (a, links) = grid.reserve_wall_connections(board, empty, area, wall);
        let next = grid.connected(target, area & !a);
        let (b, more) = grid.reserve_wall_connections(board, empty & !links, next, wall | a);
        // cc connects directly. Both ca and ac depend on cc, through
        // different pairs. One exchange alone need not settle the shape.
        assert_eq!(a, 1 << 14);
        assert_eq!(b, (1 << 2) | (1 << 12));
        let ca = (1 << 3) | (1 << 8);
        let ac = (1 << 13) | (1 << 18);
        assert_eq!(more, ca | ac);
        check_pairs(&grid, board, goal, a | b, &[links, ca, ac]);
        assert!(grid.enclosed_target_is_dead(board, goal));
    }

    #[test]
    fn two_chains_cannot_reserve_the_same_connection_points() {
        let links = (1 << 6) | (1 << 9);
        let mut grid = Grid::new(4, 4, links | (1 << 11) | (1 << 14)).unwrap();
        let wall = (1 << 2) | (1 << 8);
        let attackers = (1 << 5) | (1 << 10);
        let board = Board([wall | attackers, (1 << 1) | (1 << 4)]);
        grid.anchor_walls(board, 1 << 1);
        let empty = grid.on_board & !board.occupied();
        assert_eq!(grid.external_stones(board, empty, Side::Attack), wall);
        for attacker in points(attackers) {
            assert_eq!(
                grid.adjacent(1 << attacker) & empty & grid.adjacent(wall),
                links
            );
        }
        let (protected, reserved) =
            grid.reserve_wall_connections(board, empty, grid.on_board, wall);
        assert_eq!(protected.count_ones(), 1);
        assert_eq!(reserved, links);
    }

    #[test]
    fn an_actual_wall_connection_can_cut_off_both_reserved_points() {
        let width = 6;
        let links = (1 << 3) | (1 << 9);
        let connections = links | (1 << 15);
        let protected = (1 << 2) | (1 << 8) | (1 << 14);
        let lower_liberties = 1 << 18;
        let target = (1 << 0)
            | (1 << 1)
            | (1 << 6)
            | (1 << 7)
            | (1 << 12)
            | (1 << 13)
            | (1 << 19)
            | (1 << 20);
        let wall = (1 << 4)
            | (1 << 10)
            | (1 << 16)
            | (1 << 21)
            | (1 << 24)
            | (1 << 25)
            | (1 << 26)
            | (1 << 27)
            | (1 << 28);
        let board = Board([wall | protected, target]);
        let goals = 1 << 13;
        let mut grid = Grid::new(width, width, connections | protected | lower_liberties).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        let empty = grid.on_board & !board.occupied();
        let reachable = grid.connected(target, grid.region & !wall);
        assert_eq!(
            grid.reserve_wall_connections(board, empty, reachable, wall),
            (protected, links)
        );
        let after_split = grid.connected(target, grid.region & !(wall | protected));
        assert_eq!(reachable & !protected & !after_split, connections);
        assert!(grid.enclosed_target_is_dead(board, goals));
    }

    #[test]
    fn two_wall_connections_prevent_using_the_attacker_to_make_an_eye() {
        let (mut wall, mut region) = (0, 0);
        for y in 1..=6 {
            for x in 1..=6 {
                let point = 1 << (y * 8 + x);
                if x == 1 || x == 6 || y == 1 || y == 6 || (x, y) == (2, 2) {
                    wall |= point;
                } else {
                    region |= point;
                }
            }
        }
        let attacker = 1 << (3 * 8 + 3);
        let link = 1 << (2 * 8 + 3);
        let bridges = link | (1 << (3 * 8 + 2));
        let eye = 1 << (4 * 8 + 4);
        let target = region & !(attacker | bridges | eye);
        let goals = 1 << (3 * 8 + 5);
        let board = Board([wall | attacker, target]);
        let mut grid = Grid::new(8, 8, region).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        let empty = grid.on_board & !board.occupied();
        assert_eq!(grid.external_stones(board, empty, Side::Attack), wall);
        assert_eq!(
            grid.reserve_wall_connections(board, empty, grid.on_board, wall),
            (attacker, bridges)
        );
        assert!(grid.enclosed_target_is_dead(board, goals));

        let with_only_one_link = Board([wall | attacker, target | link]);
        assert!(!grid.enclosed_target_is_dead(with_only_one_link, goals));
        let config = Config {
            board: with_only_one_link,
            turn: Side::Defense,
            ban: None,
            goals,
        };
        let mut search = Search::new(grid, 10_000, true);
        assert_eq!(
            search.solve(config, OutputMode::Value).unwrap().value,
            Value::Alive
        );
    }

    #[test]
    fn a_straight_or_bent_three_point_eye_with_an_attacking_center_is_dead() {
        let center = 1 << 31;
        let first_endpoint = 1 << 30;
        for last_endpoint in [1 << 32, 1 << 40] {
            let eye = center | first_endpoint | last_endpoint;
            for intruders in [center, center | first_endpoint] {
                let (grid, config) = target_with_eye(9, eye, intruders);
                assert!(grid.enclosed_target_is_dead(config.board, config.goals));
                assert_defense_cannot_live(&grid, config);
                let mut ctx = BoardContext::new(grid, 100);
                for turn in [Side::Attack, Side::Defense] {
                    assert_eq!(
                        ctx.terminal(Config { turn, ..config }, true),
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
                assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
                let split = grid.place(config.board, Side::Defense, 31).unwrap();
                let mut ctx = BoardContext::new(grid, 100);
                assert_eq!(
                    ctx.evaluate_board_life(split, config.goals),
                    Ok(Some(Side::Defense))
                );
            }
        }
    }

    #[test]
    fn an_empty_square_requires_unanswered_defensive_moves_to_make_two_eyes() {
        let eye = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
        let (grid, config) = target_with_eye(10, eye, 0);
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
        let first = grid.place(config.board, Side::Defense, 33).unwrap();
        let two_eyes = grid.place(first, Side::Defense, 44).unwrap();
        let reply = grid.place(first, Side::Attack, 44).unwrap();
        assert!(grid.enclosed_target_is_dead(reply, config.goals));
        let mut ctx = BoardContext::new(grid, 100);
        assert_eq!(
            ctx.evaluate_board_life(two_eyes, config.goals),
            Ok(Some(Side::Defense))
        );
        for turn in [Side::Attack, Side::Defense] {
            assert_eq!(
                ctx.terminal(Config { turn, ..config }, true),
                Ok(Some(Side::Attack))
            );
        }
    }

    #[test]
    fn an_inner_eye_makes_one_exterior_liberty_candidate_significant() {
        let outside = (1 << 20) | (1 << 21) | (1 << 30);
        let goal = 1 << 29;
        for inner_eye in [0, 1 << 41] {
            let (_, mut config) = target_with_eye(9, inner_eye, 0);
            config.board.0[Side::Defense as usize] &= !outside;
            config.goals = goal;
            let mut grid = Grid::new(9, 8, outside | inner_eye).unwrap();
            grid.validate(config.board, goal).unwrap();
            grid.anchor_walls(config.board, goal);
            assert_eq!(
                grid.enclosed_target_is_dead(config.board, goal),
                inner_eye == 0
            );
        }

        let outside = outside | (1 << 41) | (1 << 42);
        let (_, mut config) = target_with_eye(9, 0, 0);
        config.board.0[Side::Defense as usize] &= !outside;
        let mut grid = Grid::new(9, 8, outside).unwrap();
        grid.validate(config.board, goal).unwrap();
        grid.anchor_walls(config.board, goal);
        assert!(!grid.enclosed_target_is_dead(config.board, goal));
    }

    #[test]
    fn a_path_leaving_the_move_region_is_not_an_enclosed_room() {
        // T . . .    Only the first empty point touches the target.
        // A A A A    Walls may lie outside the move region.
        let target = 1;
        let wall = 0xf0;
        let board = Board([wall, target]);
        let room = 0b1110;
        for region in 0..=room {
            let grid = Grid::new(4, 2, region).unwrap();
            let expected = (region & room == room).then_some((room, false));
            assert_eq!(grid.enclosure_shape(board, target, room, 2, wall), expected);
        }
    }

    #[test]
    fn shared_first_layer_matches_filling_around_each_candidate() {
        // Cover every partition of a 3x3 grid into target, room and wall.
        let grid = Grid::new(3, 3, 0x1ff).unwrap();
        for target in 1..=grid.on_board {
            let free = grid.on_board & !target;
            let mut room = free;
            while room != 0 {
                let wall_neighbors = grid.adjacent(free & !room);
                let expected = points(room & !wall_neighbors).filter(|&point| {
                    let filled = grid.connected(target, (target | room) & !(1 << point));
                    grid.edges[point] & !filled == 0
                });
                assert!(grid
                    .eye_candidates(target, room, wall_neighbors)
                    .eq(expected));
                room = (room - 1) & free;
            }
        }
    }

    #[test]
    fn a_point_needed_to_join_its_own_boundary_is_a_false_eye() {
        let target = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 5) | (1 << 6) | (1 << 10);
        let room = (1 << 4) | (1 << 8) | (1 << 9) | (1 << 13);
        let wall = (1 << 3) | (1 << 7) | (1 << 11) | (1 << 12) | (1 << 14) | (1 << 15);
        let grid = Grid::new(4, 4, room).unwrap();
        let wall_neighbors = grid.adjacent(wall);
        assert_eq!(
            grid.eye_candidates(target, room, wall_neighbors)
                .collect::<Vec<_>>(),
            [4]
        );
        assert!(grid.has_enough_eyes(target, room, wall_neighbors, true));
        assert!(!grid.has_enough_eyes(target, room, wall_neighbors, false));
    }

    #[test]
    fn an_enclosed_target_with_one_eye_candidate_dies_without_wall_facing_liberties() {
        let target = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 6) | (1 << 7) | (1 << 12);
        let detached = (1 << 10) | (1 << 16);
        let wall = (1 << 3)
            | (1 << 8)
            | (1 << 13)
            | (1 << 15)
            | (1 << 17)
            | (1 << 18)
            | (1 << 21)
            | (1 << 22);
        let liberties = (1 << 5) | (1 << 11);
        let room = liberties | detached;
        let goals = 1 << 12;
        let board = Board([wall, target | detached]);
        let mut grid = Grid::new(5, 5, room).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        let empty = grid.on_board & !board.occupied();
        let wall_neighbors = grid.adjacent(grid.external_stones(board, empty, Side::Attack));
        assert_eq!(liberties & wall_neighbors, 0);
        assert_eq!(
            grid.eye_candidates(target, room, wall_neighbors)
                .collect::<Vec<_>>(),
            [5]
        );
        assert!(grid.enclosed_target_is_dead(board, goals));
    }

    #[test]
    fn a_corner_square_needs_no_direct_adjacency_but_excludes_a_detached_defender() {
        let pocket = (1 << 0) | (1 << 1) | (1 << 7) | (1 << 8);
        let dame = 1 << (4 * 7 + 4);
        let goal = 1 << (3 * 7 + 4);
        let (mut wall, mut target) = (0, 0);
        for y in 0..=5 {
            for x in 0..=5 {
                let point = 1 << (y * 7 + x);
                if x == 5 || y == 5 {
                    wall |= point;
                } else if point & (pocket | dame) == 0 {
                    target |= point;
                }
            }
        }

        for outside_liberties in [0, dame] {
            let target = target | (dame & !outside_liberties);
            for corner_stone in [0, 1] {
                let board = Board([wall, target | corner_stone]);
                let mut grid = Grid::new(7, 7, pocket | outside_liberties).unwrap();
                grid.validate(board, goal).unwrap();
                grid.anchor_walls(board, goal);
                assert_eq!(grid.enclosed_target_is_dead(board, goal), corner_stone == 0);
                if corner_stone != 0 {
                    let mut search = Search::new(grid, 10_000, true);
                    let config = Config {
                        board,
                        turn: Side::Defense,
                        ban: None,
                        goals: goal,
                    };
                    assert_eq!(
                        search.solve(config, OutputMode::Value).unwrap().value,
                        Value::Alive
                    );
                }
            }
        }
    }

    #[test]
    fn a_free_enclosing_move_can_replace_only_internal_siblings() {
        use crate::solver::spec_engine::Move;

        // A three-point eye with one outside liberty. Occupying its
        // center kills by enclosure, without capturing the target yet.
        let (grid, defense) = target_with_eye(10, 0b111 << 33, 0);
        for (root, ban) in [(false, None), (true, None), (false, Some(34))] {
            let attack = Config {
                turn: Side::Attack,
                ban,
                ..defense
            };
            let mut ctx = BoardContext::new(grid.clone(), 10_000);
            let mut graph =
                BoardBuilder::new(&mut ctx, if root { attack } else { defense }, false).unwrap();
            let id = graph
                .register_position(attack, &mut ctx.metrics.board_layouts)
                .unwrap() as usize;
            let before = graph.layout_count();
            graph.expand(&mut ctx, id).unwrap();
            let edges = &graph.edges[graph.nodes[id].edges()];
            assert!(edges.iter().any(|edge| edge.movement() == Move::Play(34)));
            if !root && ban.is_none() {
                assert_eq!(edges.len(), 1);
                assert_eq!(graph.layout_count(), before + 1);
                let child = edges[0].child() as usize;
                assert_eq!(graph.config(child).goals, attack.goals);
                assert_eq!(graph.known_terminal(child), Some(Some(Side::Attack)));
            } else {
                assert!(edges.iter().any(|edge| edge.movement() == Move::Pass));
            }
        }
    }

    #[test]
    fn a_four_point_t_with_an_attacking_center_and_two_empty_arms_is_dead() {
        let center = 1 << 34;
        let eye = (1 << 33) | center | (1 << 35) | (1 << 44);
        for intruders in [center, center | (1 << 44)] {
            let (grid, config) = target_with_eye(10, eye, intruders);
            assert!(grid.enclosed_target_is_dead(config.board, config.goals));
            let next = grid.place(config.board, Side::Defense, 33).unwrap();
            assert!(grid.enclosed_target_is_dead(next, config.goals));
        }
    }

    #[test]
    fn only_the_middle_pair_kills_a_four_point_path_for_either_turn() {
        // Straight, L and zigzag, listed in path order.
        for path in [[33, 34, 35, 36], [33, 34, 35, 45], [33, 34, 44, 45]] {
            let eye = path.iter().fold(0u128, |mask, &p| mask | (1 << p));
            for i in 0..4 {
                for j in i + 1..4 {
                    let pair = (1 << path[i]) | (1 << path[j]);
                    let (grid, config) = target_with_eye(10, eye, pair);
                    // With attackers at both ends, either attack can be
                    // answered at the other middle point, splitting the room.
                    let terminal = match (i, j) {
                        (1, 2) => Some(Side::Attack),
                        (0, 3) => Some(Side::Defense),
                        _ => None,
                    };
                    assert_eq!(
                        grid.enclosed_target_is_dead(config.board, config.goals),
                        terminal == Some(Side::Attack)
                    );
                    let mut ctx = BoardContext::new(grid, 100);
                    for turn in [Side::Attack, Side::Defense] {
                        assert_eq!(
                            ctx.terminal(Config { turn, ..config }, true),
                            Ok(terminal),
                            "path={path:?}, pair=({i}, {j}), turn={turn:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn separated_attackers_in_a_bent_four_can_lead_to_ko() {
        // Top left, with the rest of the board occupied by the target:
        // . A . D
        // A D D D
        // D D D D
        let eye = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 4);
        let attackers = (1 << 1) | (1 << 4);
        let mut grid = Grid::new(4, 3, eye).unwrap();
        let board = Board([attackers, grid.on_board & !eye]);
        let goals = 1 << 5;
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        assert!(!grid.enclosed_target_is_dead(board, goals));
        let config = Config {
            board,
            goals,
            turn: Side::Defense,
            ban: None,
        };
        let mut search = Search::new(grid, 10_000, true);
        assert!(matches!(
            search.solve(config, OutputMode::Value).unwrap().value,
            Value::Ko(_)
        ));
    }

    #[test]
    fn a_bulky_five_and_a_rectangle_require_the_correct_attackers() {
        let square = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
        let five = square | (1 << 35);
        let six = five | (1 << 45);
        for (eye, vital, other) in [
            (five, 1 << 34, 1 << 33),
            (six, (1 << 34) | (1 << 44), (1 << 33) | (1 << 43)),
        ] {
            for (intruders, dead) in [(vital, true), (other, false), (0, false)] {
                let (grid, c) = target_with_eye(10, eye, intruders);
                assert_eq!(grid.enclosed_target_is_dead(c.board, c.goals), dead);
            }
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
            assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
            let first = grid.place(config.board, Side::Defense, first).unwrap();
            let reply = grid.place(first, Side::Attack, 22).unwrap();
            let two_eyes = grid.place(reply, Side::Defense, second).unwrap();
            let mut ctx = BoardContext::new(grid, 100);
            assert_eq!(
                ctx.evaluate_board_life(two_eyes, config.goals),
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
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));

        let captured_rim = grid.place(config.board, Side::Attack, 0).unwrap();
        assert!(grid.enclosed_target_is_dead(captured_rim, config.goals));

        for turn in [Side::Attack, Side::Defense] {
            let config = Config { turn, ..config };
            let mut ctx = BoardContext::new(grid.clone(), 100);
            let mut graph = BoardBuilder::new(&mut ctx, config, true).unwrap();
            graph.expand(&mut ctx, 0).unwrap();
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
        let target = grid.block(4, config.board.stones(Side::Defense));
        let empty = grid.on_board & !config.board.occupied();
        let wall = grid.external_stones(config.board, empty, Side::Attack);
        let room = grid.connected(target, grid.region & !wall) & !target;
        assert_eq!(
            grid.eye_candidates(target, room, grid.adjacent(wall))
                .collect::<Vec<_>>(),
            [0]
        );
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
    }

    #[test]
    fn an_outside_defender_reachable_through_the_false_eye_can_live() {
        let mut config = corner_false_eye();
        config.board.0[Side::Attack as usize] &= !(1 << 2);
        let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 9)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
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
        assert_eq!(
            grid.eye_candidates(target, region & !target, grid.adjacent(wall))
                .collect::<Vec<_>>(),
            [24]
        );
        assert!(grid.enclosed_target_is_dead(board, target));
    }

    #[test]
    fn two_adjacent_liberty_candidates_inside_a_permanent_wall_are_dead() {
        let mut wall = 0;
        let mut region = 0;
        let mut target = 0;
        for y in 1..=6 {
            for x in 1..=5 {
                let point = 1 << (y * 8 + x);
                if x == 1 || x == 5 || y == 1 || y == 6 {
                    wall |= point;
                } else {
                    region |= point;
                    if ![(3, 2), (4, 2), (3, 3), (3, 4)].contains(&(x, y)) {
                        target |= point;
                    }
                }
            }
        }
        let goals = 1 << (3 * 8 + 2);
        let board = Board([wall, target]);
        let mut grid = Grid::new(8, 8, region).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        let candidates = region & !(target | grid.adjacent(wall));
        assert_eq!(candidates, (1 << (3 * 8 + 3)) | (1 << (4 * 8 + 3)));
        // Each candidate can form one eye on its own.
        for point in points(candidates) {
            let filled = grid.connected(target, region & !(1 << point));
            assert_eq!(grid.edges[point] & !filled, 0);
        }
        for intruders in [0, 1 << (3 * 8 + 3), candidates] {
            let board = Board([wall | intruders, target]);
            grid.validate(board, goals).unwrap();
            assert!(grid.enclosed_target_is_dead(board, goals));
            assert_defense_cannot_live(
                &grid,
                Config {
                    board,
                    turn: Side::Defense,
                    ban: None,
                    goals,
                },
            );
        }

        // These unattached stones lie in disconnected areas even if their
        // liberties are in the move domain and they are not external stones.
        let remote_attack = 1 << 63;
        let remote_defense = 1 << 7;
        let remote_liberties = (1 << 6) | (1 << 15) | (1 << 55) | (1 << 62);
        let extra = Board([wall | remote_attack, target | remote_defense]);
        let mut grid = Grid::new(8, 8, region | remote_liberties).unwrap();
        grid.validate(extra, goals).unwrap();
        grid.anchor_walls(extra, goals);
        assert_eq!(grid.walls[Side::Attack as usize].stones, wall);
        assert_eq!(grid.walls[Side::Defense as usize].stones, 0);
        assert!(grid.enclosed_target_is_dead(extra, goals));
    }

    #[test]
    fn adjacent_shared_liberties_can_be_seki_against_removable_stones() {
        let board = Board([0x1f, 0xff80]);
        let goals = 1 << 9;
        let mut grid = Grid::new(4, 4, 0x60).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        assert!(!grid.enclosed_target_is_dead(board, goals));
        let config = Config {
            board,
            turn: Side::Attack,
            ban: None,
            goals,
        };
        let mut search = Search::new(grid, 10_000, true);
        assert_eq!(
            search.solve(config, OutputMode::Value).unwrap().value,
            Value::Alive
        );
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
                let mut search = Search::new(grid.clone(), 100_000, true);
                assert_eq!(search.board.terminal(config, true), Ok(Some(Side::Attack)));
                let position = Position::root(config);
                let mut epoch = Epoch::default();
                epoch.push(position, None);
                assert!(matches!(
                    search.inspect(position, &epoch),
                    Ok(Inspection::Finish(Ending::Board(Value::Dead)))
                ));
                let mut graph = BoardBuilder::new(&mut search.board, config, true).unwrap();
                graph.expand(&mut search.board, 0).unwrap();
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
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
        assert_defense_cannot_live(&grid, config);
    }

    #[test]
    fn a_detached_defender_in_dame_can_be_counted_unless_it_opens_an_escape() {
        let mut board = Board([0, 0]);
        for (point, stone) in ["......", ".BBBB.", ".B.WB.", ".BWBB.", ".BBBB.", "......"]
            .into_iter()
            .flat_map(str::bytes)
            .enumerate()
        {
            match stone {
                b'B' => board.0[0] |= 1 << point,
                b'W' => board.0[1] |= 1 << point,
                _ => {}
            }
        }
        let goal = 1 << 20;
        let bridge = 14;
        let region = goal | (1 << bridge) | (1 << 15);
        for escape in [false, true] {
            let mut board = board;
            if escape {
                board.0[0] &= !(1 << 16);
            }
            let mut grid = Grid::new(6, 6, region).unwrap();
            grid.validate(board, goal).unwrap();
            grid.anchor_walls(board, goal);
            assert_eq!(grid.enclosed_target_is_dead(board, goal), !escape);
            if escape {
                let joined = grid.place(board, Side::Defense, bridge).unwrap();
                let mut ctx = BoardContext::new(grid, 100);
                assert_eq!(
                    ctx.evaluate_board_life(joined, goal),
                    Ok(Some(Side::Defense))
                );
            } else {
                let filled = grid.place(board, Side::Attack, bridge).unwrap();
                assert_eq!(filled.stones(Side::Defense), 0);
            }
        }
    }

    #[test]
    fn a_remote_capturable_attacker_does_not_block_the_inner_shape_check() {
        let mut config = surrounded_target();
        let corner = 1 | (1 << 1) | (1 << 8);
        let mut grid = Grid::new(8, 7, corner | (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));

        config.board.0[Side::Attack as usize] |= 1;
        grid.validate(config.board, config.goals).unwrap();
        grid.anchor_walls(config.board, config.goals);
        let target = config.board.stones(Side::Defense);
        let empty = grid.on_board & !config.board.occupied();
        let wall = grid.external_stones(config.board, empty, Side::Attack);
        let liberties = grid.adjacent(target) & empty;
        assert_eq!(
            grid.enclosure_shape(config.board, target, empty, liberties, wall),
            Some((1 << 18, true))
        );
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
    }

    #[test]
    fn extending_the_wall_separates_a_removable_attacker_from_the_inner_eye() {
        // . A . D A - -    + closes the gap. A dash is outside the move area.
        // D D D D A - .    The three-point pocket is separate from the gap.
        // D D D . + . A    The rightmost A remains removable after closure.
        let goals = 1 << 3;
        let target = goals | (0b1111 << 7) | (0b111 << 14);
        let remote = 1 << 20;
        let board = Board([(1 << 1) | (1 << 4) | (1 << 11) | remote, target]);
        let mut grid = Grid::new(7, 3, 0b111 | (1 << 13) | (0b1111 << 17)).unwrap();
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        assert!(!grid.enclosed_target_is_dead(board, goals));
        let closed = grid.place(board, Side::Attack, 18).unwrap();
        let empty = grid.on_board & !closed.occupied();
        let wall = grid.external_stones(closed, empty, Side::Attack);
        assert_ne!(wall & (1 << 18), 0);
        assert_eq!(wall & remote, 0);
        assert!(grid.enclosed_target_is_dead(closed, goals));
        let mut without_remote = closed;
        without_remote.0[Side::Attack as usize] &= !remote;
        assert!(grid.enclosed_target_is_dead(without_remote, goals));
    }

    #[test]
    fn an_enclosed_attacker_need_not_share_a_liberty_with_the_target() {
        // . A D . D    The only target liberty is at 3. The removable
        // A A D D D    attackers touch the target but breathe only at 0.
        // D D D D D
        let corner = (1 << 1) | (1 << 5) | (1 << 6);
        let grid = Grid::new(5, 3, corner | 1 | (1 << 3)).unwrap();
        let target = grid.on_board & !grid.region;
        let board = Board([corner, target]);
        grid.validate(board, 1 << 2).unwrap();
        assert_eq!(grid.adjacent(target) & !board.occupied(), 1 << 3);
        assert!(!grid.enclosed_target_is_dead(board, 1 << 2));
    }

    #[test]
    fn an_empty_region_reaching_an_outside_point_is_excluded() {
        let mut config = surrounded_target();
        config.board.0[Side::Attack as usize] &= !(1 << 17);
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
    }

    #[test]
    fn adjacent_exterior_liberty_candidates_can_be_filled_without_an_inner_eye() {
        let mut config = surrounded_target();
        config.board.0[Side::Defense as usize] &= !(1 << 26);
        let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 26) | (1 << 27) | (1 << 28)).unwrap();
        grid.anchor_walls(config.board, config.goals);
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
        assert_defense_cannot_live(&grid, config);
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
        assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
        let mut search = Search::new(grid, 100_000, true);
        let value = search.dfpn_value(Position::root(config), &mut Epoch::default());
        assert_eq!(value, Ok(Value::Alive));
    }
}
