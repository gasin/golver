# Move ordering

The CLI and browser bundle `spatial-pair-v3.cnn`. This convolutional network preserves spatial information when ranking candidate moves. Its output affects search order only. The file contains a format header and 1,520 single-precision (32-bit) floating-point parameters.

Training used 4,488 positions from [Thomas Wolf’s GoTools tsumego database](https://lie.math.brocku.ca/GoTools/index.php?content=extra_probs). The training labels came from golver’s own comparisons of candidate moves. See the [training procedure](../docs/VERIFICATION.md#現行仕様のcnn) and the database author’s terms at the link above.

To supply a model explicitly, run the following from the repository root. Replace the model argument and its path with `--no-cnn` to disable neural move ordering.

```sh
cargo run --release --locked -p tsumego_cli -- solve \
  --sgf fixtures/benchmarks/spec-v1/6x6_black_ae.sgf \
  --model models/spatial-pair-v3.cnn
```
