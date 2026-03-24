# tsumego Web UI（React + Vite）

`tsumego_web`（Rust / Axum）の **fixture ビューア** 用フロントエンドです。

バックエンドは `load_problem` → `validate_v1` → `analyze_target_life` と CLI と同じ経路でケースを評価します。`actual_load` / `actual_validate` は各 `stable_tag`（または成功時 `ok`）、`actual_life` は `Alive` / `Dead` / `Unsettled`（失敗時は検証タグや `-`）。仕様の正は **[`docs/DESIGN.md`](../docs/DESIGN.md)**。

## 開発

1. バックエンドを起動（API のみ、ポート 3000）。フィクスチャは `fixtures/sgf/cases/*/case.toml` を走査します。

   ```bash
   cargo run -p tsumego_web
   ```

2. 別ターミナルでフロントを起動（Vite が `/api` を 3000 にプロキシ）:

   ```bash
   cd web
   npm install
   npm run dev
   ```

3. ブラウザで **http://127.0.0.1:5173** を開く。

ナビの **エディタ** からフィクスチャ編集 UI（`/editor`）に移動できます。

### フィクスチャをディスクに保存する

`PUT /api/fixtures/cases/{slug}` は既定で無効です。保存ボタンを使うときはバックエンドを次のように起動します。

```bash
set TSUMEGO_ALLOW_FIXTURE_WRITE=1
cargo run -p tsumego_web
```

（PowerShell: `$env:TSUMEGO_ALLOW_FIXTURE_WRITE=1`）

- `slug` は `a-z` / `0-9` / `_` のみ。
- 書き込み先: `fixtures/sgf/cases/<slug>/problem.sgf` と `case.toml`。

## 本番ビルド（Rust から静的配信）

```bash
cd web
npm install
npm run build
```

その後、リポジトリルートから:

```bash
cargo run -p tsumego_web
```

**http://127.0.0.1:3000** で UI と API が同一オリジンになります（`web/dist` を配信）。
