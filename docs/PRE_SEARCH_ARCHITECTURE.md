# 探索ロジック導入前のアーキテクチャ確認

探索（読み）を本格導入する前に、**境界・型・エラー・テスト**の観点で手戻りが大きい項目を列挙する。実装の詳細アルゴリズムではなく、**どこに何を置くか**のチェックリストとして使う。

---

## 1. 現状で既に良い点（維持すべきこと）

| 項目 | 内容 |
|------|------|
| 依存方向 | `core` ← `sgf` ← `cli` / `web`（死活は `core::solver`、検証は `core::validate`）。 |
| I/O の分離 | `core` にファイル・HTTP が入っていない。 |
| 入力の世代管理 | `validate_v1` で検証 API を名付けて固定している。 |
| 回帰テスト | `fixtures/sgf/cases/*/case.toml` によるデータ駆動テストと Web/CLI の経路共有。 |

---

## 2. 探索前に手を付けた方がよい改善点（優先度順）

### P0 — ドメイン境界（最優先）✅ 実施済み

**問題**: `Problem` と `Board` は「詰碁入力用（固定石 `MA` あり）」と「着手・コウ・取りが必要な対局状態」が **同一型に載りかけている**。探索は後者が必要になる。

**推奨**（実装状況）:

- **入力契約**: 現行の [`Problem`](../crates/tsumego_core/src/problem.rs) を SGF／検証用の正とし、ドキュメントで役割を明記。
- **着手・探索用**: [`PlayState`](../crates/tsumego_core/src/play_state.rs) を追加。`board` + `to_play` + `ko`（将来用、現状 `None`）。`TryFrom<&Problem>` / `play_state_from_problem` が **唯一の変換点**。
- **固定石**: 盤は共有の [`Board`](../crates/tsumego_core/src/types.rs)／[`Stone.fixed`](../crates/tsumego_core/src/types.rs)。着手実装時の解釈は [ADR 0001](./adr/0001-fixed-stones-in-play-state.md) を正とする。
- 探索エンジンは原則 **`PlayState`（＋別途 `target` 等の探索入力）**のみを見る。SGF 固有の知識はアダプタに閉じる。

**効果**: 探索実装が `fixed` の解釈で毎回迷わない。詰碁ルールのバリエーション（固定石の扱い）を差し替え可能になる。

---

### P1 — 死活・解析 API の分離 ✅（静的部分）

**実装**（`tsumego_core::solver::static_life`。**[`validate_v1`](../crates/tsumego_core/src/validate.rs) のスコープ外**）:

- `analyze_static_unconditional_life` → `BensonAnalysis`
- `analyze_static_heuristic` → `StaticHeuristicAnalysis`（`Alive` にならない）
- `analyze_target_life` → 合成 `LifeAnalysis`（`benson_vital_regions` / `heuristic_eyes` 付き）
- ソルバ入口の型: [`LifeDeathAnalysis`](../crates/tsumego_core/src/solver/mod.rs)（現状は [`StaticSolver`](../crates/tsumego_core/src/solver/mod.rs) のみ）

**未着手**: `search_life_death(PlayState, SearchConfig) -> SearchResult`（探索）。

**効果**: UI は Benson とヒューリスティックを別表示可能。`case.toml` の評価は `life`（ゴールデン）を主軸に扱う。`analyze_target_life` は **交替読み**で合法手＋パスを展開し、攻め側でターゲットが取れる分岐があれば `Dead` を返し得る。

---

### P1 — エラー型の分割 ✅ 実施済み

**問題**: 旧 `InputError` に SGF 由来と検証由来が同居していた。

**実装**:

- `tsumego_core::ValidationError` — 問題制約のみ（列挙子追加は API 互換と [`stable_tag`](../crates/tsumego_core/src/validation_error.rs) / フィクスチャを揃えて更新）。`#[non_exhaustive]` は使わない。
- `tsumego_sgf::SgfError` — `Parse` / `Io`（表示は `SgfParse:` / `Io:` プレフィックス）。[`stable_tag`](../crates/tsumego_sgf/src/error.rs) で `SgfParse` / `Io`。
- `tsumego_sgf::LoadProblemError` — 上記の和。[`stable_tag`](../crates/tsumego_sgf/src/error.rs) でマニフェスト `load` 列と一致。

**実施済み（アダプタ重複解消）**: CLI / Web / フィクスチャテストはいずれも上記 `stable_tag` のみを参照（手書き `match` の三重定義は削除）。

**次の一歩**: 探索では `SearchError` 等を別型で追加。Web の HTTP マッピング表は未整備。

---

### P2 — 「探索の入力」と「探索の設定」

探索を入れるときに固定したい契約:

| 概念 | 例 |
|------|-----|
| 入力 | 初期 `PlayState`、対象連・領域、手番 |
| 設定 | 最大深さ、ノード上限、時間上限、コウルールの厳密さ、禁止手 |
| 出力 | 勝敗ラベル（不明可）、主変化（PV）、訪問ノード数、打ち切り理由 |

**推奨**: `SearchConfig` / `SearchOutcome` を **独立した型** にし、ログ・JSON と1対1対応させる。

---

### P2 — 観測性・再現性

**問題**: 探索はバグと「探索不足」の見分けが難しい。

**推奨**:

- `tracing` または構造化ログ（`cli` / `web` のみで可）
- **シード付き RNG**（任意着手順のとき）
- デバッグ用に **探索統計**（ノード数、PV 長）を `SearchOutcome` に含める

---

### P3 — アプリケーション層の薄い集約（任意）

**問題**: `tsumego_web` の `main.rs` にマニフェスト読み・ケース実行・HTTP が同居し、探索追加で肥大化しやすい。

**推奨**:

- `tsumego_app` または `tsumego_web::handlers` + `fixture_runner` モジュール分割
- 「1ケース実行」関数を **1か所** に置き、CLI からもテストからも呼べるようにする

---

### P3 — API 契約

**問題**: フロントは fetch で JSON を直接デシリアライズ。探索追加でペイロードが増えると破壊的変更が起きやすい。

**推奨**:

- レスポンスに `schema_version` フィールド
- または OpenAPI / 型共有（`typeshare` 等）は規模に応じて後からでも可

---

## 3. テスト戦略（探索を入れたあとも回る形）

| 層 | 内容 |
|----|------|
| 単体 | 合法手生成、コウ、取り、シンプルな終局パターン |
| 小さな探索 | 3x3 等の玩具盤で **必勝/必敗** が既知のケース |
| 統合 | `case.toml` の `[expect].load` → `tsumego_sgf`、`validate` → `tsumego_integration`（`core` は SGF 非依存）。`life` はマニフェストに保持。探索導入時はキーまたは専用マニフェストを追加 |
| 回帰 | ノード上限を極小にした **決定的** スモーク（フレーク防止） |

---

## 4. すぐやらなくてよいこと（過剰設計になりやすい）

- 一般 SGF ツリー全体の完全モデル化（問題定義に不要なら後回しでよい）
- マイクロサービス分割、複雑な DI コンテナ
- 探索アルゴリズムの抽象化（αβ / MCTS）を **最初から** 完璧に一般化すること（まず `PlayState` + 1エンジンで十分なことが多い）

---

## 5. 推奨する次のアクション（短い順）

1. ~~**ADR**: 「固定石を探索盤でどう扱うか」を1枚書く。~~ → [ADR 0001](./adr/0001-fixed-stones-in-play-state.md)  
2. ~~**`PlayState` の型と `Problem -> PlayState` の単一変換**~~ → `tsumego_core::play_state`  
3. ~~**死活静的 API の分割**~~ → `tsumego_core::solver::static_life`（`analyze_static_*` / `analyze_target_life`）と `LifeDeathAnalysis`。  
4. ~~**エラー型分割**~~ → `ValidationError` / `LoadProblemError` / `SgfError`。

---

## 関連

- 全体像: [DESIGN.md](./DESIGN.md)
