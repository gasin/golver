# Codex Cloud での Rust と Lean の開発

`golver` の非公開 GitHub リポジトリを Codex Cloud の環境に追加する。設計は [ゲームモデル](GAME_MODEL.md) に、Lean のモデルと定理は [`lean/GameModel.lean`](../lean/GameModel.lean) に、停止性の基礎補題は [`lean/LifeDeathCore.lean`](../lean/LifeDeathCore.lean) に置く。

## 環境の準備

環境のセットアップで Rust 1.94.0 と、[`lean-toolchain`](../lean-toolchain) が指定する Lean を用意する。以下は `rustup` と `elan` を使う場合の準備コマンド。リポジトリのルートで実行する。

```sh
rustup toolchain install 1.94.0 --profile minimal
elan toolchain install "$(cat lean-toolchain)"
```

## 動作確認

```sh
cargo +1.94.0 test --workspace --locked
lean -DwarningAsError=true lean/LifeDeathCore.lean
model_build=$(mktemp -d)
lean -DwarningAsError=true -o "$model_build/GameModel.olean" lean/GameModel.lean
LEAN_PATH="$model_build" lean -DwarningAsError=true --run lean/GameModelFixtures.lean
```

セットアップで各コマンドが通ったことを確認し、利用範囲を `Only me` に設定してから `Publish` を選ぶ。スマホでは Codex の Cloud からその環境を選ぶ。同じクラウドタスクは PC からも開ける。作業結果をリポジトリに残すときは、差分を確認してからコミットする。
