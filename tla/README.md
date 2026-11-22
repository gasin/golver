# TLA+ Models

このディレクトリには、`golver` の仕様確認用の小さな TLA+ モデルを置く。

## `life_simple.tla`

コウをまったく含まない最小モデル。

含むもの:

- 局面位置 `pos`
- 手番 `toPlay`
- 終端値 `Alive / Dead`
- 遷移と終了後の stuttering

TLA+ や TLC に慣れるための最初の例として使う。

## `ko_core.tla`

`docs/KO_HANDLING.md` のうち、開始権を除いたコア部分を抽象化したモデル。

含むもの:

- `toPlay`
- `koBan`
- `resourceDelta`
- `pass`
- `ko take`
- `ko retake`
- 履歴同一性
- 骨格局面反復
- `Alive / Dead / Ko` への分類規則

含まないもの:

- 実盤面の連結や捕獲
- 値関数の完全なミニマックス定義
- 開始権の非対称

## 実行

VS Code の TLA+ 拡張で次を行う。

1. `tla/ko_core.tla` を開く
2. `TLA+: Parse module`
3. `TLA+: Check model`

モデル設定は `tla/ko_core.cfg` を使う。

初めて試す場合は、先に `tla/life_simple.tla` と `tla/life_simple.cfg` を使うと分かりやすい。
