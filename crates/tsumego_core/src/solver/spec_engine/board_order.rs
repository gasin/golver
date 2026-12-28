//! Whole-board context and training comparisons for the move-ordering CNN.
use std::{collections::HashSet, io};

use super::{dfpn::Question, Bits, Grid, Move, Position, Side, Value};

pub(super) const BINS: usize = 3;
pub(super) const CELLS: usize = BINS * BINS;
pub(super) const CHANNELS: usize = 6;
const HEADER: &[u8] = b"golver-private-gotools\nspec-board-order-pairs-v2\n";
const EQUAL_VALUE_COST: u8 = 3;
const EQUAL_CUTOFF_COST: u8 = 4;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(super) struct BoardInput {
    pub(super) channels: [Bits; CHANNELS],
    pub(super) width: u8,
    pub(super) height: u8,
    pub(super) phase: u8,
}

impl BoardInput {
    pub(super) fn new(grid: &Grid, p: Position, region: Bits) -> Self {
        let [attack, defense] = p.config.board.0;
        Self {
            channels: [
                attack,
                defense,
                region,
                p.config.goals,
                p.config.ban.map_or(0, |q| 1 << q),
                grid.on_board,
            ],
            width: grid.width as u8,
            height: (grid.edges.len() / grid.width) as u8,
            phase: (p.resources.index() + 4 * usize::from(p.config.turn == Side::Defense)) as u8,
        }
    }
}

pub(super) fn pool_masks(grid: &Grid) -> [(Bits, f32); CELLS] {
    let mut masks = [0; CELLS];
    let height = grid.edges.len() / grid.width;
    for q in 0..grid.edges.len() {
        let x = (2 * (q % grid.width) + 1) * BINS / (2 * grid.width);
        let y = (2 * (q / grid.width) + 1) * BINS / (2 * height);
        masks[y * BINS + x] |= 1 << q;
    }
    masks.map(|mask: Bits| (mask, 1.0 / mask.count_ones().max(1) as f32))
}

#[derive(Clone, Copy)]
pub(super) struct Observation {
    point: usize,
    lower: Value,
    upper: Value,
    work: u64,
}

impl Observation {
    pub(super) fn new(movement: Move, value: Value, q: &Question, work: u64) -> Option<Self> {
        let Move::Play(point) = movement else {
            return None;
        };
        let (lower, upper) = if q.yes(value) {
            (value, Value::Alive)
        } else {
            (Value::Dead, value)
        };
        Some(Self {
            point,
            lower,
            upper,
            work,
        })
    }

    fn strictly_better(self, other: Self, side: Side) -> bool {
        match side {
            Side::Attack => self.upper < other.lower,
            Side::Defense => self.lower > other.upper,
        }
    }

    fn exact(self) -> bool {
        self.lower == self.upper
    }

    fn cuts(self, side: Side, q: &Question) -> bool {
        q.wins(
            side,
            if side == Side::Defense {
                self.lower
            } else {
                self.upper
            },
        )
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Comparison {
    board: BoardInput,
    preferred: u8,
    other: u8,
    kind: u8,
}

#[derive(Default)]
pub(super) struct BoardExamples {
    seen: HashSet<Comparison>,
    rows: Vec<(Comparison, u16)>,
    observed: [[usize; 5]; 4],
    probed: [u8; 4],
}

fn depth_bucket(depth: usize) -> usize {
    match depth {
        0 => 0,
        1..=3 => 1,
        4..=9 => 2,
        10..=19 => 3,
        _ => 4,
    }
}

impl BoardExamples {
    pub(super) fn wants_observations(&self, p: Position) -> bool {
        let phase = p.resources.index();
        let quota = if phase == 3 { 36 } else { 24 };
        self.observed[phase][depth_bucket(p.history.ply)] < quota
    }

    pub(super) fn take_probe(&mut self, p: Position) -> bool {
        let bucket = depth_bucket(p.history.ply);
        let sampled = &mut self.probed[p.resources.index()];
        if *sampled & (1 << bucket) != 0 {
            return false;
        }
        *sampled |= 1 << bucket;
        true
    }

    pub(super) fn record(
        &mut self,
        board: BoardInput,
        p: Position,
        observations: &[Observation],
        probe: Option<&Question>,
    ) {
        let bucket = depth_bucket(p.history.ply);
        let side = p.config.turn;
        for (i, &a) in observations.iter().enumerate() {
            for &b in &observations[..i] {
                if probe.is_none() && !self.wants_observations(p) {
                    return;
                }
                // Equal results are comparable by cost only in independent probes.
                let pair = if a.strictly_better(b, side) {
                    Some((a, b, u8::from(probe.is_some())))
                } else if b.strictly_better(a, side) {
                    Some((b, a, u8::from(probe.is_some())))
                } else if let Some(q) = probe {
                    let equal = a.exact() && b.exact() && a.lower == b.lower;
                    if equal || (a.cuts(side, q) && b.cuts(side, q)) {
                        let (fast, slow) = if a.work < b.work { (a, b) } else { (b, a) };
                        let kind = if equal {
                            EQUAL_VALUE_COST
                        } else {
                            EQUAL_CUTOFF_COST
                        };
                        (fast.work.saturating_mul(2).saturating_add(8) <= slow.work)
                            .then_some((fast, slow, kind))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((preferred, other, kind)) = pair {
                    let data = Comparison {
                        board,
                        preferred: preferred.point as u8,
                        other: other.point as u8,
                        kind,
                    };
                    if self.seen.insert(data) {
                        self.rows
                            .push((data, p.history.ply.min(u16::MAX as usize) as u16));
                        self.observed[p.resources.index()][bucket] += usize::from(probe.is_none());
                    }
                }
            }
        }
    }

    pub(super) fn write(&self, mut out: impl io::Write) -> io::Result<()> {
        out.write_all(HEADER)?;
        for (row, depth) in &self.rows {
            let board = row.board;
            out.write_all(&[
                board.width,
                board.height,
                board.phase,
                row.preferred,
                row.other,
                row.kind,
            ])?;
            out.write_all(&depth.to_le_bytes())?;
            for channel in board.channels {
                out.write_all(&channel.to_le_bytes())?;
            }
        }
        out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nonoverlapping_value_bounds_establish_a_preference() {
        let q = Question::attain(Side::Defense, Value::Alive);
        let dead = Observation::new(Move::Play(0), Value::Dead, &q, 10).unwrap();
        let alive = Observation::new(Move::Play(1), Value::Alive, &q, 20).unwrap();
        let ko = Value::Ko([super::super::Rat::ZERO; super::super::history::WIDTH]);
        let unresolved = Observation::new(Move::Play(2), ko, &q, 30).unwrap();
        assert!(alive.strictly_better(dead, Side::Defense));
        assert!(dead.strictly_better(alive, Side::Attack));
        assert!(!unresolved.strictly_better(dead, Side::Defense));
        assert!(alive.strictly_better(unresolved, Side::Defense));
        assert!(alive.cuts(Side::Defense, &q));
        assert!(!unresolved.cuts(Side::Defense, &q));
    }

    #[test]
    fn identical_values_and_identical_cutoffs_have_distinct_cost_labels() {
        use super::super::{Board, Config};

        let grid = Grid::new(3, 1, 0b111).unwrap();
        let p = Position::root(Config {
            board: Board([0, 1]),
            turn: Side::Defense,
            goals: 1,
            ban: None,
        });
        let board = BoardInput::new(&grid, p, grid.region);
        let ko = Value::Ko([super::super::Rat::ZERO; super::super::history::WIDTH]);
        let q = Question::attain(Side::Defense, ko);
        let fast = Observation::new(Move::Play(1), Value::Alive, &q, 10).unwrap();
        let slow_same_value = Observation::new(Move::Play(2), Value::Alive, &q, 30).unwrap();
        let slow_same_cutoff = Observation::new(Move::Play(2), ko, &q, 30).unwrap();

        let mut examples = BoardExamples::default();
        examples.record(board, p, &[fast, slow_same_value], Some(&q));
        // Two non-exact lower bounds pass the same test.
        let fast = Observation::new(Move::Play(1), ko, &q, 10).unwrap();
        examples.record(board, p, &[fast, slow_same_cutoff], Some(&q));
        assert_eq!(
            examples
                .rows
                .iter()
                .map(|(pair, _)| pair.kind)
                .collect::<Vec<_>>(),
            [EQUAL_VALUE_COST, EQUAL_CUTOFF_COST],
        );
    }

    #[test]
    fn pooled_context_reflects_odd_and_even_board_dimensions() {
        let grid = Grid::new(7, 2, (1 << 14) - 1).unwrap();
        let masks = pool_masks(&grid);
        let reflect = |bits: Bits| {
            super::super::points(bits).fold(0, |result, q| result | 1 << (q / 7 * 7 + 6 - q % 7))
        };
        for (i, &(bits, _)) in masks.iter().enumerate() {
            assert_eq!(
                reflect(bits),
                masks[i / BINS * BINS + (BINS - 1) - i % BINS].0
            );
        }
    }
}
