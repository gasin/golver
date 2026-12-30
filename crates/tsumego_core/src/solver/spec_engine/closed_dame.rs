use super::{points, Bits, Board, Grid, Side};

#[cfg(test)]
mod pocket_oracle;

const MAX_POCKET: u32 = 6;
static LIVE_POCKETS: &[(u32, u64)] = include!(concat!(env!("OUT_DIR"), "/live_pocket_table.rs"));
static POCKET_TABLE: &[(u32, u64)] = include!(concat!(env!("OUT_DIR"), "/pocket_table.rs"));

// The actual chain is reusable between sibling attacks until captured.
// Never cache the room or its eyes: a sibling can change the wall.
#[derive(Default)]
pub(super) struct CachedTargetChain(Bits);

impl Grid {
    // All markers in this real room are in target and its sole liberty is playable.
    // Check the extension even if a ban would currently prevent it.
    pub(super) fn trapped_in_atari(
        &self,
        board: Board,
        target: Bits,
        liberty: Bits,
        wall: Bits,
    ) -> bool {
        if target.is_power_of_two() {
            return false;
        }
        // The extension joins the target and cannot create a single-stone ko.
        let q = liberty.trailing_zeros() as usize;
        if let Some(z) = self.place_with_liberties(board, Side::Defense, q) {
            if z.on_wall || !z.liberties.is_power_of_two() || z.liberties & self.region == 0 {
                return false;
            }
        }
        // Elsewhere, only capturing a neighboring attacker can give
        // the target air. A new ban can only be on a vacated stone.
        let attackers = board.stones(Side::Attack);
        let empty = self.on_board & !board.occupied();
        let mut near = self.adjacent(target) & attackers & !wall;
        while let Some(p) = points(near).next() {
            let chain = self.block(p, attackers);
            near &= !chain;
            let air = self.adjacent(chain) & empty;
            if air.is_power_of_two() && air != liberty && air & self.region != 0 {
                return false;
            }
        }
        true
    }

    /// The attacker can kill the enclosed target, even if the defender plays first.
    pub(super) fn enclosed_target_is_dead(&self, board: Board, goals: Bits) -> bool {
        let wall = self.external_stones(board, self.on_board & !board.occupied(), Side::Attack);
        self.attack_encloses(board, goals, wall, &mut CachedTargetChain::default())
    }

    pub(super) fn attack_encloses(
        &self,
        board: Board,
        goals: Bits,
        wall: Bits,
        cached: &mut CachedTargetChain,
    ) -> bool {
        #[cfg(test)]
        if self.bypass.enclosure {
            return false;
        }
        if goals == 0 {
            return false;
        }
        // A sibling capture can change which of the marked chains survives.
        if cached.0 & goals == 0 {
            cached.0 = self.block(goals.trailing_zeros() as usize, board.stones(Side::Defense));
        }
        let target = cached.0;
        self.all_marked_rooms_dead(board, goals, target, wall, 0)
    }

    // One reservation set for the entire sealed component. K4 runs before
    // K2. All markers seed the flood even when a connection splits the room.
    fn extend_closed_wall(
        &self,
        board: Board,
        empty: Bits,
        mut wall: Bits,
        mut area: Bits,
        seeds: Bits,
    ) -> (Bits, Bits) {
        let mut available = empty;
        let mut layer = self.reserve_suicide_bridges(board, empty, area, wall);
        loop {
            let (added, links) = layer;
            if added != 0 {
                wall |= added;
                available &= !links;
                area = self.connected(seeds, area & !wall);
            }
            if area & board.stones(Side::Attack) == 0 || (area & available).count_ones() < 2 {
                break;
            }
            layer = self.reserve_wall_connections(board, available, area, wall);
            if layer.0 == 0 {
                break;
            }
        }
        (wall, area)
    }

    // A1 and K1 can differ between rooms, but all markers in one real
    // room need a joint verdict. Virtual walls never start a new test.
    fn all_marked_rooms_dead(
        &self,
        board: Board,
        mut goals: Bits,
        target: Bits,
        wall: Bits,
        bent: Bits,
    ) -> bool {
        let empty = self.on_board & !board.occupied();
        let defense = board.stones(Side::Defense);
        while goals != 0 {
            let chain = if goals & target != 0 {
                target
            } else {
                self.block(goals.trailing_zeros() as usize, defense)
            };
            // If all remaining markers have merged, A1 can settle this
            // last room without computing its boundary.
            let room = (goals & !chain != 0).then(|| self.attack_room(chain, wall));
            let markers = room.map_or(goals, |area| goals & area);
            debug_assert_ne!(markers, 0);
            goals &= !markers;

            let mut allowed = self.region;
            if markers & !chain == 0 {
                let liberties = self.adjacent(chain) & empty;
                if liberties.is_power_of_two()
                    && liberties & self.region != 0
                    && self.trapped_in_atari(board, chain, liberties, wall)
                {
                    continue;
                }
                // Its capture leaves no local marker that could benefit
                // from outside air exposed by the vacated stones.
                allowed |= chain;
            }

            let room = room.unwrap_or_else(|| self.attack_room(chain, wall));
            if room & !allowed != 0 || room & self.walls[Side::Defense as usize].stones != 0 {
                return false;
            }
            if !self.enclosed_room_is_dead(board, room, markers, wall, bent) {
                return false;
            }
        }
        true
    }

    // K1 uses one reservation set for the whole real room. Even if the
    // virtual wall disconnects the markers, sum their eye bounds together.
    fn enclosed_room_is_dead(
        &self,
        board: Board,
        room: Bits,
        markers: Bits,
        wall: Bits,
        bent: Bits,
    ) -> bool {
        let attackers = board.stones(Side::Attack);
        let (boundary, reachable) = if room & attackers == 0 {
            (wall, room)
        } else {
            let empty = self.on_board & !board.occupied();
            self.extend_closed_wall(board, empty, wall, room, markers)
        };
        self.room_has_at_most_one_eye(
            reachable,
            reachable & board.stones(Side::Defense),
            reachable & attackers,
            self.adjacent(boundary),
            bent,
        )
    }

    // Sum the pocket bounds, saturating at two. Distinct pockets
    // cannot have adjacent candidates: any adjacent pair belongs to
    // one component. Only the first nonzero pocket needs a shape test.
    fn room_has_at_most_one_eye(
        &self,
        room: Bits,
        defenders: Bits,
        inside: Bits,
        wall_neighbors: Bits,
        bent: Bits,
    ) -> bool {
        let space = room & !(defenders | wall_neighbors);
        let mut eyes = self.room_eye_candidates(room, wall_neighbors, defenders);
        let Some((first, candidates)) = self.separate_eye_candidates(&mut eyes) else {
            return true;
        };
        let pocket = self.block(first, space);
        if candidates & !pocket != 0 || pocket.count_ones() > MAX_POCKET {
            return false;
        }
        // Restore real intruders only for the shape bound. A pocket
        // without a vacancy is outside the table's preconditions.
        let stones = pocket & inside;
        if stones == pocket {
            return false;
        }
        let one_eye = pocket == bent
            || self.at_most_one_eye(pocket, stones)
            || self.one_eye_after_links(room, pocket, stones, self.adjacent(pocket) & defenders);
        one_eye && eyes.all(|p| pocket & (1 << p) != 0)
    }

    // Return all consumed points, including a possibly adjacent second
    // point. No three intersections of a square grid are pairwise adjacent.
    fn separate_eye_candidates(
        &self,
        eyes: &mut impl Iterator<Item = usize>,
    ) -> Option<(usize, Bits)> {
        let first = eyes.next()?;
        let second = eyes.next()?;
        let mut candidates = (1 << first) | (1 << second);
        if self.edges[first] & (1 << second) != 0 {
            candidates |= 1 << eyes.next()?;
        }
        Some((first, candidates))
    }

    // For the death bound only. A vacancy is needed to join the actual
    // rim stones only if no route survives through the entire room, even
    // via capturable attackers. Never assume a choice between two links.
    fn one_eye_after_links(&self, room: Bits, pocket: Bits, inside: Bits, rim: Bits) -> bool {
        #[cfg(test)]
        if self.bypass.pocket_links {
            return false;
        }
        if rim.count_ones() < 2 {
            return false;
        }
        let seed = rim & rim.wrapping_neg();
        if self.fill_until(seed, room & !pocket, rim) & rim == rim {
            return false;
        }
        let mut links = 0;
        for p in points(pocket & !inside) {
            if self.fill_until(seed, room & !(1 << p), rim) & rim != rim {
                links |= 1 << p;
            }
        }
        let rest = pocket & !links;
        links != 0
            && rest & !inside != 0
            && self.block(rest.trailing_zeros() as usize, rest) == rest
            && self.at_most_one_eye(rest, inside)
    }

    // K1 excludes occupied defending points as eyes, not as paths.
    // A removable attacker can still become an eye. Test connectivity
    // after removing the candidate itself, without merging real chains.
    fn room_eye_candidates(
        &self,
        room: Bits,
        wall_neighbors: Bits,
        defenders: Bits,
    ) -> impl Iterator<Item = usize> + '_ {
        points(room & !(wall_neighbors | defenders)).filter(move |&p| {
            let neighbors = self.edges[p];
            self.linked_by_diagonals(p, room)
                || self.connects_around(p, neighbors & neighbors.wrapping_neg(), room)
        })
    }

    // Sufficient only. On the interior, three diagonal paths link all four
    // neighbors. At an edge or corner we need every on-board diagonal.
    fn linked_by_diagonals(&self, point: usize, room: Bits) -> bool {
        let diagonals = self.diagonals[point];
        let missing = diagonals & !room;
        self.edges[point] & !room == 0
            && diagonals != 0
            && (missing == 0 || (diagonals.count_ones() == 4 && missing.is_power_of_two()))
    }

    #[cfg(test)]
    fn room_can_fit_two_eyes(&self, room: Bits, wall_neighbors: Bits, defenders: Bits) -> bool {
        let mut eyes = self.room_eye_candidates(room, wall_neighbors, defenders);
        self.separate_eye_candidates(&mut eyes).is_some()
    }

    fn connects_around(&self, point: usize, seed: Bits, paths: Bits) -> bool {
        let keep = !(1 << point);
        let neighbors = self.edges[point];
        neighbors & !self.fill_until(seed & keep, paths & keep, neighbors) == 0
    }

    // Value shortcut after revisit adjudication. Keep trial play and
    // first-move enumeration open, even when this shape settles the value.
    pub(super) fn corner_bent_four_dead(&self, board: Board, goals: Bits) -> bool {
        #[cfg(test)]
        if self.bypass.bent_four {
            return false;
        }
        if goals == 0 {
            return false;
        }
        let defenders = board.stones(Side::Defense);
        let empty = self.on_board & !board.occupied();
        let free = self.region & empty;
        let top = (1 << self.width) - 1;
        let corners =
            (top | (top << (self.edges.len() - self.width))) & !(self.has_east & self.has_west);
        // The corner and the first point of each arm are all non-defenders.
        let candidates = corners & self.region & !(defenders | self.adjacent(defenders));
        for q in points(candidates) {
            let area = self.block(q, self.on_board & !defenders);
            if area & !self.region != 0 || !self.bent_four_pocket(area, area & free) {
                continue;
            }
            // Preserve the original shortcut even if the enclosing target
            // itself extends outside the move area.
            let target = self.block(goals.trailing_zeros() as usize, defenders);
            if free & !area == 0
                && goals & !target == 0
                && self.adjacent(area) & !(area | target) == 0
                && self.adjacent(target) & empty & !area == 0
            {
                return true;
            }
            let wall = self.external_stones(board, empty, Side::Attack);
            if self.all_marked_rooms_dead(board, goals, target, wall, area) {
                return true;
            }
        }
        false
    }

    fn bent_four_pocket(&self, area: Bits, free: Bits) -> bool {
        if area.count_ones() != 5
            || !matches!(free.count_ones(), 2 | 3)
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
        free == ends || open_corner
    }

    // Rule X bounds the pocket alone. K1 also checks exterior eyes.
    fn at_most_one_eye(&self, area: Bits, attackers: Bits) -> bool {
        self.matches_simple_pocket(area, attackers) || self.pocket_lookup(area, attackers)
    }

    fn matches_simple_pocket(&self, area: Bits, attackers: Bits) -> bool {
        match area.count_ones() {
            1 | 2 => true,
            3 => points(attackers).any(|p| (self.edges[p] & area).count_ones() == 2),
            4 => {
                let square = points(area).all(|p| (self.edges[p] & area).count_ones() == 2);
                if square {
                    // Diagonal attackers may both be captured at once, leaving two eyes.
                    attackers.count_ones() != 2 || self.adjacent(attackers) & attackers != 0
                } else {
                    // Paths use the table. Filling an empty arm of a T
                    // leaves a three-point pocket with an attacker in the middle.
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

    // L2 needs a real connection to the target at every
    // intersection, including those which can open up after capture.
    pub(super) fn live_pocket(&self, target: Bits, area: Bits, attackers: Bits) -> bool {
        #[cfg(test)]
        if self.bypass.pocket {
            return false;
        }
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
mod tests;
