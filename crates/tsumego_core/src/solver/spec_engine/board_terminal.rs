//! Board-only life and death checks. Revisit adjudication belongs to Search::inspect.

use super::{
    closed_dame::CachedTargetChain, points, Bits, Board, BoardContext, Config, Grid, Placement,
    Result, Side,
};
use smallvec::SmallVec;

/// Work already done on the exact successor, never part of the position key.
#[derive(Clone, Copy)]
pub(super) enum Checked {
    Nothing,
    Death,
    DefenseAt(usize),
}

impl Grid {
    // Only actual attacking walls separate independent rooms. Keep
    // off-mask stones and possible escape routes in the connectivity test.
    pub(super) fn attack_room(&self, chain: Bits, wall: Bits) -> Bits {
        self.connected(chain, self.on_board & !wall)
    }

    // Generation can stop at a free win. A miss only rules out the checks
    // requested here, never the complete board predicate.
    #[inline]
    pub(super) fn placement_terminal(
        &self,
        c: Config,
        placed: &Placement,
        captured: Bits,
        attack: Option<(Bits, &mut CachedTargetChain)>,
    ) -> Option<Side> {
        if c.goals == 0 {
            return Some(Side::Attack);
        }
        let chain = placed.local_chain;
        let liberties = placed.liberties;
        let outside = placed.on_wall || liberties & !self.region != 0;
        if let Some((original, target)) = attack {
            debug_assert_eq!(c.turn, Side::Defense);
            // Captures outside the region can expose other attacking chains.
            let wall = if captured & !self.region != 0 {
                self.external_stones(c.board, self.on_board & !c.board.occupied(), Side::Attack)
            } else {
                original | if outside { chain } else { 0 }
            };
            #[cfg(any(test, debug_assertions))]
            assert_eq!(wall, self.current_walls(c.board)[Side::Attack as usize]);
            return self
                .attack_encloses(c.board, c.goals, wall, target)
                .then_some(Side::Attack);
        }
        if c.turn != Side::Attack || chain & c.goals == 0 {
            return None;
        }
        if outside {
            return Some(Side::Defense);
        }
        if liberties.count_ones() < 2 {
            return None;
        }
        // Two isolated liberties are a cheap sufficient case of sealed life.
        let single_eyes = liberties & !self.adjacent(self.on_board & !chain);
        (single_eyes.count_ones() >= 2
            || self.sealed_life::<true>(c.board, chain, liberties)
            || self.shared_eye_life(c.board, chain, liberties, false, |_| {})
            || self.miai_life(c.board, chain, liberties))
        .then_some(Side::Defense)
    }

    // The full check also tries repeated attacks on unresolved virtual joins.
    fn shared_eye_life(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
        checked: bool,
        mut unresolved: impl FnMut(Board),
    ) -> bool {
        for placement in self.shared_eye_joins(board, target, liberties) {
            let joined = placement.board;
            if !checked && self.joined_chain_has_board_life(placement) {
                return true;
            }
            unresolved(joined);
        }
        false
    }
}

impl Grid {
    pub(super) fn has_two_sealed_pockets(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> bool {
        self.sealed_life::<false>(board, target, liberties)
    }

    pub(super) fn sealed_life<const LOCAL_REPLIES: bool>(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> bool {
        self.sealed_eyes::<LOCAL_REPLIES>(board, target, liberties, 0)
    }

    // With no extension, only current liberties seed an eye. For a
    // hypothetical extension, adjacent attackers can also become liberties.
    fn sealed_eyes<const LOCAL_REPLIES: bool>(
        &self,
        board: Board,
        chain: Bits,
        seeds: Bits,
        extension: Bits,
    ) -> bool {
        let attackers = board.stones(Side::Attack);
        let wall = self.walls[Side::Attack as usize].stones;
        let inside = seeds | (attackers & !wall);
        let outside = self.on_board & !(inside | chain);
        // Keep non-seeds traversable so the flood still sees any opening.
        let mut remaining = seeds & !self.adjacent(outside);
        if !LOCAL_REPLIES && remaining & remaining.wrapping_sub(1) == 0 {
            return false;
        }
        let mut found = false;
        while let Some(point) = points(remaining).next() {
            let pocket = self.block(point, inside);
            remaining &= !pocket;
            // One component cannot supply both independent eyes.
            if !LOCAL_REPLIES && !found && remaining == 0 {
                return false;
            }
            let boundary = self.adjacent(pocket) & !pocket;
            if boundary & !chain != 0 {
                continue;
            }
            // Closing the eye could capture its entire interior. Every
            // exposed point must then touch the enlarged chain. In an
            // already sealed eye only the current vacancies need to touch.
            if boundary & extension != 0 && pocket & !seeds != 0 {
                continue;
            }
            if found || (LOCAL_REPLIES && self.live_pocket(chain, pocket, pocket & attackers)) {
                return true;
            }
            found = true;
        }
        false
    }

    // Miai for life (formerly L3–L5). Only the chain being saved needs a
    // marker. Count distinct moves, even if one move joins several chains.
    pub(super) fn miai_life(&self, board: Board, target: Bits, liberties: Bits) -> bool {
        #[cfg(test)]
        if self.bypass.miai {
            return false;
        }
        let wall = self.walls[Side::Attack as usize];
        let attackers = board.stones(Side::Attack);
        let empty = self.on_board & !board.occupied();
        // Joining a permanent chain is legal, just like gaining a liberty.
        let open = empty | wall.stones | (attackers & wall.adjacent);
        let mut replies = self.miai_candidates(board, target, liberties);
        let mut found = false;
        while replies != 0 {
            let q = replies.trailing_zeros() as usize;
            replies &= replies - 1;
            let neighbors = self.edges[q];
            let surrounded = neighbors & open == 0;
            if !found && replies == 0 {
                // A neighboring attacker with another liberty also suffices.
                // This shortcut must never discard one of a pair of replies.
                let connected = neighbors & attackers;
                if !surrounded
                    || (connected != 0 && self.adjacent(connected) & empty & !(1 << q) != 0)
                {
                    return false;
                }
            }
            if self.life_extension(board, target, q) {
                // A surrounded play might still capture or join a chain
                // with air. Check the actual move. A ko ban cannot cover
                // q: a stone captured there would have joined the target.
                if found || (surrounded && self.place(board, Side::Attack, q).is_none()) {
                    return true;
                }
                found = true;
            }
        }
        false
    }

    // Call after ruling out two existing eyes. A move q that joins no
    // partner must close an eye next to q. Take a point r of that eye
    // adjacent to q. On the square grid none of r's other neighbors can
    // touch q. Each must be in the target or touch it already, since even
    // captured stones in a newly closed eye must touch the enlarged chain.
    pub(super) fn miai_candidates(&self, board: Board, target: Bits, liberties: Bits) -> Bits {
        let defenders = board.stones(Side::Defense);
        let others = defenders & !target;
        let space = self.region & !(defenders | self.walls[Side::Attack as usize].stones);
        let allowed = target | (space & self.adjacent(target));
        let eye_points = space & !self.adjacent(self.on_board & !allowed);
        liberties & self.region & self.adjacent(others | eye_points)
    }

    // Enumerate all winning moves without the candidate filter for comparison.
    #[cfg(test)]
    pub(super) fn life_extensions(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> impl Iterator<Item = usize> + '_ {
        points(liberties & self.region).filter(move |&q| self.life_extension(board, target, q))
    }

    #[inline]
    fn life_extension(&self, board: Board, target: Bits, q: usize) -> bool {
        let defenders = board.stones(Side::Defense);
        let others = defenders & !target;
        let empty = self.on_board & !board.occupied();
        let point = 1 << q;
        let mut joined = target | point;
        let mut border = self.adjacent(target) | self.edges[q];
        let mut neighbors = self.edges[q] & others;
        while let Some(p) = points(neighbors).next() {
            let partner = self.block(p, others);
            neighbors &= !partner;
            let adjacent = self.adjacent(partner);
            let air = adjacent & empty;
            if air & !self.region != 0 {
                return true;
            }
            // q is a liberty of every partner. A second liberty is
            // necessary for the partner to survive the first attack.
            if air != point {
                joined |= partner;
                border |= adjacent;
            }
        }
        let wall = self.walls[Side::Attack as usize].stones;
        let seeds = border & self.region & !(defenders | point | wall);
        self.sealed_eyes::<false>(board, joined, seeds, point)
    }

    fn touches_multiple_edges(&self, region: Bits) -> bool {
        let top = (1 << self.width) - 1;
        let bottom = top << (self.edges.len() - self.width);
        [!self.has_west, !self.has_east, top, bottom]
            .into_iter()
            .filter(|&edge| edge & region != 0)
            .nth(1)
            .is_some()
    }

    pub(super) fn shared_eye_joins(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> impl Iterator<Item = Placement> + '_ {
        let empty = self.on_board & !board.occupied();
        let defenders = board.stones(Side::Defense);
        let pairs = liberties & self.adjacent(liberties) & self.region;
        #[cfg(test)]
        let pairs = if self.bypass.shared_eye { 0 } else { pairs };
        points(pairs).filter_map(move |first| {
            let second = self.edges[first] & empty;
            if !second.is_power_of_two() || second & pairs == 0 || second < 1 << first {
                return None;
            }
            let second_point = second.trailing_zeros() as usize;
            let pair = (1 << first) | second;
            if self.edges[second_point] & empty != 1 << first || self.touches_multiple_edges(pair) {
                return None;
            }
            let partner_boundary = self.adjacent(pair) & !(pair | target);
            if partner_boundary == 0 || partner_boundary & !defenders != 0 {
                return None;
            }
            let partner = self.block(partner_boundary.trailing_zeros() as usize, defenders);
            if partner_boundary & !partner != 0 || pair & !self.adjacent(partner) != 0 {
                return None;
            }

            // One attacking move cannot remove either chain or occupy both
            // points. The defender can join at the other point, capturing an
            // intruder if present and preserving the shared eye.
            self.place_with_liberties(board, Side::Defense, first)
        })
    }

    pub(super) fn joined_chain_has_board_life(&self, joined: Placement) -> bool {
        joined.on_wall
            || joined.liberties & !self.region != 0
            || self.has_two_sealed_pockets(joined.board, joined.local_chain, joined.liberties)
    }

    // Test whether a defending chain can be captured before any other chain
    // needs to be removed. Consider the attacking blocks after filling its
    // liberties. Any block with no other liberty needs the final capture to
    // stay on the board, so at most one such block can be filled.
    pub(super) fn can_fill_liberties(&self, board: Board, liberties: Bits) -> bool {
        if liberties.is_power_of_two() {
            return true;
        }
        let wall = self.walls[Side::Attack as usize];
        let attack_after = (board.stones(Side::Attack) | liberties) & !wall.stones;
        let empty_after = !board.occupied() & !liberties;
        // A liberty beside surviving air or the wall cannot belong to
        // a sealed chain. Two sealed chains require two remaining seeds.
        // Flood through all liberties so these air routes stay visible.
        let mut rest = liberties & !(wall.adjacent | self.adjacent(empty_after & self.on_board));
        if rest & rest.wrapping_sub(1) == 0 {
            return true;
        }
        let mut sealed = false;
        while let Some(q) = points(rest).next() {
            let block = self.block(q, attack_after);
            rest &= !block;
            if block & wall.adjacent == 0 && self.adjacent(block) & empty_after == 0 {
                if sealed {
                    return false;
                }
                sealed = true;
            }
        }
        true
    }

    // Apply the result of the certified filling sequence. Defending chains
    // never gain stones, so they are removed whole and never split or merge.
    pub(super) fn fill_liberties(&self, mut board: Board, liberties: Bits) -> Board {
        board.0[Side::Attack as usize] |= liberties;
        let empty_after = !board.occupied();
        let wall = self.walls[Side::Defense as usize];
        let mut affected =
            self.adjacent(liberties) & board.stones(Side::Defense) & !wall.stones & !wall.adjacent;
        while let Some(q) = points(affected).next() {
            let block = self.block(q, board.stones(Side::Defense) & !wall.stones);
            affected &= !block;
            if block & wall.adjacent == 0 && self.adjacent(block) & empty_after == 0 {
                board.0[Side::Defense as usize] &= !block;
            }
        }
        board
    }
}

impl BoardContext {
    pub(super) fn capturable(&mut self, board: Board, goal: usize) -> Result<bool> {
        let target = self.grid.block(goal, board.stones(Side::Defense));
        let liberties = self.grid.adjacent(target) & !board.occupied();
        self.capturable_chain(board, target, liberties)
    }

    fn capturable_chain(
        &mut self,
        mut board: Board,
        target: Bits,
        mut liberties: Bits,
    ) -> Result<bool> {
        let wall = self.grid.walls[Side::Defense as usize];
        let mut room = None;
        loop {
            self.charge_attack()?;
            let defenders = board.stones(Side::Defense) & !wall.stones;
            if target & (wall.adjacent | wall.stones) != 0 || liberties & !self.grid.region != 0 {
                return Ok(false);
            }
            if self.grid.can_fill_liberties(board, liberties) {
                return Ok(true);
            }

            // In any successful attack there has to be a first chain that can
            // be captured by filling its liberties. Extra plays before the
            // first capture cannot give a sealed block a new liberty.
            // Only captures in the same room can free a local liberty.
            // Compute its boundary lazily, before the first simulated capture.
            let mut other = defenders & !target;
            if other != 0 {
                other &= *room.get_or_insert_with(|| {
                    let attack = self.grid.external_stones(
                        board,
                        self.grid.on_board & !board.occupied(),
                        Side::Attack,
                    );
                    self.grid.attack_room(target, attack)
                });
            }
            let next_capture = loop {
                let Some(point) = points(other).next() else {
                    return Ok(false);
                };
                let block = self.grid.block(point, other);
                other &= !block;
                let liberties = self.grid.adjacent(block) & !board.occupied();
                if block & wall.adjacent == 0
                    && liberties & !self.grid.region == 0
                    && self.grid.can_fill_liberties(board, liberties)
                {
                    break liberties;
                }
            };
            // Taking any eligible chain preserves the other eligible captures.
            // Each added stone has a liberty in that removed chain, outside
            // the liberties of every remaining defending chain. A block it
            // joins therefore cannot become sealed. Filling the liberties of
            // another chain never occupies those freed intersections.
            board = self.grid.fill_liberties(board, next_capture);
            // Filling liberties only removes whole chains, so a surviving
            // target cannot change shape during this test.
            if board.stones(Side::Defense) & target == 0 {
                return Ok(true);
            }
            liberties = self.grid.adjacent(target) & !board.occupied();
        }
    }

    pub(super) fn terminal(&mut self, c: Config, cache_life: bool) -> Result<Option<Side>> {
        self.finish_terminal(c, cache_life, Checked::Nothing)
    }

    pub(super) fn finish_terminal(
        &mut self,
        c: Config,
        cache_life: bool,
        checked: Checked,
    ) -> Result<Option<Side>> {
        // Death always uses the full board. Only life can use a local key.
        if !matches!(checked, Checked::Death)
            && (c.goals == 0 || self.grid.enclosed_target_is_dead(c.board, c.goals))
        {
            return Ok(Some(Side::Attack));
        }
        let key = self.grid.terminal_key(c);
        if cache_life {
            if let Some(&value) = self.life_cache.get(&key) {
                return Ok(value);
            }
        }
        // A cropped life board may have different neighbors and liberties.
        let checked_point = match checked {
            Checked::DefenseAt(q) if key.0 == c.board => 1 << q,
            _ => 0,
        };
        let alive = self.board_life(key.0, key.1, checked_point)?;
        if cache_life {
            self.life_cache.insert(key, alive);
        }
        Ok(alive)
    }

    #[cfg(test)]
    pub(super) fn evaluate_board_life(
        &mut self,
        board: Board,
        goals: Bits,
    ) -> Result<Option<Side>> {
        self.board_life(board, goals, 0)
    }

    fn board_life(
        &mut self,
        board: Board,
        goals: Bits,
        checked_point: Bits,
    ) -> Result<Option<Side>> {
        let mut remaining = goals;
        while let Some(goal) = points(remaining).next() {
            let target = self.grid.block(goal, board.stones(Side::Defense));
            // Merged markers have the same liberties and virtual joins.
            // Keep the marker set intact for capture and revisit checks.
            remaining &= !target;
            let liberties = self.grid.adjacent(target) & !board.occupied();
            // Generation uses only the local segment of a chain on a wall.
            let checked = target & checked_point != 0
                && target & self.grid.walls[Side::Defense as usize].stones == 0;
            let mut joined = SmallVec::<[Board; 2]>::new();
            if self
                .grid
                .shared_eye_life(board, target, liberties, checked, |b| joined.push(b))
            {
                return Ok(Some(Side::Defense));
            }
            if !self.capturable_chain(board, target, liberties)?
                || (!checked
                    && liberties.count_ones() >= 2
                    && (self.grid.sealed_life::<true>(board, target, liberties)
                        || self.grid.miai_life(board, target, liberties)))
            {
                return Ok(Some(Side::Defense));
            }
            for virtual_board in joined {
                if !self.capturable(virtual_board, goal)? {
                    return Ok(Some(Side::Defense));
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::Move;

    #[test]
    fn resuming_after_generation_matches_a_fresh_board_check() {
        let mut checked_moves = 0;
        let mut early_moves = 0;
        let mut cropped = 0;
        let mut multiple = 0;
        for layout in 0..3u32.pow(9) {
            let mut cells = layout;
            let mut board = Board([0; 2]);
            for q in 0..9 {
                let stone = cells % 3;
                cells /= 3;
                if stone != 0 {
                    board.0[stone as usize - 1] |= 1 << q;
                }
            }
            let defenders = board.stones(Side::Defense);
            let one = defenders & defenders.wrapping_neg();
            // Vary the move domain deterministically with the stone layout.
            let partial = (layout.wrapping_mul(1_664_525) ^ (layout >> 3)) as Bits & 511;
            for region in [511, partial] {
                let mut grid = Grid::new(3, 3, region).unwrap();
                if grid.validate(board, one).is_err() {
                    continue;
                }
                let mut all = 0;
                let mut rest = defenders;
                while rest != 0 {
                    let q = rest.trailing_zeros() as usize;
                    rest &= !grid.block(q, rest);
                    all |= 1 << q;
                }
                for goals in [one, all] {
                    grid.anchor_walls(board, goals);
                    let ctx = BoardContext::new(grid.clone(), 100_000);
                    let mut cold = BoardContext::new(grid.clone(), 100_000);
                    let mut resumed = BoardContext::new(grid.clone(), 100_000);
                    let walls = grid.current_walls(board);
                    for turn in [Side::Attack, Side::Defense] {
                        let c = Config {
                            board,
                            turn,
                            goals,
                            ban: None,
                        };
                        for child in
                            ctx.plays_with_walls(c, true, region, walls, turn == Side::Attack)
                        {
                            let Move::Play(q) = child.movement else {
                                continue;
                            };
                            let after = child.config;
                            let winner = cold.terminal(after, false).unwrap();
                            if let Some(early) = child.terminal {
                                early_moves += 1;
                                assert_eq!(Some(early), winner, "{c:?} {q} {region}");
                                continue;
                            }
                            let done = match turn {
                                Side::Attack => Checked::Death,
                                Side::Defense => Checked::DefenseAt(q),
                            };
                            assert_eq!(
                                resumed.finish_terminal(after, false, done).unwrap(),
                                winner,
                                "{c:?} {q} {region}"
                            );
                            cropped += usize::from(grid.terminal_key(after).0 != after.board);
                            multiple += usize::from(after.goals.count_ones() > 1);
                            checked_moves += 1;
                        }
                    }
                    if one == all {
                        break;
                    }
                }
            }
        }
        assert!(early_moves > 0 && checked_moves > 0 && cropped > 0 && multiple > 0);
    }
}
