//! Grid geometry, connectivity, placement and setup validation.
#[cfg(test)]
use super::Bypass;
use super::{points, Bits, Board, Grid, Placement, Side, Wall};

impl Grid {
    pub(in crate::solver) fn contains_move_point(&self, point: usize) -> bool {
        point < Bits::BITS as usize && self.region & (1 << point) != 0
    }

    pub(in crate::solver) fn new(
        width: usize,
        height: usize,
        region: Bits,
    ) -> std::result::Result<Self, &'static str> {
        let size = width.checked_mul(height).ok_or("invalid size")?;
        if size == 0 || size > 128 || width > 26 || height > 26 {
            return Err("reference grid needs 1–128 intersections and SGF coordinates");
        }
        if size < 128 && region >> size != 0 {
            return Err("region is outside grid");
        }
        let mut edges = vec![0; size];
        let mut has_west = 0;
        let mut has_east = 0;
        for (i, neighbors) in edges.iter_mut().enumerate() {
            if i % width > 0 {
                *neighbors |= 1 << (i - 1);
                has_west |= 1 << i;
            }
            if i % width + 1 < width {
                *neighbors |= 1 << (i + 1);
                has_east |= 1 << i;
            }
            if i >= width {
                *neighbors |= 1 << (i - width);
            }
            if i + width < size {
                *neighbors |= 1 << (i + width);
            }
        }
        let on_board = Bits::MAX >> (Bits::BITS as usize - size);
        let diagonals = (0..size)
            .map(|p| {
                let bit = 1u128 << p;
                let horizontal = ((bit & has_west) >> 1) | ((bit & has_east) << 1);
                ((horizontal << width) | (horizontal >> width)) & on_board
            })
            .collect();
        Ok(Self {
            diagonals,
            edges,
            region,
            width,
            on_board,
            has_west,
            has_east,
            walls: [Wall::default(); 2],
            terminal_area: None,
            #[cfg(test)]
            bypass: Bypass::default(),
        })
    }

    #[inline(always)]
    pub(super) fn adjacent(&self, block: Bits) -> Bits {
        if self.on_board <= u64::MAX as Bits {
            return Bits::from(self.neighbors64(block as u64) & self.on_board as u64);
        }
        self.neighbors128(block) & self.on_board
    }

    // Like neighbors64, leave masking the last row to the caller.
    #[inline]
    fn neighbors128(&self, block: Bits) -> Bits {
        // Grid::new caps the width at 26. Tell the compiler the shift
        // cannot move a full 64-bit word, even on a two-word board.
        let stride = self.width & 63;
        ((block & self.has_west) >> 1)
            | ((block & self.has_east) << 1)
            | (block >> stride)
            | (block << stride)
    }

    // The caller masks out the row below the board.
    #[inline]
    fn neighbors64(&self, block: u64) -> u64 {
        ((block & self.has_west as u64) >> 1)
            | ((block & self.has_east as u64) << 1)
            | (block >> self.width)
            | (block << self.width)
    }

    pub(super) fn block(&self, p: usize, side: Bits) -> Bits {
        // The neighbor table gives the first expansion for a single seed.
        let seed = 1 << p;
        let neighbors = self.edges[p] & side;
        if neighbors == 0 {
            return seed;
        }
        self.connected(seed | neighbors, side)
    }

    #[inline]
    pub(super) fn connected(&self, block: Bits, side: Bits) -> Bits {
        self.fill_until(block, side, 0)
    }

    // A nonzero goal permits an early return once all requested points
    // are reached. With no goal the caller needs the entire component.
    #[inline(always)]
    pub(super) fn fill_until(&self, mut block: Bits, side: Bits, goal: Bits) -> Bits {
        let allowed = side & self.on_board;
        if (block | allowed | goal) <= u64::MAX as Bits {
            let mut reached = block as u64;
            loop {
                let next = reached | (self.neighbors64(reached) & allowed as u64);
                if next == reached || (goal != 0 && goal as u64 & !next == 0) {
                    return Bits::from(next);
                }
                reached = next;
            }
        }
        loop {
            let next = block | (self.neighbors128(block) & allowed);
            if next == block || (goal != 0 && goal & !next == 0) {
                return next;
            }
            block = next;
        }
    }

    pub(super) fn place(&self, b: Board, side: Side, p: usize) -> Option<Board> {
        self.place_with_liberties(b, side, p)
            .map(|placement| placement.board)
    }

    pub(super) fn place_with_liberties(
        &self,
        mut b: Board,
        side: Side,
        p: usize,
    ) -> Option<Placement> {
        let bit = 1 << p;
        if bit & self.region & !b.occupied() == 0 {
            return None;
        }
        let own = side as usize;
        let opp = side.other() as usize;
        b.0[own] |= bit;
        let opponent_wall = self.walls[opp];
        let mut candidates =
            self.edges[p] & b.0[opp] & !opponent_wall.stones & !opponent_wall.adjacent;
        // All other opposing blocks keep their liberties on a valid board.
        while let Some(q) = points(candidates).next() {
            let block = self.block(q, b.0[opp] & !opponent_wall.stones);
            candidates &= !block;
            if block & opponent_wall.adjacent == 0 && self.adjacent(block) & !b.occupied() == 0 {
                b.0[opp] &= !block;
            }
        }
        self.finish_placement(b, side, p)
    }

    pub(super) fn finish_placement(&self, b: Board, side: Side, p: usize) -> Option<Placement> {
        let own_wall = self.walls[side as usize];
        let local_chain = self.block(p, b.stones(side) & !own_wall.stones);
        let on_wall = local_chain & own_wall.adjacent != 0;
        let liberties = self.adjacent(local_chain) & !b.occupied();
        (on_wall || liberties != 0).then_some(Placement {
            board: b,
            local_chain,
            liberties,
            on_wall,
        })
    }

    pub(in crate::solver) fn validate(
        &self,
        b: Board,
        targets: Bits,
    ) -> std::result::Result<(), &'static str> {
        let size = self.edges.len();
        if b.0[0] & b.0[1] != 0 || (size < 128 && b.occupied() >> size != 0) {
            return Err("invalid stone placement");
        }
        if targets == 0 || targets & !b.stones(Side::Defense) != 0 {
            return Err("targets must be nonempty defending stones");
        }
        for stones in b.0 {
            let mut unseen = stones;
            while let Some(q) = points(unseen).next() {
                let block = self.block(q, stones);
                unseen &= !block;
                if self.adjacent(block) & !b.occupied() == 0 {
                    return Err("initial block has no liberties");
                }
                if (block & targets).count_ones() > 1 {
                    return Err("a target block has multiple representatives");
                }
            }
        }
        Ok(())
    }
}
