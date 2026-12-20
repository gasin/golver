# Rust and Lean in Codex Cloud

Add the golver repository to a Codex Cloud environment. Install rustup and Elan, then run these commands from the repository root to use the pinned [Rust](../rust-toolchain.toml) and [Lean](../lean-toolchain) versions.

```sh
rustup toolchain install
elan toolchain install "$(cat lean-toolchain)"
cargo test --workspace --locked
bash scripts/check-lean.sh
```

Rust and Lean check the compatibility engine’s revisit rules on shared abstract transition graphs. See [the scope of the Lean proofs](GAME_MODEL.md#lean-で示した性質) and [the current solver](DESIGN.md). For static checks and performance measurements, also install the [Wasm tools](../web/README.md) and follow the [verification guide](VERIFICATION.md).

After setup succeeds, select **Only me** and publish the environment. Select it in Codex Cloud on mobile or reopen the same task on desktop. Review the diff before committing.
