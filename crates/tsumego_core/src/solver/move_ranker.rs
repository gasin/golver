//! Local CNN used as an optional ordering hint for continuing moves.

use thiserror::Error;

use super::game_model::Side;
use super::rules::collect_chain;
use crate::{Board, Color, Point};

pub const DEFAULT_CNN_MIN_CANDIDATES: usize = 4;

const CHANNELS: usize = 8;
const KERNEL: usize = 9 * CHANNELS;
const WEIGHTS: usize = CHANNELS * KERNEL + CHANNELS + KERNEL + 1;
const MODEL_HEADER: &[u8] = b"golver-private-gotools\nmove-order-cnn-v1\n";

type Pixel = [f32; CHANNELS];

#[derive(Debug, Error)]
#[error("expected finite f32 weights in a move-order-cnn-v1 model")]
pub struct InvalidMoveRanker;

pub struct MoveRanker {
    features: [[f32; KERNEL]; CHANNELS],
    feature_bias: Pixel,
    scores: [f32; KERNEL],
    score_bias: f32,
}

impl MoveRanker {
    /// Loads little-endian f32 weights in output, y, x, input order.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, InvalidMoveRanker> {
        let weights = bytes
            .strip_prefix(MODEL_HEADER)
            .filter(|weights| weights.len() == WEIGHTS * 4)
            .ok_or(InvalidMoveRanker)?;
        let weights: Vec<_> = weights
            .chunks_exact(4)
            .map(|bits| f32::from_le_bytes(bits.try_into().unwrap()))
            .collect();
        if weights.iter().any(|value| !value.is_finite()) {
            return Err(InvalidMoveRanker);
        }
        let bias_start = CHANNELS * KERNEL;
        let scores_start = bias_start + CHANNELS;
        Ok(Self {
            features: std::array::from_fn(|channel| {
                weights[channel * KERNEL..(channel + 1) * KERNEL]
                    .try_into()
                    .unwrap()
            }),
            feature_bias: weights[bias_start..scores_start].try_into().unwrap(),
            scores: weights[scores_start..WEIGHTS - 1].try_into().unwrap(),
            score_bias: weights[WEIGHTS - 1],
        })
    }
}

pub(super) struct Features<'a> {
    pub board: &'a Board,
    pub defender: Color,
    pub target: Point,
    pub turn: Side,
    /// Indexed by board cell. A value outside the point domain marks an out-of-domain cell.
    pub point_indices: &'a [usize],
    pub ko_bans: &'a [bool],
}

impl Features<'_> {
    fn reader(&self) -> impl Fn(Point) -> u8 + '_ {
        let target_chain = collect_chain(self.board, self.target, self.defender);
        move |point| {
            let Some(index) = self.board.index(point) else {
                return 0;
            };
            let point_index = self.point_indices[index];
            let mut flags = 0b1000_0000;
            if let Some(stone) = self.board.cell(point).flatten() {
                flags |= if stone.color == self.defender { 2 } else { 1 };
                flags |= u8::from(target_chain.contains(&point)) << 2;
                flags |= u8::from(stone.fixed) << 4;
            }
            if let Some(&banned) = self.ko_bans.get(point_index) {
                flags |= 1 << 3;
                flags |= u8::from(banned) << 5;
            }
            flags | (u8::from(self.turn == Side::Defense) << 6)
        }
    }
}

/// Reuses board-sized storage for the two padded feature maps across inferences.
pub(super) struct Workspace {
    stride: usize,
    windows: Vec<Option<[usize; 9]>>,
    input: Vec<Pixel>,
    hidden: Vec<Pixel>,
    read: Vec<bool>,
    computed: Vec<bool>,
}

impl Workspace {
    pub fn new(size: u8) -> Self {
        let stride = usize::from(size) + 2;
        let area = stride * stride;
        let windows = (0..area)
            .map(|center| {
                let (x, y) = (center % stride, center / stride);
                (x > 0 && y > 0 && x + 1 < stride && y + 1 < stride).then(|| {
                    std::array::from_fn(|i| center + (i / 3) * stride + i % 3 - stride - 1)
                })
            })
            .collect();
        Self {
            stride,
            windows,
            input: vec![[0.0; CHANNELS]; area],
            hidden: vec![[0.0; CHANNELS]; area],
            read: vec![false; area],
            computed: vec![false; area],
        }
    }

    fn score_indices(
        &mut self,
        model: &MoveRanker,
        read: impl Fn(Point) -> u8,
        points: &[Point],
        candidates: &[usize],
    ) -> Vec<f32> {
        self.read.fill(false);
        self.computed.fill(false);
        let mut scores = vec![0.0; points.len()];
        for &index in candidates {
            let point = points[index];
            let center = (usize::from(point.y) + 1) * self.stride + usize::from(point.x) + 1;
            let window = self.windows[center].unwrap();
            for &neighbor in &window {
                if let Some(needed) = self.windows[neighbor].filter(|_| !self.computed[neighbor]) {
                    for &pixel in &needed {
                        if self.read[pixel] || self.windows[pixel].is_none() {
                            continue;
                        }
                        let point = Point::new(
                            (pixel % self.stride - 1) as u8,
                            (pixel / self.stride - 1) as u8,
                        );
                        let bits = read(point);
                        self.input[pixel] =
                            std::array::from_fn(|channel| f32::from((bits >> channel) & 1));
                        self.read[pixel] = true;
                    }
                    self.hidden[neighbor] = std::array::from_fn(|channel| {
                        convolve(
                            &self.input,
                            needed,
                            &model.features[channel],
                            model.feature_bias[channel],
                        )
                        .max(0.0)
                    });
                    self.computed[neighbor] = true;
                }
            }
            scores[index] = convolve(&self.hidden, window, &model.scores, model.score_bias);
        }
        scores
    }

    pub fn scores(
        &mut self,
        model: &MoveRanker,
        features: &Features<'_>,
        points: &[Point],
        candidates: &[usize],
    ) -> Vec<f32> {
        self.score_indices(model, features.reader(), points, candidates)
    }
}

#[inline]
fn convolve(pixels: &[Pixel], window: [usize; 9], weights: &[f32; KERNEL], bias: f32) -> f32 {
    window
        .iter()
        .zip(weights.chunks_exact(CHANNELS))
        .fold(bias, |sum, (&index, weights)| {
            sum + pixels[index]
                .iter()
                .zip(weights)
                .map(|(&value, &weight)| value * weight)
                .sum::<f32>()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dense_at(size: u8, grid: &[Pixel], point: Point, weights: &[f32; KERNEL], bias: f32) -> f32 {
        let mut sum = bias;
        for dy in 0..3 {
            for dx in 0..3 {
                let x = i32::from(point.x) + dx - 1;
                let y = i32::from(point.y) + dy - 1;
                if (0..i32::from(size)).contains(&x) && (0..i32::from(size)).contains(&y) {
                    let pixel = &grid[y as usize * usize::from(size) + x as usize];
                    let start = (dy * 3 + dx) as usize * CHANNELS;
                    sum += pixel
                        .iter()
                        .zip(&weights[start..])
                        .map(|(&value, &weight)| value * weight)
                        .sum::<f32>();
                }
            }
        }
        sum
    }

    #[test]
    fn sparse_scores_match_dense_convolution_at_board_edges_and_on_reuse() {
        let mut bytes = MODEL_HEADER.to_vec();
        for i in 0..WEIGHTS {
            let weight = ((i % 37) as i32 - 18) as f32 / 256.0;
            bytes.extend(weight.to_le_bytes());
        }
        let model = MoveRanker::from_bytes(&bytes).unwrap();
        for size in [6, 19] {
            let mut workspace = Workspace::new(size);
            let points = [
                Point::new(0, 0),
                Point::new(1, 0),
                Point::new(size - 1, size - 1),
            ];
            for shift in [0, 25] {
                let read = |point: Point| point.x.wrapping_add(point.y * 9).wrapping_add(shift);
                let sparse = workspace.score_indices(&model, read, &points, &[0, 2, 1]);
                let board: Vec<_> = (0..size)
                    .flat_map(|y| (0..size).map(move |x| Point::new(x, y)))
                    .collect();
                let inputs: Vec<_> = board
                    .iter()
                    .map(|&point| {
                        std::array::from_fn(|channel| f32::from((read(point) >> channel) & 1))
                    })
                    .collect();
                let hidden: Vec<_> = board
                    .iter()
                    .map(|&point| {
                        std::array::from_fn(|channel| {
                            dense_at(
                                size,
                                &inputs,
                                point,
                                &model.features[channel],
                                model.feature_bias[channel],
                            )
                            .max(0.0)
                        })
                    })
                    .collect();
                for (point, score) in points.into_iter().zip(sparse) {
                    let expected = dense_at(size, &hidden, point, &model.scores, model.score_bias);
                    assert!(
                        (expected - score).abs() < 1e-6,
                        "{point:?} {expected} vs {score}"
                    );
                }
            }
        }
    }
}
