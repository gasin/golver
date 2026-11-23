# tsumego Web UI（React + Vite）

`tsumego_web`（Rust / Axum）の **fixture ビューア** 用フロントエンドです。

SGF に着手点 `XQ` があるケースは、CLI と同じ履歴ベースのソルバで評価します。結果は `Alive`、`Dead`、`Ko` のいずれかです。探索上限（着手の評価1,000回）に達した場合は `Unknown` を表示します。`XQ` がない既存のケースは従来の解析を使います。 [ゲームモデル](../docs/GAME_MODEL.md)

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
TSUMEGO_ALLOW_FIXTURE_WRITE=1 cargo run -p tsumego_web
```

（PowerShell: `$env:TSUMEGO_ALLOW_FIXTURE_WRITE=1`）

- `slug` は `a-z` / `0-9` / `_` のみ。
- 書き込み先: `fixtures/sgf/cases/<slug>/problem.sgf` と `case.toml`。

エディタの初期盤面は、黒が `ab` に打つと白の対象石が取れる例です。「サーバでプレビュー」で `Dead` を確認し、slug を入力して保存します。手元の SGF は「SGF を貼り付け」から読み込めます。「着手点 (XQ)」を選んで盤上の交点をクリックすると、そこが着手領域に加わります。保存したケースは一覧から開けます。

`XQ[ab][bb]` はこのリポジトリ独自の SGF プロパティで、着手を許す交点を列挙します。`TR` は守り側の対象の代表点、`PL` は初手です。保存した SGF は CLI でも評価できます。

```bash
cargo run -p tsumego_cli -- solve --sgf fixtures/sgf/cases/one_move_capture/problem.sgf
```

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

## スマホで非公開プレビューする

GitHub Codespaces で `codex/game-model-ko-resources` ブランチを開き、リポジトリのルートで次を実行します。

```bash
rustup toolchain install 1.94.0 --profile minimal
npm --prefix web ci
npm --prefix web run build
TSUMEGO_ALLOW_FIXTURE_WRITE=1 cargo +1.94.0 run --locked -p tsumego_web
```

Codespaces の **Ports** で `3000` を転送し、公開範囲を **Private** にします。Codespace を起動したまま、同じ GitHub アカウントでスマホから転送先 URL を開きます。URL に `/editor` を付けると SGF の登録画面が開きます。保存先は Codespace の作業ツリーです。 [GitHub のポート転送手順](https://docs.github.com/en/codespaces/developing-in-a-codespace/forwarding-ports-in-your-codespace)
