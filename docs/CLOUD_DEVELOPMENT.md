# Rust in Codex Cloud

Add the golver repository to a Codex Cloud environment. Install rustup, then run these commands from the repository root to use the pinned [Rust](../rust-toolchain.toml) version.

```sh
rustup toolchain install
cargo test --workspace --locked
```

For static checks and performance measurements, also install the [Wasm tools](../web/README.md) and follow the [verification guide](VERIFICATION.md).

After setup succeeds, select **Only me** and publish the environment. Select it in Codex Cloud on mobile or reopen the same task on desktop. Review the diff before committing.
