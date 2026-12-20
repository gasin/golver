//! Board-only life and death checks. Revisit adjudication belongs to Search::inspect.

use super::{points, Bits, Board, BoardContext, Config, Result, Side};
use smallvec::SmallVec;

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
            let mut other = defenders & !target;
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
        // Enclosure derives the current wall from the full board. Only
        // the life test uses a local cache key.
        if c.goals == 0 || self.grid.enclosed_target_is_dead(c.board, c.goals) {
            return Ok(Some(Side::Attack));
        }
        self.life(c, cache_life)
    }

    pub(super) fn life(&mut self, c: Config, cache_life: bool) -> Result<Option<Side>> {
        let key = self.grid.terminal_key(c);
        if cache_life {
            if let Some(&value) = self.life_cache.get(&key) {
                return Ok(value);
            }
        }
        let alive = self.evaluate_board_life(key.0, key.1)?;
        if cache_life {
            self.life_cache.insert(key, alive);
        }
        Ok(alive)
    }

    pub(super) fn evaluate_board_life(
        &mut self,
        board: Board,
        goals: Bits,
    ) -> Result<Option<Side>> {
        for goal in points(goals) {
            let target = self.grid.block(goal, board.stones(Side::Defense));
            let liberties = self.grid.adjacent(target) & !board.occupied();
            let mut joined = SmallVec::<[Board; 2]>::new();
            for placement in self.grid.shared_eye_joins(board, target, liberties) {
                let virtual_board = placement.board;
                if self.grid.joined_chain_has_board_life(placement) {
                    return Ok(Some(Side::Defense));
                }
                joined.push(virtual_board);
            }
            if !self.capturable_chain(board, target, liberties)?
                || (liberties.count_ones() >= 2
                    && self.grid.sealed_life::<true>(board, target, liberties))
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
