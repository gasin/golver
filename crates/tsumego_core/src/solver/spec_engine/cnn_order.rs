//! A small fully convolutional ordering model for the current specification.
use std::{collections::HashSet, io, sync::OnceLock};

use super::{
    board_order,
    spatial_order::{self, ResidualWeights, SpatialBoard, SpatialWeights},
    Bits, Child, Grid, Move, Position, Side,
};

pub(super) const CHANNELS: usize = 6;
pub(super) const HIDDEN: usize = 8;
pub(super) const PATCH: usize = 25;
const PHASES: usize = 8;
const MODEL_HEADER: &[u8] = b"golver-private-gotools\nspec-order-cnn-v1\n";
const BOARD_MODEL_HEADER: &[u8] = b"golver-private-gotools\nspec-board-order-cnn-v2\n";
const SPATIAL_MODEL_HEADER: &[u8] = b"golver-spec-spatial-order-cnn-v3\n";
const PRIVATE_SPATIAL_MODEL_HEADER: &[u8] = b"golver-private-gotools\nspec-spatial-order-cnn-v3\n";
const RESIDUAL_MODEL_HEADER: &[u8] = b"golver-private-gotools\nspec-residual-order-cnn-v4\n";
const BUNDLED_MODEL_HEADER: &[u8] = b"golver-spec-order-cnn-v1\n";
const BUNDLED_MODEL: &[u8] = include_bytes!("../../../../../models/spatial-pair-v3.cnn");
const BUNDLED_PROOF_COST_MODEL: &[u8] =
    include_bytes!("../../../../../models/bundled-proof-cost.cnn");
const EXAMPLE_HEADER: &[u8] = b"golver-private-gotools\nspec-order-pairs-v1\n";
pub const DEFAULT_CNN_MIN_CANDIDATES: usize = 4;

pub struct MoveRanker {
    products: Box<[[[f32; HIDDEN]; 1 << CHANNELS]]>,
    phase_bias: [[f32; HIDDEN]; PHASES],
    output: [[f32; HIDDEN]; PHASES],
    context: Option<Box<[[f32; HIDDEN]]>>,
    tactical_correction: bool,
    spatial: Option<SpatialWeights>,
    residual: Option<ResidualWeights>,
}

impl MoveRanker {
    /// The bundled spatial ordering CNN trained on GoTools positions.
    pub fn bundled() -> &'static Self {
        static RANKER: OnceLock<MoveRanker> = OnceLock::new();
        RANKER.get_or_init(|| Self::from_bytes(BUNDLED_MODEL).expect("valid bundled CNN weights"))
    }

    /// Candidate ordering learned from measured finite board-proof costs.
    pub fn bundled_proof_cost() -> &'static Self {
        static RANKER: OnceLock<MoveRanker> = OnceLock::new();
        RANKER.get_or_init(|| {
            Self::from_bytes(BUNDLED_PROOF_COST_MODEL).expect("valid bundled proof-cost weights")
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, &'static str> {
        const COUNT: usize = (PATCH * CHANNELS + 2 * PHASES) * HIDDEN;
        const SPATIAL_COUNT: usize = COUNT + spatial_order::DIRECTIONS * CHANNELS * HIDDEN;
        const RESIDUAL_COUNT: usize = SPATIAL_COUNT + ResidualWeights::COUNT;
        let (bytes, count) = if let Some(bytes) = bytes.strip_prefix(BOARD_MODEL_HEADER) {
            (bytes, COUNT + board_order::CELLS * CHANNELS * HIDDEN)
        } else if let Some(bytes) = bytes
            .strip_prefix(SPATIAL_MODEL_HEADER)
            .or_else(|| bytes.strip_prefix(PRIVATE_SPATIAL_MODEL_HEADER))
        {
            (bytes, SPATIAL_COUNT)
        } else if let Some(bytes) = bytes.strip_prefix(RESIDUAL_MODEL_HEADER) {
            (bytes, RESIDUAL_COUNT)
        } else {
            (
                bytes
                    .strip_prefix(MODEL_HEADER)
                    .or_else(|| bytes.strip_prefix(BUNDLED_MODEL_HEADER))
                    .ok_or("expected a spec ordering CNN")?,
                COUNT,
            )
        };
        if bytes.len() != count * 4 {
            return Err("incorrect number of ordering CNN weights");
        }
        let weights: Vec<_> = bytes
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
            .collect();
        if weights.iter().any(|w| !w.is_finite() || w.abs() > 100.0) {
            return Err("invalid ordering CNN weights");
        }
        let products = (0..PATCH)
            .map(|i| {
                std::array::from_fn(|bits| {
                    std::array::from_fn(|hidden| {
                        (0..CHANNELS)
                            .filter(|channel| bits & (1 << channel) != 0)
                            .map(|channel| weights[(i * CHANNELS + channel) * HIDDEN + hidden])
                            .sum()
                    })
                })
            })
            .collect();
        let table = |offset| {
            std::array::from_fn(|phase| {
                let start = (offset + phase) * HIDDEN;
                weights[start..start + HIDDEN].try_into().unwrap()
            })
        };
        Ok(Self {
            products,
            phase_bias: table(PATCH * CHANNELS),
            output: table(PATCH * CHANNELS + PHASES),
            tactical_correction: true,
            spatial: matches!(count, SPATIAL_COUNT | RESIDUAL_COUNT)
                .then(|| SpatialWeights::new(&weights[COUNT..SPATIAL_COUNT])),
            residual: (count == RESIDUAL_COUNT)
                .then(|| ResidualWeights::new(&weights[SPATIAL_COUNT..])),
            context: (count == COUNT + board_order::CELLS * CHANNELS * HIDDEN).then(|| {
                weights[COUNT..]
                    .chunks_exact(HIDDEN)
                    .map(|chunk| chunk.try_into().unwrap())
                    .collect()
            }),
        })
    }

    pub fn without_tactical_correction(mut self) -> Self {
        self.tactical_correction = false;
        self
    }

    fn board_bias(
        &self,
        phase: usize,
        channels: [Bits; CHANNELS],
        masks: &[(Bits, f32); board_order::CELLS],
    ) -> [f32; HIDDEN] {
        let mut hidden = self.phase_bias[phase];
        if let Some(weights) = &self.context {
            for (&(mask, scale), weights) in masks.iter().zip(weights.chunks_exact(CHANNELS)) {
                for (bits, weights) in channels.into_iter().zip(weights) {
                    let density = (bits & mask).count_ones() as f32 * scale;
                    for (value, weight) in hidden.iter_mut().zip(weights) {
                        *value += density * weight;
                    }
                }
            }
        }
        hidden
    }

    fn score(&self, phase: usize, input: [u8; PATCH], mut hidden: [f32; HIDDEN]) -> f32 {
        for (table, bits) in self.products.iter().zip(input) {
            for (sum, product) in hidden.iter_mut().zip(table[usize::from(bits)]) {
                *sum += product;
            }
        }
        hidden
            .into_iter()
            .zip(self.output[phase])
            .map(|(feature, weight)| feature.max(0.0) * weight)
            .sum()
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Example {
    phase: u8,
    preferred: [u8; PATCH],
    rejected: [u8; PATCH],
}

#[derive(Default)]
pub struct OrderExamples {
    seen: HashSet<Example>,
    rows: Vec<Example>,
    pub(super) board: Option<board_order::BoardExamples>,
    pub(super) targets: Option<super::move_targets::MoveTargets>,
}

impl OrderExamples {
    pub fn write(&self, mut output: impl io::Write) -> io::Result<()> {
        if let Some(targets) = &self.targets {
            return targets.write(output);
        }
        if let Some(board) = &self.board {
            return board.write(output);
        }
        output.write_all(EXAMPLE_HEADER)?;
        for example in &self.rows {
            output.write_all(&[example.phase])?;
            output.write_all(&example.preferred)?;
            output.write_all(&example.rejected)?;
        }
        output.flush()
    }
}

pub(super) struct MoveOrder<'a> {
    model: Option<&'a MoveRanker>,
    minimum: usize,
    sample_limit: usize,
    examples: OrderExamples,
    patches: Vec<[Bits; PATCH]>,
    scores: Vec<(u64, f32)>,
    pool_masks: Option<[(Bits, f32); board_order::CELLS]>,
    on_board: Bits,
    spatial_board: Option<SpatialBoard>,
    spatial_scores: Vec<(u64, [i32; 128])>,
}

impl<'a> MoveOrder<'a> {
    pub(super) fn new(
        grid: &Grid,
        model: Option<&'a MoveRanker>,
        minimum: usize,
        sample_limit: usize,
    ) -> Self {
        let width = grid.width as isize;
        let height = grid.edges.len() as isize / width;
        let patches: Vec<_> = (0..grid.edges.len() as isize)
            .map(|point| {
                std::array::from_fn(|index| {
                    let x = point % width + index as isize % 5 - 2;
                    let y = point / width + index as isize / 5 - 2;
                    if (0..width).contains(&x) && (0..height).contains(&y) {
                        1 << (y * width + x)
                    } else {
                        0
                    }
                })
            })
            .collect();
        let spatial_board = model
            .filter(|m| m.spatial.is_some())
            .map(|_| SpatialBoard::new(grid, &patches));
        Self {
            model,
            minimum,
            sample_limit,
            examples: OrderExamples::default(),
            patches,
            scores: Vec::new(),
            on_board: grid.on_board,
            spatial_board,
            spatial_scores: Vec::new(),
            pool_masks: model
                .filter(|m| m.context.is_some())
                .map(|_| board_order::pool_masks(grid)),
        }
    }

    pub(super) fn into_examples(self) -> OrderExamples {
        self.examples
    }

    fn phase(p: Position) -> usize {
        p.resources.index() + 4 * usize::from(p.config.turn == Side::Defense)
    }

    fn input(&self, p: Position, point: usize, region: Bits) -> [u8; PATCH] {
        let [attack, defense] = p.config.board.0;
        let ban = p.config.ban.map_or(0, |q| 1 << q);
        self.patches[point].map(|bit| {
            u8::from(bit & attack != 0)
                | (u8::from(bit & defense != 0) << 1)
                | (u8::from(bit & region != 0) << 2)
                | (u8::from(bit & p.config.goals != 0) << 3)
                | (u8::from(bit & ban != 0) << 4)
                | (u8::from(bit != 0) << 5)
        })
    }

    fn score(
        &mut self,
        p: Position,
        point: usize,
        region: Bits,
        model: &MoveRanker,
        board_bias: &mut impl FnMut() -> [f32; HIDDEN],
    ) -> f32 {
        let phase = Self::phase(p);
        let mut compute =
            |this: &Self| model.score(phase, this.input(p, point, region), board_bias());
        let Some(node) = p.node else {
            return compute(self);
        };
        let key = (u64::from(node) * PHASES as u64 + phase as u64) * 128 + point as u64;
        let index = (key.wrapping_mul(0x9E3779B97F4A7C15) >> 49) as usize;
        let (stored, score) = self.scores[index];
        if stored == key {
            return score;
        }
        let score = compute(self);
        self.scores[index] = (key, score);
        score
    }

    fn spatial_scores(&mut self, p: Position, region: Bits, model: &MoveRanker) -> [i32; 128] {
        let phase = Self::phase(p);
        let board = self.spatial_board.as_ref().unwrap();
        let [attack, defense] = p.config.board.0;
        let ban = p.config.ban.map_or(0, |q| 1 << q);
        let channels = [attack, defense, region, p.config.goals, ban, self.on_board];
        let compute = || {
            board
                .evaluate(
                    channels,
                    region & !(attack | defense),
                    model.spatial.as_ref().unwrap(),
                    &model.products,
                    model.phase_bias[phase],
                    model.output[phase],
                    model.residual.as_ref(),
                )
                .map(|score| quantize(-score))
        };
        let Some(node) = p.node else { return compute() };
        if self.spatial_scores.is_empty() {
            self.spatial_scores.resize(1 << 10, (u64::MAX, [0; 128]));
        }
        let key = u64::from(node) * PHASES as u64 + phase as u64;
        let index = (key.wrapping_mul(0x9E3779B97F4A7C15) >> 54) as usize;
        let entry = &mut self.spatial_scores[index];
        if entry.0 != key {
            *entry = (key, compute());
        }
        entry.1
    }

    pub(super) fn collecting(&self) -> bool {
        self.examples.rows.len() < self.sample_limit
    }

    pub(super) fn uses_tactical_correction(&self) -> bool {
        self.model.is_some_and(|model| model.tactical_correction)
    }

    pub(super) fn rank(&mut self, p: Position, children: &mut [Child], region: Bits) -> bool {
        self.rank_candidates(p, children, region, |child| child.movement)
    }

    pub(super) fn rank_candidates<T>(
        &mut self,
        p: Position,
        children: &mut [T],
        region: Bits,
        movement: impl Fn(&T) -> Move,
    ) -> bool {
        let Some(model) = self.model else {
            return false;
        };
        // Only ordinary placements (and the trailing pass) reach this call.
        let candidates = children
            .iter()
            .map(&movement)
            .filter(|m| matches!(m, Move::Play(_)));
        if candidates.clone().count() < self.minimum {
            return false;
        }
        let scores = if self.spatial_board.is_some() {
            self.spatial_scores(p, region, model)
        } else {
            if p.node.is_some() && self.scores.is_empty() {
                self.scores.resize(1 << 15, (u64::MAX, 0.0));
            }
            let phase = Self::phase(p);
            let masks = self.pool_masks;
            let on_board = self.on_board;
            let mut bias = None;
            let mut board_bias = || {
                *bias.get_or_insert_with(|| {
                    masks.as_ref().map_or(model.phase_bias[phase], |masks| {
                        let [attack, defense] = p.config.board.0;
                        let ban = p.config.ban.map_or(0, |q| 1 << q);
                        model.board_bias(
                            phase,
                            [attack, defense, region, p.config.goals, ban, on_board],
                            masks,
                        )
                    })
                })
            };
            let mut scores = [0; 128];
            for child in candidates {
                if let Move::Play(point) = child {
                    scores[point] = quantize(-self.score(p, point, region, model, &mut board_bias));
                }
            }
            scores
        };
        children.sort_by_key(|child| match movement(child) {
            Move::Play(point) => scores[point],
            Move::Pass => i32::MAX,
        });
        true
    }

    pub(super) fn record_proof_costs(
        &mut self,
        p: Position,
        measured: &[(usize, (bool, u64))],
        region: Bits,
    ) {
        for (i, &(a, a_cost)) in measured.iter().enumerate() {
            for &(b, b_cost) in &measured[..i] {
                if a_cost == b_cost || (a_cost.0 && b_cost.0) {
                    continue;
                }
                let (preferred, rejected) = if a_cost < b_cost { (a, b) } else { (b, a) };
                let row = Example {
                    phase: Self::phase(p) as u8,
                    preferred: self.input(p, preferred, region),
                    rejected: self.input(p, rejected, region),
                };
                if row.preferred != row.rejected && self.examples.seen.insert(row) {
                    self.examples.rows.push(row);
                    if self.examples.rows.len() == self.sample_limit {
                        return;
                    }
                }
            }
        }
    }

    pub(super) fn record(
        &mut self,
        p: Position,
        evaluated: &[Child],
        region: Bits,
        hint: Option<Move>,
        sibling_reply: Option<Move>,
    ) {
        if self.examples.rows.len() >= self.sample_limit {
            return;
        }
        let Some((last, earlier)) = evaluated.split_last() else {
            return;
        };
        let ordinary = |c: &Child| match c.movement {
            Move::Play(q)
                if c.priority == 3
                    && Some(c.movement) != hint
                    && Some(c.movement) != sibling_reply =>
            {
                Some(q)
            }
            _ => None,
        };
        let Some(point) = ordinary(last) else {
            return;
        };
        let preferred = self.input(p, point, region);
        for point in earlier.iter().rev().filter_map(ordinary).take(4) {
            let example = Example {
                phase: Self::phase(p) as u8,
                preferred,
                rejected: self.input(p, point, region),
            };
            if example.preferred != example.rejected && self.examples.seen.insert(example) {
                self.examples.rows.push(example);
                if self.examples.rows.len() == self.sample_limit {
                    break;
                }
            }
        }
    }
}

fn quantize(score: f32) -> i32 {
    (score * 65536.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::super::{history::History, Board, Config, Resources};
    use super::*;

    #[test]
    fn board_context_changes_the_relative_scores_with_the_same_local_patches() {
        const BASE: usize = (PATCH * CHANNELS + 2 * PHASES) * HIDDEN;
        let mut weights = [0.0_f32; BASE + board_order::CELLS * CHANNELS * HIDDEN];
        weights[12 * CHANNELS * HIDDEN + HIDDEN] = 1.0;
        weights[12 * CHANNELS * HIDDEN + 1] = 2.0;
        let head = (PATCH * CHANNELS + PHASES) * HIDDEN;
        weights[head] = 1.0;
        weights[head + 1] = 1.0;
        // A distant attacking stone (right-hand third) reduces one unit's activation.
        weights[BASE + 5 * CHANNELS * HIDDEN + 1] = -9.0;
        let mut bytes = BOARD_MODEL_HEADER.to_vec();
        bytes.extend(weights.into_iter().flat_map(f32::to_le_bytes));
        let ranker = MoveRanker::from_bytes(&bytes).unwrap();
        let grid = Grid::new(9, 1, (1 << 9) - 1).unwrap();
        let masks = board_order::pool_masks(&grid);
        let mut defense = [0; PATCH];
        defense[12] = 2;
        let mut attack = [0; PATCH];
        attack[12] = 1;
        let before = ranker.board_bias(0, [0; CHANNELS], &masks);
        assert!(ranker.score(0, attack, before) > ranker.score(0, defense, before));
        let after = ranker.board_bias(0, [1 << 8, 0, 0, 0, 0, 0], &masks);
        assert!(ranker.score(0, defense, after) > ranker.score(0, attack, after));
    }

    #[test]
    fn ranked_candidates_use_packed_features_and_keep_the_pass_last() {
        let grid = Grid::new(3, 2, 0b11_1111).unwrap();
        let config = Config {
            board: Board([1 << 2, 1 << 5]),
            goals: 1 << 5,
            turn: Side::Attack,
            ban: None,
        };
        let position = Position {
            config,
            node: Some(0),
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        };
        let mut weights = [0.0_f32; (PATCH * CHANNELS + 2 * PHASES) * HIDDEN];
        // Score a candidate higher if there is an attacking stone to its east.
        weights[(2 * 5 + 3) * CHANNELS * HIDDEN] = 1.0;
        weights[(PATCH * CHANNELS + PHASES + MoveOrder::phase(position)) * HIDDEN] = 1.0;
        let mut bytes = MODEL_HEADER.to_vec();
        bytes.extend(weights.into_iter().flat_map(f32::to_le_bytes));
        let ranker = MoveRanker::from_bytes(&bytes).unwrap();
        let mut order = MoveOrder::new(&grid, Some(&ranker), 2, 0);
        let mut children = [Move::Play(0), Move::Play(1), Move::Pass].map(|movement| Child {
            movement,
            node: None,
            config,
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        });
        order.rank(position, &mut children, grid.region);
        assert_eq!(
            children.map(|child| child.movement),
            [Move::Play(1), Move::Play(0), Move::Pass],
        );
    }
}
