//! Bit positions shared by every board layout in a small local problem.
use super::{Bits, Board, BoardLayout, Config, Grid};

struct Projection {
    mask: Bits,
    runs: [Vec<(u64, u32)>; 2],
    low_width: u32,
}

impl Projection {
    fn new(mask: Bits) -> Self {
        let low = mask as u64;
        let high = (mask >> 64) as u64;
        Self {
            mask,
            runs: [low, high].map(Self::runs),
            low_width: low.count_ones(),
        }
    }

    fn runs(mut remaining: u64) -> Vec<(u64, u32)> {
        let mut dense = 0;
        let mut runs = Vec::new();
        while remaining != 0 {
            let start = remaining.trailing_zeros();
            let len = (remaining >> start).trailing_ones();
            let run = ((1u64 << len) - 1) << start;
            runs.push((run, start - dense));
            dense += len;
            remaining &= !run;
        }
        runs
    }

    fn gather(&self, bits: Bits) -> u64 {
        let gather = |runs: &[(u64, u32)], bits| {
            runs.iter()
                .fold(0, |key, &(mask, shift)| key | ((bits & mask) >> shift))
        };
        let low = gather(&self.runs[0], bits as u64);
        let high = gather(&self.runs[1], (bits >> 64) as u64);
        low | (high << self.low_width)
    }

    fn scatter(&self, key: u64) -> Bits {
        let scatter = |runs: &[(u64, u32)], key| {
            runs.iter()
                .fold(0, |bits, &(mask, shift)| bits | ((key << shift) & mask))
        };
        let low = scatter(&self.runs[0], key);
        let high = scatter(&self.runs[1], key >> self.low_width);
        Bits::from(low) | (Bits::from(high) << 64)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "bmi2")]
    fn gather_bmi2(&self, bits: Bits) -> u64 {
        use std::arch::x86_64::_pext_u64;
        let low = self.mask as u64;
        let high = (self.mask >> 64) as u64;
        _pext_u64(bits as u64, low) | (_pext_u64((bits >> 64) as u64, high) << self.low_width)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "bmi2")]
    fn scatter_bmi2(&self, key: u64) -> Bits {
        use std::arch::x86_64::_pdep_u64;
        let low = self.mask as u64;
        let high = (self.mask >> 64) as u64;
        Bits::from(_pdep_u64(key, low)) | (Bits::from(_pdep_u64(key >> self.low_width, high)) << 64)
    }
}

pub(super) struct PackedLayout {
    fixed: Board,
    fixed_goals: Bits,
    stones: Projection,
    goals: Projection,
    width: u32,
    stone_key_mask: u64,
    #[cfg(target_arch = "x86_64")]
    bmi2: bool,
}

impl PackedLayout {
    pub(super) fn for_grid(grid: &Grid, root: Config) -> Option<Self> {
        let fixed = Board(grid.walls.map(|wall| wall.stones));
        // Include occupied exterior points: a nonpermanent chain may still be
        // removed there, even though neither player can play on that point.
        let mutable = (grid.region | root.board.occupied()) & !fixed.occupied();
        let width = mutable.count_ones();
        // Only surviving original targets are tracked, even after a point is reoccupied.
        let goals = root.goals & mutable;
        if 2 * width + goals.count_ones() > 64 {
            return None;
        }
        Some(Self {
            fixed,
            fixed_goals: root.goals & !mutable,
            stones: Projection::new(mutable),
            goals: Projection::new(goals),
            width,
            stone_key_mask: (1u64 << width) - 1,
            #[cfg(target_arch = "x86_64")]
            bmi2: std::arch::is_x86_feature_detected!("bmi2"),
        })
    }

    pub(super) fn encode(&self, layout: BoardLayout) -> u64 {
        debug_assert_eq!(
            layout.board.0.map(|stones| stones & !self.stones.mask),
            self.fixed.0
        );
        debug_assert_eq!(layout.goals & !self.goals.mask, self.fixed_goals);
        #[cfg(target_arch = "x86_64")]
        if self.bmi2 {
            // The codec is selected after runtime detection of BMI2.
            return unsafe { self.encode_bmi2(layout) };
        }
        let stones = self.stones.gather(layout.board.0[0])
            | (self.stones.gather(layout.board.0[1]) << self.width);
        let goals = if self.goals.mask != 0 {
            self.goals.gather(layout.goals) << (2 * self.width)
        } else {
            0
        };
        stones | goals
    }

    pub(super) fn decode(&self, key: u64) -> BoardLayout {
        #[cfg(target_arch = "x86_64")]
        if self.bmi2 {
            // The codec is selected after runtime detection of BMI2.
            return unsafe { self.decode_bmi2(key) };
        }
        let attack = self.stones.scatter(key & self.stone_key_mask);
        let defense = self
            .stones
            .scatter((key >> self.width) & self.stone_key_mask);
        let goals = if self.goals.mask != 0 {
            self.goals.scatter(key >> (2 * self.width))
        } else {
            0
        };
        self.layout(attack, defense, goals)
    }

    fn layout(&self, attack: Bits, defense: Bits, goals: Bits) -> BoardLayout {
        BoardLayout {
            board: Board([self.fixed.0[0] | attack, self.fixed.0[1] | defense]),
            goals: self.fixed_goals | goals,
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "bmi2")]
    fn encode_bmi2(&self, layout: BoardLayout) -> u64 {
        let stones = self.stones.gather_bmi2(layout.board.0[0])
            | (self.stones.gather_bmi2(layout.board.0[1]) << self.width);
        let goals = if self.goals.mask != 0 {
            self.goals.gather_bmi2(layout.goals) << (2 * self.width)
        } else {
            0
        };
        stones | goals
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "bmi2")]
    fn decode_bmi2(&self, key: u64) -> BoardLayout {
        let attack = self.stones.scatter_bmi2(key);
        let defense = self.stones.scatter_bmi2(key >> self.width);
        let goals = if self.goals.mask != 0 {
            self.goals.scatter_bmi2(key >> (2 * self.width))
        } else {
            0
        };
        self.layout(attack, defense, goals)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::Side;

    #[test]
    fn preserves_sparse_layouts_and_surviving_original_targets() {
        let region = [2, 63, 64, 92, 99, 101, 103, 108, 110, 111, 119, 127]
            .into_iter()
            .fold(0, |bits, point| bits | (1 << point));
        let permanent = 1 << 7;
        let target = 1 << 111;
        let exterior = 1 << 100;
        let root = Config {
            board: Board([exterior, permanent | target]),
            goals: permanent | target,
            turn: Side::Attack,
            ban: None,
        };
        let mut grid = Grid::new(8, 16, region).unwrap();
        grid.anchor_walls(root.board, root.goals);
        let mut codec = PackedLayout::for_grid(&grid, root).unwrap();
        assert_eq!(codec.fixed.0, [0, permanent]);
        let original = root.layout();
        let changed = BoardLayout {
            board: Board([(1 << 63) | (1 << 127), permanent | target | (1 << 64)]),
            goals: permanent,
        };
        let reoccupied = BoardLayout {
            goals: permanent,
            ..original
        };
        let keys = [original, changed, reoccupied].map(|layout| {
            let key = codec.encode(layout);
            assert!(codec.decode(key) == layout);
            key
        });
        assert_ne!(keys[0], keys[2]);

        #[cfg(target_arch = "x86_64")]
        {
            codec.bmi2 = false;
        }
        for (layout, key) in [original, changed, reoccupied].into_iter().zip(keys) {
            assert_eq!(codec.encode(layout), key);
            assert!(codec.decode(key) == layout);
        }
    }

    #[test]
    fn packs_at_most_sixty_four_bits() {
        let region = u32::MAX as Bits;
        let root = Config {
            board: Board([0, 0]),
            goals: 0,
            turn: Side::Attack,
            ban: None,
        };
        let grid = Grid::new(8, 16, region).unwrap();
        let codec = PackedLayout::for_grid(&grid, root).unwrap();
        let layout = BoardLayout {
            board: Board([1, 1 << 31]),
            goals: 0,
        };
        assert!(codec.decode(codec.encode(layout)) == layout);

        let target = Config {
            board: Board([0, 1]),
            goals: 1,
            ..root
        };
        assert!(PackedLayout::for_grid(&grid, target).is_none());
        let wider = Grid::new(8, 16, region | (1 << 127)).unwrap();
        assert!(PackedLayout::for_grid(&wider, root).is_none());
    }
}
