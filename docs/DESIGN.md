# golver 設計書

本ドキュメントは、`golver` の高レベル設計を示す。
目的は、各クレートとドキュメントの責務を明確にし、詳細仕様と実装メモをここに混在させないことである。

---

## 1. 目的

`golver` は、詰碁問題を読み込み、検証し、局所領域を定め、死活を判定するためのワークスペースである。

設計上の目標は次の 3 点である。

- 問題入力、検証、死活判定の責務を分離する
- Rust のドメイン層を UI やファイル形式から独立させる
- 仕様書、設計書、実装メモの置き場を分ける

---

## 2. 設計原則

| 原則 | 内容 |
|------|------|
| **依存の一方通行** | `core` ← `sgf` ← `cli` / `web`。`core` は I/O や HTTP に依存しない。 |
| **ドメインとアダプタの分離** | 囲碁の意味論と死活判定は `core` に置き、ファイル形式や UI は外側に置く。 |
| **入力契約の固定** | 問題検証や入力形式は `validate_v1` のように世代名で固定し、破壊的変更を局所化する。 |
| **エラー責務の分離** | 読み込みエラー、検証エラー、探索打ち切りは別の層で扱う。 |
| **詳細は専用文書へ** | コウ仕様、探索意味論、fixture 規約などの詳細は別文書に切り出す。 |

---

## 3. レイヤ構成

```text
tsumego_cli   tsumego_web
      \         /
       \       /
        tsumego_sgf
             |
        tsumego_core
```

- `tsumego_core`
  - 盤面型、問題型、検証、死活判定のコア
- `tsumego_sgf`
  - SGF を `Problem` へ変換するアダプタ
- `tsumego_cli`
  - コマンドライン入口
- `tsumego_web`
  - Web API と開発用編集機能
- `web/`
  - フロントエンド UI

---

## 4. クレート責務

### 4.1 `tsumego_core`

責務:

- `Board`、`Point`、`Stone` などの基本型
- `Problem` と `PlayState` などのドメイン状態
- `validate` による問題検証
- `solver` による死活判定

非責務:

- SGF のパース
- ファイル I/O
- HTTP / JSON / HTML

### 4.2 `tsumego_sgf`

責務:

- SGF を `tsumego_core::Problem` に変換する
- SGF 読み込みエラーを表現する

非責務:

- 死活意味論の決定
- 探索アルゴリズムそのもの

### 4.3 `tsumego_cli`

責務:

- 引数解釈
- `load -> validate -> solve` の CLI 入口
- 人間向け出力

### 4.4 `tsumego_web`

責務:

- API 提供
- fixture 編集やプレビューの開発用導線
- `web/` の成果物配信

### 4.5 `tsumego_integration`

責務:

- `sgf` と `core` をまたぐ fixture ベースの回帰テスト

---

## 5. コア概念

- `Problem`
  - 入力として与えられる問題定義
- `PlayState`
  - 着手や探索の対象となる局面状態
- `Region`
  - 局所解析の対象領域
- `LifeStatus`
  - 死活判定の結果

`LifeStatus` の厳密な意味論やコウの扱いは、本書では定義しない。
それらは専用文書を正とする。

---

## 6. ソルバ方針

ソルバ層は、最終的に `Alive / Dead / Ko` の 3 値意味論を目指す。

ただし、ここで定めるのは方針のみであり、次の詳細は別文書に委ねる。

- コウの意味論
- 反復処理
- 値関数
- 探索打ち切り時の扱い

死活とコウのモデルは [詰碁のゲームモデル](./GAME_MODEL.md) を参照する。

---

## 7. エラー設計

高レベルには次の 3 層に分ける。

- 読み込みエラー
  - 例: SGF 構文、ファイル I/O
- 検証エラー
  - 例: `Problem` として不正
- 探索実行上の失敗または打ち切り
  - 例: 将来の `Unknown`、探索打ち切り

具体的な型やタグの詳細は、各クレート実装を参照する。

---

## 8. テスト方針

- 期待値は fixture に集約する
- 単体テストは `core` / `sgf` に寄せる
- クレート横断の回帰は `tsumego_integration` で行う

fixture の詳細な規約は本書では扱わない。

---

## 9. 関連文書

- [GAME_MODEL.md](./GAME_MODEL.md)
  - 現行のゲームモデルとコウの評価
- [KO_HANDLING.md](./KO_HANDLING.md)
  - コウ開始権を扱う先行案
- [PRE_SEARCH_ARCHITECTURE.md](./PRE_SEARCH_ARCHITECTURE.md)
  - 探索導入前の整理
- [adr/0001-fixed-stones-in-play-state.md](./adr/0001-fixed-stones-in-play-state.md)
  - 固定石と `PlayState` の扱い
- [fixtures/sgf/README.md](../fixtures/sgf/README.md)
  - fixture 規約

---

## 10. 補足

本書はアーキテクチャ文書であり、詳細仕様書や現状実装メモではない。
仕様を詰める場合は専用文書へ追記し、本書には責務と境界のみを残す。
