# golver 設計書（アーキテクチャ・将来像）

本ドキュメントは、これまでの場当たり的な機能追加を整理し、**将来の拡張に耐える境界と責務**を明示するためのものです。実装の詳細より **「何がどこに属し、何をしないか」** を優先して記述します。

---

## 1. プロダクトの将来像（ビジョン）

### 1.1 短期〜中期で目指すもの

- **詰碁問題の入力パイプライン**: SGF（および将来の形式）から、検証済みの「問題表現」へ一貫して変換する。
- **局所性の保証**: 大盤全体ではなく、解析対象となる領域を明示的に定義し、コストと安全性の両面で制御する。
- **死活・正解性の段階的導入**:
  - 現状: 静的な無条件生き（Benson 系）と簡易分類の併用。
  - 将来: 着手ルール付き盤、探索（読み）、詰碁としての「解」の定義。
- **観測可能性**: CLI / Web で同じロジックを通し、フィクスチャで期待値を一元管理する。

### 1.2 明示的に「今はやらない」こと（スコープ外の例）

- 完全な SGF 仕様実装（分岐ツリー、注釈の網羅など）は **別レイヤー** とし、まずは問題定義に必要な最小集合から拡張する。
- プロ棋士レベルの死活エンジン単体は必須としない。必要なら **外部エンジン連携** や **限定領域での探索** を検討する。

---

## 2. 設計原則

| 原則 | 内容 |
|------|------|
| **依存の一方通行** | `core` ← `sgf` ← `cli` / `web`。`core` は I/O・HTTP・CLI に依存しない。 |
| **ドメインとアダプタの分離** | 「囲碁の意味」は `core`。「ファイル形式・UI」はクレート境界の外側。 |
| **バージョン付き API** | 問題検証や入力形式は `validate_v1` のように **世代を名前で固定**し、破壊的変更を隔離する。 |
| **エラー型の整理** | 入力エラー（SGF/制約）と、将来のルール違反・探索打ち切りは分離を検討する。マニフェスト／JSON 用の **固定タグ**は [`stable_tag`](../crates/tsumego_core/src/validation_error.rs)（検証）と [`LoadProblemError::stable_tag`](../crates/tsumego_sgf/src/error.rs)（読み込み全体）に集約する。 |
| **テストはデータ駆動** | 期待値は `fixtures/sgf/cases/<slug>/case.toml` に集約し、テストコードは機械的に検証する。 |

---

## 3. レイヤード・アーキテクチャ（目標像）

```
                    ┌─────────────┐     ┌─────────────┐
                    │  tsumego_cli │     │ tsumego_web │
                    └──────┬──────┘     └──────┬──────┘
                           │                    │
                           └──────────┬─────────┘
                                      │
                              ┌───────▼────────┐
                              │  tsumego_sgf   │  … 形式適合（SGF 等）
                              └───────┬────────┘
                                      │
                              ┌───────▼────────┐
                              │  tsumego_core  │  … `validate`（領域） / `solver`（死活・将来探索）
                              └────────────────┘
```

- **Application 層**（現状は `cli` / `web` に混在）  
  将来的には「ユースケース」単位の薄いモジュールやクレートに切り出してもよい（例: `tsumego_app`）。必須ではない。
- **Infrastructure**（ファイル読み込み、HTTP）は各バイナリ／アダプタ側に置き、`core` に漏らさない。

---

## 4. クレート別責務（現状と目標）

### 4.1 `tsumego_core`（ドメインコア）

**責務**

- 盤・石・座標などの **不変条件が明確な型**。
- **問題（Problem）**: SGF／検証の **入力契約**（盤、手番、`target`、`max_region_points` など）。
- **着手状態（PlayState）**: ルール層・探索が参照する盤面スナップショット。[`play_state`](../crates/tsumego_core/src/play_state.rs) モジュール。`Problem` からは `TryFrom`／`play_state_from_problem` のみで変換する。
- **検証モジュール [`validate`](../crates/tsumego_core/src/validate.rs)**: 局所領域 BFS、[`validate::validate_v1`](../crates/tsumego_core/src/validate.rs)（**死活・探索は含めない**）。
- **ソルバモジュール [`solver`](../crates/tsumego_core/src/solver/mod.rs)**: 死活など「問題に答える」処理（現状は **静的解析のみ**）。公開 IF は [`LifeDeathAnalysis`](../crates/tsumego_core/src/solver/mod.rs) / [`StaticSolver`](../crates/tsumego_core/src/solver/mod.rs)、低レベルは [`solver::static_life`](../crates/tsumego_core/src/solver/static_life.rs)。

**非責務**

- SGF 文字列のパース、ファイル I/O。
- HTTP / JSON / HTML。

**将来の整理案（リファクタ指針）**

- **実施済み**: `ValidationError`（`tsumego_core`）と `SgfError` / `LoadProblemError`（`tsumego_sgf`）に分割。
- 将来: `AnalysisError` / `SearchError`（解析・探索の打ち切り等）は `solver` 配下または専用モジュールで追加。
- **「静的無条件生き」** と **「読みベース」** は別公開 API（＋将来は `LifeDeathAnalysis` の別実装）で分ける。
- `Board` と「着手可能な対局盤（コウ・取り・禁止手）」は **別型** を検討（詰碁用の固定石付き盤と混ぜない）。

### 4.2 `tsumego_sgf`（SGF アダプタ）

**責務**

- SGF → `tsumego_core::Problem` への **マッピング**（現状はルートノード最小集合）。
- パースエラーを `core` が理解できる形（または専用エラー）に変換。

**非責務**

- 死活アルゴリズム、領域の意味論の最終決定（`core` の契約に従うだけ）。

**将来の整理案**

- `parse` と `load` を分離: `SgfDocument` → `ProblemBuilder` → `Problem`。
- プロパティ対応表を **表形式ドキュメント**（本書の付録または `docs/sgf-mapping.md`）で管理。

### 4.3 `tsumego_integration`（統合テスト専用）

**責務**

- [`tsumego_sgf`](../crates/tsumego_sgf) と [`tsumego_core`](../crates/tsumego_core) をまたぐ **回帰テスト**（`fixtures/sgf/cases/*/case.toml` の **`[expect].validate` / `[expect].life`**、SGF 文字列スモーク）。
- `publish = false`。ライブラリとしての公開 API は持たない。

**非責務**

- 製品機能。`tsumego_core` に SGF 依存を置かないための **テスト専用置き場**。

### 4.4 `tsumego_cli`（CLI アダプタ）

**責務**

- 引数解釈、終了コード、人間向けメッセージ。
- **`validate`**: `load_problem` + `validate_v1`。
- **`solve`**: 上記のあと `analyze_target_life_with_config`（着手候補は既定で `derive_region` 内、`--full-board-moves` で全盤。標準出力に `Alive` / `Ko` / `Dead` / `Unsettled`）。
- テキスト盤の表示は **Web**（`format_problem`）。フィクスチャ一覧も **Web** または `cargo test -p tsumego_integration`。

**非責務**

- ドメインロジックの複製（表示以外の判定は `core` / `sgf` に委譲）。

### 4.5 `tsumego_web`（Web アダプタ）

**責務**

- HTTP API（`/api/*`）。開発用に **フィクスチャ編集**（`POST /api/preview-draft`、`PUT /api/fixtures/cases/{slug}` 等）と `web/` の **エディタ UI**（`/editor`）を提供。書き込みは `TSUMEGO_ALLOW_FIXTURE_WRITE=1` のときのみ。
- 本番: `web/dist` の静的配信（Vite ビルド成果物）。開発時は Vite（5173）が `/api` をバックエンド（3000）へプロキシ。
- `case.toml` と SGF パスは `CARGO_MANIFEST_DIR` 基準の相対パスで解決（実行時カレントに依存しない）。

**将来の整理案**

- マニフェストパス・`web/dist` パスを **環境変数**（例: `TSUMEGO_MANIFEST`, `TSUMEGO_WEB_DIST`）で上書き可能にする。

---

## 5. ドメインモデル（概念）

### 5.1 コア概念

- **Board / Stone / Point**: 幾何と配置。`fixed`（固定石）は着手ルールでの解釈を [ADR 0001](./adr/0001-fixed-stones-in-play-state.md) に従う。
- **Problem**: ソルバ／検証器への **入力**（メタ付き）。フィールド追加時は `validate_vN` で互換を切る。
- **PlayState**: **着手・探索**用の状態（`board`, `to_play`, `ko`）。`target` は `Problem` 側に残し、探索 API は `PlayState` と `Point` 等を組み合わせて受け取る想定。
- **Region**: 局所解析の対象集合。定義（BFS の壁条件など）は **ドキュメントとテストで固定**する。

### 5.2 死活（Life / Death）— `tsumego_core::solver`

- **`analyze_static_unconditional_life`**（`static_life`）: Benson 系の **無条件生き**のみ（`BensonAnalysis`）。
- **`analyze_static_heuristic`**: 真眼風領域の **静的ヒューリスティック**（探索なし・近似、`StaticHeuristicAnalysis`。`Alive` にはならない）。
- **`analyze_target_life` / `analyze_target_life_with_config`**: 上記を合成した **UI / フィクスチャ向け**の `LifeAnalysis`（交替読み＋コウ処理、`LifeSearchConfig` は着手列挙方針などを制御）。
- **エントリ**: `LifeDeathAnalysis::analyze_life` / `analyze_life_with_config`（`StaticSolver`）。
- **将来**: `search_life_death(PlayState, SearchConfig)` 等で探索結果を **別型**で並べ、`LifeDeathAnalysis` の別実装として差し替え可能にする。

#### 合成 `LifeStatus`（`load` + `validate` 成功後）

`validate_v1` まで通った問題に対し、`analyze_target_life` は **Benson 無条件活**と **交替読み**（手番の合法石＋**パス**、コウ処理込み）を組み合わせる。

| 値 | 意味（実装基準の要約） |
|----|-------------------------|
| `Alive` | 根で Benson 無条件活、または守り手番でパス／石のいずれかの後に無条件活 |
| `Dead` | **攻め手番**（`to_play` が target の敵色）で、**いずれかの石の一手**が target を取る（**パスは取りに寄与しない**） |
| `Unsettled` | 上記以外 |

`analyze_target_life` が `Err` になるのは主にターゲット連の不整合（例: `TargetOnEmpty`）など **検証系エラー**で、上記とは別扱い。

---

## 6. エラー設計

### 6.1 現状

- **`ValidationError`**（`tsumego_core`）: 問題意味・盤制約（`TargetMissing`, `RegionTooLarge`, `InvalidCoordinate` 等）。列挙子追加は破壊的変更として扱い、必要なら `validate_vN` で世代分けする。`#[non_exhaustive]` は **付けない**（追加時に `match` / [`stable_tag`](../crates/tsumego_core/src/validation_error.rs) の更新漏れをコンパイルで検知する）。
- **`SgfError`**（`tsumego_sgf`）: 字句・構文・ファイル I/O（`Parse`, `Io`）。表示は従来どおり `SgfParse: …` / `Io: …` 形式。[`stable_tag`](../crates/tsumego_sgf/src/error.rs) で `SgfParse` / `Io` を返す。
- **`LoadProblemError`**: `Sgf` または `Validation` の和。`load_problem` / `parse_sgf_to_problem` の戻り型。[`stable_tag`](../crates/tsumego_sgf/src/error.rs) は内側のエラーに委譲（`case.toml` の `[expect].load` と一致させる）。

### 6.2 推奨する進化

1. Web API では **HTTP ステータスと JSON エラーコード** を `LoadProblemError` / `ValidationError` と対応表で定義（別ドキュメント可）。
2. 探索導入時は `SearchError` 等を `ValidationError` と混ぜず、別型で返す。

---

## 7. テスト戦略とフィクスチャ

### 7.1 方針

- **Golden データ**: SGF ファイル＋`fixtures/sgf/cases/<slug>/case.toml` で期待値を一元管理。
- **単体テスト**: アルゴリズム（BFS、パースの断片）は `core` / `sgf` 内の小さなケースで担保。
- **回帰**: **`[expect].load`** は `tsumego_sgf`、**`[expect].validate`** は [`tsumego_integration`](../crates/tsumego_integration) の `tests/sgf_acceptance.rs`（走査は [`load_sgf_fixture_cases`](../crates/tsumego_sgf/src/fixture_cases.rs)）。**`[expect].life`** はマニフェストに保持するが、現行の同テストでは未照合。**`tsumego_core` は SGF 非依存**のまま。

### 7.2 `case.toml` フィールドの意味（現行）

各ケースは **`fixtures/sgf/cases/<slug>/`** に `case.toml` と **`problem.sgf`** を同居させる（推奨）。`load_sgf_fixture_cases` が解決する **`file`** は通常 `cases/<slug>/problem.sgf`（`fixtures/sgf/` からの相対パス）。  
- **`max_region_points`**: 領域上限。  
- **`[expect].load` / `[expect].validate`**: それぞれ [`LoadProblemError::stable_tag`](../crates/tsumego_sgf/src/error.rs) / [`ValidationError::stable_tag`](../crates/tsumego_core/src/validation_error.rs) の戻り値と一致（成功時は `ok`）。  
- **`[expect].life`**: 死活の期待。`Alive` / `Dead` / `Unsettled` / `Ko`、または検証しない場合は `-`。  
- **`note`**: 人間向けメモ。  
フィールドの追加・変更時は **本書と `fixtures/sgf/README.md` を同時更新**する。

---

## 8. 観測性・開発体験

- **Web** は `load_problem` + `validate_v1` + 死活（`analyze_target_life_with_config`、`TSUMEGO_LIFE_FULL_BOARD_MOVES`）をケース表示で通す。**CLI** は `validate` / `solve` のみ。盤テキスト表示は Web のみ。ロジックの二重実装は禁止し、共通処理は `tsumego_core` / `tsumego_sgf` に置く。
- 長期的には **構造化ログ**（`tracing`）を `web` / `cli` のみに導入してよい。
- パフォーマンスが問題になったら、`core` に **ベンチマーク用の公開境界**（例: `bench_region_only`）を限定追加。

---

## 9. リファクタリングロードマップ（提案）

優先度はプロジェクトの直近目標に合わせて調整する。

| フェーズ | 内容 |
|----------|------|
| **P0 文書化** | 本設計書、`sgf-mapping.md`（プロパティ対応表）、`case.toml` 規約の固定。 |
| **P1 エラー分割** | ✅ `ValidationError` / `SgfError` / `LoadProblemError`。 |
| **P2 死活 API（静的）** | ✅ Benson / ヒューリスティック / 合成の分離。探索は未実装。 |
| **P3 SGF 中間表現** | `SgfRoot` / `SgfGameTree` と `Problem` ビルダー。 |
| **P4 着手ルール** | `PlayState` に合法手・コウ・取りを実装。`Problem` からは既存の `play_state_from_problem` を経由。 |
| **P5 Web フロント分離** | `web/` で React 分離済み。API 契約（`schema_version` / OpenAPI 等）を検討。 |

---

## 10. 意思決定記録（ADR）について

非自明な選択（例: Benson の定義、固定石を壁とみなす領域 BFS）は **短文の ADR** を `docs/adr/NNNN-title.md` に残すことを推奨する。

テンプレート例:

- 状況 / 決定 / 理由 / 結果 / 代替案

---

## 11. 関連ファイル

| ファイル | 役割 |
|----------|------|
| `README.md` | 利用者向け概要・実行方法 |
| `docs/DESIGN.md` | 本書（アーキテクチャ・境界・将来像） |
| `docs/PRE_SEARCH_ARCHITECTURE.md` | **探索導入前**の境界・型・エラー・テストのチェックリスト |
| `docs/adr/0001-fixed-stones-in-play-state.md` | 固定石を `PlayState`/着手でどう扱うか |
| `crates/tsumego_core/src/validate.rs` | 領域検証 `validate_v1` |
| `crates/tsumego_core/src/validation_error.rs` | `ValidationError` と [`stable_tag`](../crates/tsumego_core/src/validation_error.rs) |
| `crates/tsumego_sgf/src/error.rs` | `SgfError` / `LoadProblemError` と `stable_tag` |
| `crates/tsumego_core/src/solver/mod.rs` | ソルバ公開 IF（`LifeDeathAnalysis`, `StaticSolver`） |
| `crates/tsumego_core/src/solver/static_life.rs` | 静的死活（Benson / ヒューリスティック / 合成） |
| `fixtures/README.md` | リポジトリ共通フィクスチャのレイアウト |
| `fixtures/sgf/README.md` | SGF ツリーと `cases/*/case.toml` 規約 |
| `fixtures/sgf/cases/` | 1 ケース 1 ディレクトリ（`case.toml` + `problem.sgf` 同居が規約） |
| `crates/tsumego_integration/tests/sgf_acceptance.rs` | `[expect].validate`（`core` は SGF 非依存のまま） |

---

## 改訂履歴

| 日付 | 内容 |
|------|------|
| 2026-03-20 | 初版（場当たり実装の整理と将来像の明文化） |
| 2026-03-22 | P0: `PlayState` と `Problem` 変換、ADR 0001（固定石） |
| 2026-03-22 | P1: エラー型分割（`ValidationError`, `LoadProblemError`, `SgfError`） |
| 2026-03-22 | 共有フィクスチャを `fixtures/sgf/` に再配置（`valid/` / `error/` / `life/`） |
| 2026-03-22 | 死活: `analyze_static_unconditional_life` / `analyze_static_heuristic` / 合成 `analyze_target_life` |
| 2026-03-20 | `tsumego_core` 内に `validate` / `solver` モジュール化（死活は `solver`、検証は `validate`）。クレート分割は見送り |
| 2026-03-20 | エラー `stable_tag` 集約、`ValidationError` から `#[non_exhaustive]` 削除。`LifeStatus` 三値・マニフェスト列を設計書に明記 |
| 2026-03-20 | `tsumego_integration` 再導入（`validate`/`life` 列）。CLI から `view` を削除 |
| 2026-03-20 | CLI: `solve` サブコマンド（`validate_v1` 後に `analyze_target_life`） |
| 2026-03-20 | `cases.tsv` を廃止し `fixtures/sgf/cases/<slug>/case.toml` に移行（参照型・`problem.sgf` 同居型の両対応、`load_sgf_fixture_cases`） |
| 2026-03-20 | 共有 `valid/` / `error/` / `life/` の SGF を廃止し、全ケースを `cases/<slug>/problem.sgf` 同居に統一 |
