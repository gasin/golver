# Move ordering

| Weights | Role |
| --- | --- |
| [spatial-pair-v3.cnn](spatial-pair-v3.cnn) | Default ordering in the browser and CLI |
| [bundled-proof-cost.cnn](bundled-proof-cost.cnn) | Orders moves for the experimental `--finite-proof` and `--shared-proof` options |
| [bundled-order.cnn](bundled-order.cnn) | Synthetic v1 weights used to initialize training, including v3. The solver does not embed this file |

The default model is `spatial-pair-v3.cnn`. This convolutional network preserves spatial information when ranking candidate moves. Its output affects search order only. The file contains a format header and 1,520 single-precision (32-bit) floating-point parameters.

Training used 4,488 positions from [Thomas Wolf’s GoTools tsumego database](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs). The training labels came from golver’s own comparisons of candidate moves. See the [v3 training guide](TRAINING.md#spatial-pair-model-v3) and the database author’s terms at the link above.

The CLI can pick up `gotools-default-order.cnn` from the working directory for value and line searches. Use `--bundled-cnn` to force the shipped weights. Use `--cnn-min-candidates` to change the default threshold of four ordinary moves.

To supply a model explicitly, run the following from the repository root. Replace the model argument and its path with `--no-cnn` to disable neural move ordering.

```sh
cargo run --release --locked -p tsumego_cli -- solve \
  --sgf fixtures/benchmarks/spec-v1/6x6_black_ae.sgf \
  --model models/spatial-pair-v3.cnn
```
