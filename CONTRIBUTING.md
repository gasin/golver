# Contributing to golver

## Report a surprising result

A small position and a line of play are often enough to explain a disagreement. Include the stones, target, playing area, first player and any moves played since setup, including passes. An SGF with `TR`, `XQ` and `PL` works well. For browser reports, a screenshot with the area visible also helps.

Explain which reply you think changes the result. Include the actual result, the browser or CLI command, and any resource limits. If the disagreement is about how [tsumego-spec](https://github.com/gasin/tsumego-spec) defines the outcome, describe the rule you would expect.

Only share positions you have permission to publish. Keep GoTools problems, archives and derived position files out of issues, commits and logs. The checks below run without the private dataset.

## Test a change

Install [rustup](https://rustup.rs/) and Python 3. From the repository root, run the checks relevant to your change.

```sh
rustup toolchain install
cargo test --workspace --release --locked
python3 -m unittest discover -s scripts -p 'test_*.py'
python3 scripts/gotools_private.py --check-index
```

- For browser changes, [build the static site](web/README.md) and check both English and Japanese. The build compares native and Wasm results when given the CLI path.
- For search changes, add a [regression case](fixtures/README.md) and compare the value, an optimal line and all initial values, including pass. Keep the same history and budget. Document assumptions behind new restrictions in [the rule inventory](docs/SEARCH_RULES.md).
- For compatibility model changes, install [Elan](https://github.com/leanprover/elan), run `elan toolchain install "$(cat lean-toolchain)"`, then `bash scripts/check-lean.sh`.

In a pull request, describe the behavior that changed and the checks you ran. Keep new documentation in English and preserve both languages in the public UI.
