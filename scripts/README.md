# Development tools

Run the tools as Python modules from the repository root. Use the commands below to inspect arguments and the linked guides for runnable examples. Build the native solver with `cargo build --release --locked -p tsumego_cli` before running solver workloads.

| Task | Command help | Guide |
| --- | --- | --- |
| Measure the public suite | `python3 -m scripts.benchmarks.spec_benchmark run --help` | [Compare with the baseline](../docs/benchmarks/README.md) |
| Generate original positions | `python3 -m scripts.generation.generate_forced --help` | [Generation, ranking and reduction](../docs/GENERATION.md) |
| Train a model on synthetic positions | `python3 -m scripts.training.train_bundled_cnn --help` | [Model training](../models/TRAINING.md#synthetic-positions) |

The public benchmarks and tests use the Python standard library. Training requires NumPy. The optional residual model also uses PyTorch. The [model overview](../models/README.md) describes the weights shipped with golver.

## Tests and private data

```sh
python3 -m unittest discover -s scripts -t . -p 'test_*.py'
python3 scripts/gotools_private.py --check-index
```

The public runner loads the [GoTools package](benchmarks/gotools/) only for private runs and comparisons. See [private suites](../docs/benchmarks/GOTOOLS.md) for preparation and measurement. The package tests use synthetic inputs.

The [Git hooks](../.githooks/) call the shared private-data checker directly. To enable them in this checkout, run `git config core.hooksPath .githooks`. Keep GoTools archives, extracted positions and per-position results outside the repository. See [dataset terms](../fixtures/benchmarks/README.md#gotools).
