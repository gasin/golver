//! `tsumego_sgf` + `tsumego_core` をまたぐ統合テスト専用クレート（`publish = false`）。
//!
//! [`tsumego_core`](../tsumego_core) は SGF に依存しない。`fixtures/sgf/cases/*/case.toml` の `[expect].validate` は `tests/sgf_acceptance.rs` で検証する。
