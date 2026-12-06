# Codex Cloud での Rust と Lean の開発

`golver` の GitHub リポジトリを Codex Cloud の環境に追加する。互換エンジンの再訪規則は、共通の抽象遷移図を使って Rust と Lean で確認する。 [現行ソルバの設計](DESIGN.md) · [互換エンジンの証明の範囲](GAME_MODEL.md#lean-で示した性質)

## 環境の準備

リポジトリのルートで以下を実行すると、`rustup` と `elan` が指定の Rust・Lean をインストールする。 [Rust の指定](../rust-toolchain.toml) · [Lean の指定](../lean-toolchain)

```sh
rustup toolchain install
elan toolchain install "$(cat lean-toolchain)"
```

## 動作確認

```sh
cargo test --workspace --locked
bash scripts/check-lean.sh
```

静的プレビューの検証と性能計測には Wasm のツールも用意する。 [テストとベンチマーク](VERIFICATION.md)

セットアップで各コマンドが通ったことを確認し、利用範囲を `Only me` に設定してから `Publish` を選ぶ。スマホでは Codex の Cloud からその環境を選ぶ。同じクラウドタスクは PC からも開ける。作業結果をリポジトリに残すときは、差分を確認してからコミットする。
