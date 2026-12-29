use super::{points, Bits, Board, Config, Grid, Side};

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
    // All surviving markers are in target and its sole liberty is playable.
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
        // A1 alone needs one real chain carrying every surviving marker.
        if cached.0 & goals == 0 {
            cached.0 = self.block(goals.trailing_zeros() as usize, board.stones(Side::Defense));
        }
        let target = cached.0;
        let empty = self.on_board & !board.occupied();
        if goals & !target == 0 {
            let liberties = self.adjacent(target) & empty;
            if liberties & !self.region == 0
                && liberties.is_power_of_two()
                && self.trapped_in_atari(board, target, liberties, wall)
            {
                return true;
            }
        }
        self.sealed_groups_dead(board, goals, target, wall, empty, 0)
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

    // Every surviving target must lie in a sealed component that the
    // attacker can clear. Do not combine separate single-target verdicts:
    // their winning strategies need not be compatible.
    fn sealed_groups_dead(
        &self,
        board: Board,
        mut goals: Bits,
        target: Bits,
        wall: Bits,
        empty: Bits,
        bent: Bits,
    ) -> bool {
        // Only the last target chain is a fixed boundary outside XQ.
        // Losing one of several chains can expose an unfillable liberty
        // for a survivor. Keep the original move mask in that case.
        let defense = board.stones(Side::Defense);
        let mut area = self.region & !wall;
        if goals & !target == 0 {
            area |= target;
        }
        let attackers = board.stones(Side::Attack);
        let outside = self.on_board & !(area | wall);
        let wall_neighbors = self.adjacent(wall);
        if goals & !area != 0 {
            return false;
        }
        while let Some(p) = points(goals).next() {
            let room = self.block(p, area);
            if room & self.walls[Side::Defense as usize].stones != 0
                || self.adjacent(room) & outside != 0
            {
                return false;
            }
            let seeds = goals & room;
            goals &= !room;
            let defenders = room & defense;
            if !self.room_can_fit_two_eyes(room, wall_neighbors, defenders) {
                continue;
            }
            let inside = room & attackers;
            let holes = room & empty & !wall_neighbors & !self.adjacent(inside);
            if holes.count_ones() > MAX_POCKET + 1 {
                return false;
            }
            // A direct pair always uses wall-adjacent points. No such
            // point can belong to a pocket enclosed by a defending chain.
            let loose = if inside == 0 {
                0
            } else {
                inside & !self.reserve_wall_connections(board, empty, room, wall).0
            };
            // K2/K4 change protection only. The eye test must keep the
            // original room, paths and holes on both attempts.
            let bounded = |unprotected| {
                self.room_has_at_most_one_eye(room, defenders, inside, holes, unprotected, bent)
            };
            if bounded(loose)
                || self.one_eye_after_wall_fill(room & !defenders, inside, wall_neighbors)
            {
                continue;
            }
            if loose == 0 {
                return false;
            }
            let (extended, _) = self.extend_closed_wall(board, empty, wall, room, seeds);
            let left = inside & !extended;
            if left == loose || !bounded(left) {
                return false;
            }
        }
        true
    }

    // For the death bound only, give every vacant point alongside
    // the real attacking wall to the defender. No actual moves are made.
    fn one_eye_after_wall_fill(&self, space: Bits, inside: Bits, wall_neighbors: Bits) -> bool {
        let margin = space & wall_neighbors & !inside;
        let pocket = space & !margin;
        if margin == 0
            || pocket & !inside == 0
            || pocket.count_ones() > MAX_POCKET
            || self.adjacent(pocket) & margin == 0
            || self.block(pocket.trailing_zeros() as usize, pocket) != pocket
        {
            return false;
        }
        // A virtual fill that captures an attacker changes the shape.
        // Leave such cases to search.
        let mut remaining = inside;
        while let Some(p) = points(remaining).next() {
            let chain = self.block(p, inside);
            if self.adjacent(chain) & pocket & !inside == 0 {
                return false;
            }
            remaining &= !chain;
        }
        self.at_most_one_eye(pocket, inside)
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
            let seed = neighbors & neighbors.wrapping_neg();
            self.connects_around(p, seed, room)
        })
    }

    fn room_can_fit_two_eyes(&self, room: Bits, wall_neighbors: Bits, defenders: Bits) -> bool {
        self.has_separate_eyes(self.room_eye_candidates(room, wall_neighbors, defenders))
    }

    // Every unprotected attacker must belong to the same bounded pocket.
    fn room_has_at_most_one_eye(
        &self,
        room: Bits,
        defenders: Bits,
        inside: Bits,
        holes: Bits,
        loose: Bits,
        bent: Bits,
    ) -> bool {
        let paths = room & !inside;
        if loose == 0 {
            if holes.count_ones() <= 1 {
                return true;
            }
            if holes.count_ones() == 2 && self.adjacent(holes) & holes == 0 {
                return points(holes).any(|p| !self.connects_around(p, holes, paths));
            }
        }

        // A loose attacker fixes the only possible pocket. Without one,
        // we still require all but at most one hole to be in the pocket.
        let mut seeds = if loose != 0 {
            loose & loose.wrapping_neg()
        } else {
            holes
        };
        for _ in 0..2 {
            let Some(p) = points(seeds).next() else { break };
            let pocket = self.block(p, room & !defenders);
            seeds &= !pocket;
            let other = holes & !pocket;
            if loose & !pocket != 0
                || pocket.count_ones() > MAX_POCKET
                || (loose == 0 && other.count_ones() > 1)
            {
                continue;
            }
            let border = self.adjacent(pocket) & !pocket;
            if border == 0 || border & !defenders != 0 {
                continue;
            }
            // Treat the pocket's bordering chains as one only for this
            // upper bound. An exterior eye can connect to any of them.
            if pocket != bent && !self.at_most_one_eye(pocket, pocket & loose) {
                continue;
            }
            if other.count_ones() <= 1 {
                if other == 0
                    || !self.connects_around(other.trailing_zeros() as usize, border, paths)
                {
                    return true;
                }
                continue;
            }
            // With several exterior holes, require isolated false eyes.
            // Even allowing all intruders to disappear and all other holes
            // to be filled, each point must be needed to connect its rim.
            return self.adjacent(other) & !defenders == 0
                && points(other).all(|q| !self.connects_around(q, border, room));
        }
        false
    }

    fn connects_around(&self, point: usize, seed: Bits, paths: Bits) -> bool {
        let keep = !(1 << point);
        let neighbors = self.edges[point];
        neighbors & !self.fill_until(seed & keep, paths & keep, neighbors) == 0
    }

    // A bent four counts as one eye only for a fresh minimax query.
    // Keep ordinary board terminal checks and first-move lists independent.
    pub(super) fn corner_bent_four_dead(&self, c: Config) -> bool {
        #[cfg(test)]
        if self.bypass.bent_four {
            return false;
        }
        if c.ban.is_some() || c.goals == 0 {
            return false;
        }
        let defenders = c.board.stones(Side::Defense);
        let empty = self.on_board & !c.board.occupied();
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
            let target = self.block(c.goals.trailing_zeros() as usize, defenders);
            if free & !area == 0
                && c.goals & !target == 0
                && self.adjacent(area) & !(area | target) == 0
                && self.adjacent(target) & empty & !area == 0
            {
                return true;
            }
            let wall = self.external_stones(c.board, empty, Side::Attack);
            if self.sealed_groups_dead(c.board, c.goals, target, wall, empty, area) {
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

    fn has_separate_eyes(&self, mut eyes: impl Iterator<Item = usize>) -> bool {
        let Some(first) = eyes.next() else {
            return false;
        };
        let Some(second) = eyes.next() else {
            return false;
        };
        // No three intersections on the square grid are pairwise adjacent.
        self.edges[first] & (1 << second) == 0 || eyes.next().is_some()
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
