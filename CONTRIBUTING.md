# Contributing to golver

## Report a problem

Use the [issue forms](https://github.com/gasin/golver/issues/new/choose) for a software bug or a position with a surprising result. If you cannot access GitHub Issues, contact [@_gacin on X](https://x.com/_gacin). English and Japanese are welcome.

For a position, include the starting board, player to move, target and playing area. A screenshot showing the area or an [SGF with `PL`, `TR` and `XQ`](crates/tsumego_sgf/README.md) works well. List trial moves in order, including passes. Include the actual and expected results, browser or CLI command and any search limits.

Only share positions you can publish. Keep GoTools problems, converted SGFs and per-position results out of issues, screenshots, commits and logs.

## Propose a change

Describe what changed and which [checks](docs/VERIFICATION.md#tests) you ran. For a solver fix, include a small [regression case](fixtures/sgf/cases/README.md). Record any new pruning assumptions in the [rule inventory](docs/SEARCH_RULES.md).

Write documentation in English. Check both English and Japanese when changing the browser UI.
