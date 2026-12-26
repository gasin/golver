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
        #[cfg(test)]
        if self.bypass.enclosure {
            return false;
        }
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
        // Both bridge tests need a non-wall attacker in the reachable area.
        if dead || reachable & board.stones(Side::Attack) == 0 {
            return dead;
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
        if detached == 0 {
            return target;
        }
        let shared = liberties & self.adjacent(detached);
        if shared == 0 {
            return target;
        }
        let room = self.on_board & !(target | wall);
        // Every retained liberty must touch the same detached chain. If
        // all liberties belong to components containing an unshared one,
        // each such component either blocks the join or is discarded whole.
        let unshared = liberties & !shared;
        if unshared != 0 && shared & !self.fill_until(unshared, room, shared) == 0 {
            return target;
        }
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

    // A1 only certifies the local capture. Search must also rule out
    // a repetition on the intervening defensive move.
    pub(super) fn trapped_in_atari(&self, c: Config) -> bool {
        #[cfg(test)]
        if self.bypass.enclosure {
            return false;
        }
        let board = c.board;
        let defenders = board.stones(Side::Defense);
        let target = self.block(c.goals.trailing_zeros() as usize, defenders);
        if target.is_power_of_two() || c.goals & !target != 0 {
            return false;
        }
        let neighbors = self.adjacent(target);
        let liberty = neighbors & !board.occupied();
        if !liberty.is_power_of_two() || liberty & self.region == 0 {
            return false;
        }
        // Allow the extension even if the current ko ban forbids it.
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
        let wall = self.external_stones(board, empty, Side::Attack);
        let mut near = neighbors & attackers & !wall;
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

    // X2's ordinary table ignores the board edge. These corner positions
    // instead require a fresh history, no ko ban and no other playable space.
    // Use only for a minimax value, never as a board terminal or graph proof.
    pub(super) fn x2_bent_four_dead(&self, c: Config) -> bool {
        #[cfg(test)]
        if self.bypass.bent_four {
            return false;
        }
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
mod tests;
