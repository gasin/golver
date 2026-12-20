//! Position-preserving board convolution for the experimental move ranker.
use super::{
    cnn_order::{CHANNELS, HIDDEN, PATCH},
    points, Bits, Grid,
};

pub(super) const DIRECTIONS: usize = 4;
const DECAY: f32 = 0.75;
const SCALE: f32 = (1.0 - DECAY) * (1.0 - DECAY);
const CELLS: usize = 128;
const BOTTLENECK: usize = 4;
const RESIDUAL_NEIGHBORS: [usize; 9] = [6, 7, 8, 11, 12, 13, 16, 17, 18];

type Hidden = [f32; HIDDEN];

pub(super) struct SpatialWeights {
    products: Box<[[Hidden; 1 << CHANNELS]]>,
}

impl SpatialWeights {
    pub(super) fn new(weights: &[f32]) -> Self {
        let products = weights
            .chunks_exact(CHANNELS * HIDDEN)
            .map(|weights| {
                std::array::from_fn(|mask| {
                    std::array::from_fn(|unit| {
                        SCALE
                            * (0..CHANNELS)
                                .filter(|bit| mask & (1 << bit) != 0)
                                .map(|bit| weights[bit * HIDDEN + unit])
                                .sum::<f32>()
                    })
                })
            })
            .collect();
        Self { products }
    }
}

struct Convolution<const IN: usize, const OUT: usize> {
    taps: [[[f32; OUT]; IN]; 9],
    bias: [f32; OUT],
}

impl<const IN: usize, const OUT: usize> Convolution<IN, OUT> {
    const COUNT: usize = 9 * IN * OUT + OUT;

    fn new(weights: &[f32]) -> Self {
        let mut weights = weights.chunks_exact(OUT);
        let taps = std::array::from_fn(|_| {
            std::array::from_fn(|_| weights.next().unwrap().try_into().unwrap())
        });
        let bias = weights.next().unwrap().try_into().unwrap();
        Self { taps, bias }
    }

    fn at(&self, inputs: &[[f32; IN]; CELLS + 1], patch: &[u8; PATCH]) -> [f32; OUT] {
        let mut outputs = self.bias;
        for (offset, coefficients) in RESIDUAL_NEIGHBORS.into_iter().zip(&self.taps) {
            let neighbor = usize::from(patch[offset]);
            for (&input, weights) in inputs[neighbor].iter().zip(coefficients) {
                for (output, weight) in outputs.iter_mut().zip(weights) {
                    *output += input * weight;
                }
            }
        }
        outputs
    }
}

pub(super) struct ResidualWeights {
    first: Convolution<HIDDEN, BOTTLENECK>,
    second: Convolution<BOTTLENECK, HIDDEN>,
}

impl ResidualWeights {
    pub(super) const COUNT: usize =
        Convolution::<HIDDEN, BOTTLENECK>::COUNT + Convolution::<BOTTLENECK, HIDDEN>::COUNT;

    pub(super) fn new(weights: &[f32]) -> Self {
        let (first, second) = weights.split_at(Convolution::<HIDDEN, BOTTLENECK>::COUNT);
        Self {
            first: Convolution::new(first),
            second: Convolution::new(second),
        }
    }

    fn apply(&self, fields: &mut [Hidden; CELLS + 1], patches: &[[u8; PATCH]]) {
        let mut intermediate = [[0.0; BOTTLENECK]; CELLS + 1];
        for (features, patch) in intermediate.iter_mut().zip(patches) {
            *features = self.first.at(fields, patch).map(|value| value.max(0.0));
        }
        for (features, patch) in fields.iter_mut().zip(patches) {
            let correction = self.second.at(&intermediate, patch);
            for (value, added) in features.iter_mut().zip(correction) {
                *value = (*value + added).max(0.0);
            }
        }
    }
}

pub(super) struct SpatialBoard {
    width: usize,
    patches: Vec<[u8; PATCH]>,
    // Four scan orders for the separable convolutions, one per quadrant.
    scan: [Vec<usize>; DIRECTIONS],
}

impl SpatialBoard {
    pub(super) fn new(grid: &Grid, local: &[[Bits; PATCH]]) -> Self {
        let width = grid.width;
        let len = grid.edges.len();
        let height = len / width;
        let patches = local
            .iter()
            .map(|patch| patch.map(|bit| bit.trailing_zeros() as u8))
            .collect();
        let scan = std::array::from_fn(|direction| {
            (0..len)
                .map(|point| {
                    let (mut x, mut y) = (point % width, point / width);
                    if direction & 1 != 0 {
                        x = width - 1 - x;
                    }
                    if direction & 2 != 0 {
                        y = height - 1 - y;
                    }
                    y * width + x
                })
                .collect()
        });
        Self {
            width,
            patches,
            scan,
        }
    }

    pub(super) fn evaluate(
        &self,
        channels: [Bits; CHANNELS],
        playable: Bits,
        weights: &SpatialWeights,
        local: &[[Hidden; 1 << CHANNELS]],
        bias: Hidden,
        head: Hidden,
        residual: Option<&ResidualWeights>,
    ) -> [f32; CELLS] {
        let mut board = [0_u8; CELLS + 1];
        for (channel, bits) in channels.into_iter().enumerate() {
            for q in points(bits) {
                board[q] |= 1 << channel;
            }
        }
        let mut fields = [bias; CELLS + 1];
        fields[CELLS] = [0.0; HIDDEN];
        // Include exact offsets across the full rectangle. Four directional
        // kernels overlap on the axes and decay by 0.75 for every step of distance.
        for (scan, products) in self.scan.iter().zip(weights.products.iter()) {
            let mut vertical = [[0.0; HIDDEN]; CELLS];
            for row in scan.chunks_exact(self.width) {
                let mut horizontal = [0.0; HIDDEN];
                for (column, &q) in row.iter().enumerate() {
                    let feature = products[usize::from(board[q])];
                    for i in 0..HIDDEN {
                        horizontal[i] = feature[i] + DECAY * horizontal[i];
                        vertical[column][i] = horizontal[i] + DECAY * vertical[column][i];
                        fields[q][i] += vertical[column][i];
                    }
                }
            }
        }
        // All cells contribute to the four directional scans. Only empty
        // playable points consume final scores. Residual layers still need
        // the activations at every neighbor.
        let needed = if residual.is_some() {
            Bits::MAX >> (128 - self.patches.len())
        } else {
            playable
        };
        for q in points(needed) {
            let features = &mut fields[q];
            let patch = &self.patches[q];
            for (&neighbor, products) in patch.iter().zip(local) {
                let product = &products[usize::from(board[usize::from(neighbor)])];
                for (sum, value) in features.iter_mut().zip(product) {
                    *sum += value;
                }
            }
            for value in features {
                *value = value.max(0.0);
            }
        }
        if let Some(residual) = residual {
            residual.apply(&mut fields, &self.patches);
        }
        let mut scores = [0.0; CELLS];
        for q in points(playable) {
            scores[q] = fields[q]
                .iter()
                .zip(head)
                .map(|(value, weight)| value * weight)
                .sum();
        }
        scores
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stones_exact_position_changes_the_far_field_score() {
        // One attack-plane coefficient in the upper-left directional kernel.
        let mut weights = [0.0; DIRECTIONS * CHANNELS * HIDDEN];
        weights[0] = 1.0;
        let weights = SpatialWeights::new(&weights);
        let grid = Grid::new(10, 2, (1 << 20) - 1).unwrap();
        let board = SpatialBoard::new(&grid, &[[0; PATCH]; 20]);
        let mut head = [0.0; HIDDEN];
        head[0] = 1.0;
        let local = [[[0.0; HIDDEN]; 1 << CHANNELS]; PATCH];
        let first = board.evaluate(
            [1, 0, 0, 0, 0, (1 << 20) - 1],
            (1 << 20) - 1,
            &weights,
            &local,
            [0.0; HIDDEN],
            head,
            None,
        );
        let second = board.evaluate(
            [1 << 1, 0, 0, 0, 0, (1 << 20) - 1],
            (1 << 20) - 1,
            &weights,
            &local,
            [0.0; HIDDEN],
            head,
            None,
        );
        for q in 0..20 {
            let (x, y) = (q % 10, q / 10);
            assert!((first[q] - SCALE * DECAY.powi((x + y) as i32)).abs() < 1e-6);
            let expected = if x == 0 {
                0.0
            } else {
                SCALE * DECAY.powi((x + y - 1) as i32)
            };
            assert!((second[q] - expected).abs() < 1e-6);
        }
        assert!(second[9] > first[9]);
    }

    #[test]
    fn restricting_output_points_keeps_the_whole_board_as_input() {
        let grid = Grid::new(4, 3, 0xfff).unwrap();
        let mut patches = [[0; PATCH]; 12];
        for (point, patch) in patches.iter_mut().enumerate() {
            patch[12] = 1 << point;
        }
        let board = SpatialBoard::new(&grid, &patches);
        let weights = SpatialWeights::new(&[0.2; DIRECTIONS * CHANNELS * HIDDEN]);
        let local = [[[0.1; HIDDEN]; 1 << CHANNELS]; PATCH];
        let evaluate = |mask| {
            board.evaluate(
                [1, 2, 0xfff, 2, 0, 0xfff],
                mask,
                &weights,
                &local,
                [0.0; HIDDEN],
                [1.0; HIDDEN],
                None,
            )
        };
        let full = evaluate(0xfff);
        let selected = evaluate(0x804);
        for q in 0..12 {
            assert_eq!(selected[q], if q == 2 || q == 11 { full[q] } else { 0.0 });
        }
    }

    #[test]
    fn residual_uses_neighbor_features_and_zero_pads_both_layers() {
        let grid = Grid::new(2, 1, 3).unwrap();
        let mut patches = [[0; PATCH]; 2];
        for (point, patch) in patches.iter_mut().enumerate() {
            patch[12] = 1 << point;
        }
        patches[0][13] = 2;
        patches[1][11] = 1;
        let board = SpatialBoard::new(&grid, &patches);
        let spatial = SpatialWeights::new(&[0.0; DIRECTIONS * CHANNELS * HIDDEN]);
        let local = [[[0.0; HIDDEN]; 1 << CHANNELS]; PATCH];
        let mut bias = [0.0; HIDDEN];
        bias[0] = 1.0;
        let mut head = [0.0; HIDDEN];
        head[0] = 1.0;
        let channels = [0; CHANNELS];
        let base = board.evaluate(channels, 3, &spatial, &local, bias, head, None);
        let mut weights = [0.0; ResidualWeights::COUNT];
        let zero = ResidualWeights::new(&weights);
        assert_eq!(
            board.evaluate(channels, 3, &spatial, &local, bias, head, Some(&zero)),
            base
        );
        // At x=1 the first layer reads x=0, and at x=0 the second reads x=1.
        weights[3 * HIDDEN * BOTTLENECK] = 2.0;
        weights[9 * HIDDEN * BOTTLENECK] = 3.0;
        weights[Convolution::<HIDDEN, BOTTLENECK>::COUNT + 5 * BOTTLENECK * HIDDEN] = 1.0;
        let block = ResidualWeights::new(&weights);
        let scores = board.evaluate(channels, 3, &spatial, &local, bias, head, Some(&block));
        assert_eq!(&scores[..3], &[6.0, 1.0, 0.0]);
    }
}
