# golver

このリポジトリは、詰碁入力（SGF）の **検証**（領域導出）と **静的な死活の目安**（Benson 無条件活＋ヒューリスティック合成）までを含む基盤です。

現行の読みベース死活ソルバはコウ反復と置換表の相互作用に課題があり、**正確性保証つきの完成版ソルバ**とはまだみなしていません。今後は、ロジック上の答えを `Alive / Dead / Ko` の 3 値に限定し、時間・ノード数などの予算切れ時のみ別途 `Unknown` を返す方針で整理します。

設計・将来像・クレート境界の整理は [設計](docs/DESIGN.md)、現在の形式仕様は [詰碁のゲームモデル](docs/GAME_MODEL.md) を参照してください。クラウドで実行する手順は [Codex Cloud での Rust と Lean の開発](docs/CLOUD_DEVELOPMENT.md) にあります。

## 現在の実装状況（2026-03-20）

### 実装済み

- **ワークスペース構成**
  - `tsumego_core`: 盤面型、問題型（入力契約）、`PlayState`（着手・探索用）、`validate` モジュール（領域導出）、`solver` モジュール（静的死活）、表示整形（**SGF 非依存**）
  - `tsumego_sgf`: SGF 文字列/ファイルから `Problem` へ変換
  - `tsumego_integration`: 統合テスト専用（`fixtures/sgf/cases/*/case.toml` の `[expect].validate`。`core` + `sgf` のみ依存）
  - `tsumego_cli`: `validate` / `solve` コマンド
  - `tsumego_web`: fixture 確認用 Web UI

- **SGF 読み込み（最小対応）**
  - 読み取り対象: ルートノードのみ
  - 対応プロパティ: `SZ`, `AB`, `AW`, `PL`, `TR`, `MA`
  - 盤サイズ: `1..=19`

- **入力バリデーション**
  - `TR` 未指定検出（`TargetMissing`）
  - `TR` 複数指定検出（`TargetMultiple`）
  - `TR` が空点を指すケース検出（`TargetOnEmpty`）
  - `PL` 未指定検出（`PlayerMissing`）
  - `MA` が石のない点を指すケース検出（`FixedMarkWithoutStone`）
  - 座標範囲外検出（`InvalidCoordinate`）

- **局所領域導出**
  - `TR` を起点に BFS
  - 壁の定義: 固定石（`MA`）と盤外
  - `max_region_points` 超過検出（`RegionTooLarge`）

- **死活（`tsumego_core::solver`）**  
  合成 API [`analyze_target_life`](crates/tsumego_core/src/solver/static_life.rs) / [`analyze_target_life_with_config`](crates/tsumego_core/src/solver/static_life.rs): **Benson 無条件活**なら **`Alive`**。それ以外は **交替読み**（合法手＋パス、コウ処理込み）で判定。
  - **`Alive`**: 根局面で Benson 無条件活、または **手番が target と同色（守り）** のとき、パス／石のいずれかの応手後に無条件活が付く場合
  - **`Dead`**: **手番が target の敵（攻め）** で、**どれかの石の一手**（パス除く）で target 連が盤から消える場合
  - **`Unsettled`**: 上記以外（攻めに 1 手取りがなく、守りも即 Alive にできない場合など）

- **エラー識別子（マニフェスト・API 用）**  
  `ValidationError::stable_tag` / `LoadProblemError::stable_tag`（および `SgfError::stable_tag`）で、`fixtures/sgf/cases/*/case.toml` の `[expect].load` / `[expect].validate` と一致する固定文字列を取得します。詳細は [`fixtures/sgf/README.md`](fixtures/sgf/README.md) と [`docs/DESIGN.md`](docs/DESIGN.md) を参照。

- **CLI**
  - `cargo run -p tsumego_cli -- validate --sgf <path>`（読み込み＋`validate_v1`）
  - `cargo run -p tsumego_cli -- solve --sgf <path> [--full-board-moves]`（着手候補は既定で `derive_region` 内のみ。`--full-board-moves` で全盤。Web: `TSUMEGO_LIFE_FULL_BOARD_MOVES=1`）

- **Web UI**（`web/` = React + Vite、`tsumego_web` = API + 本番は `web/dist` 配信）
  - **開発**: ターミナル1 `cargo run -p tsumego_web`、ターミナル2 `cd web && npm install && npm run dev` → **http://127.0.0.1:5173**
  - **本番同梱**: `cd web && npm run build` のあと `cargo run -p tsumego_web` → **http://127.0.0.1:3000**（UI+API 同一オリジン）
  - 詳細は [`web/README.md`](web/README.md)

- **表示機能**（主に Web）
  - テキスト盤面表示（`X/O` 通常石、`x/o` 固定石）
  - 凡例表示（`TR=`, `PL=`, `MA=`）

- **テスト**
  - `tsumego_sgf`: パース＋`case.toml` の **`[expect].load`** のみ
  - `tsumego_core`: SGF に**依存しない**（単体テストのみ）
  - `tsumego_integration`: **`[expect].validate`** と SGF スモーク（`cargo test -p tsumego_integration`）
  - リポジトリルートで `cargo test --workspace` が通過することを前提とする

### 未実装 / 今後の候補

- SGF の分岐・手順ノード対応（現在はルートノードのみ）
- コウ・着手合法性・**読みに基づく**死活・正解性（現状の `LifeStatus` は静的解析のみ）
- 領域導出ロジックの高度化（用途に応じた定義の拡張）
- CLI 出力形式の拡張（JSON など）
- ドキュメントテスト / ベンチマーク整備

## フィクスチャ配置ルール

- 共有フィクスチャはリポジトリルートの **`fixtures/`**（SGF は **`fixtures/sgf/`**、期待値は **`fixtures/sgf/cases/<slug>/case.toml`**）。

## 実行メモ

```bash
cargo test
cargo run -p tsumego_cli -- validate --sgf fixtures/sgf/cases/minimal_default/problem.sgf
cargo run -p tsumego_cli -- solve --sgf fixtures/sgf/cases/alive_two_eyes/problem.sgf
cargo test -p tsumego_integration
# Web: 開発（Vite）
cargo run -p tsumego_web
cd web && npm install && npm run dev
# Web: 本番ビルド後は 3000 のみで UI も配信
cd web && npm run build && cd .. && cargo run -p tsumego_web
```
