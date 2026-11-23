# tsumego Web UI（React + Vite）

`tsumego_web`（Rust / Axum）の **fixture ビューア** 用フロントエンドです。

Axum 版は、SGF に着手点 `XQ` があるケースを CLI と同じ履歴ベースのソルバで評価します。結果は `Alive`、`Dead`、`Ko` のいずれかです。探索上限（着手の評価1,000回）に達した場合は `Unknown` を表示します。`XQ` がない既存のケースは従来の解析を使います。 [ゲームモデル](../docs/GAME_MODEL.md)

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

[静的プレビューを開く](https://golver-sgf-preview.fuzzywhale19.chatgpt.site/) と、Rust ソルバが WebAssembly としてブラウザ内で動きます。サイトは所有者限定で、スマホからは同じ ChatGPT アカウントで開きます。最初から一手で取る例と一手で二眼を作る例を選べます。SGF を貼り付けて着手範囲を指定したり、保存した問題をそのブラウザで開き直したりできます。別の端末に渡す場合は SGF をダウンロードします。

死活を計算すると、最善手順と判定の根拠が表示されます。「前の手」「次の手」や手順のボタンで盤面を確認できます。結果が同じ手順の間では、手数の短い方を表示します。

探索回数には、通常探索と連続パス後の判定で実際に評価した着手を数えます。パスも含みます。静的プレビューの上限は100,000回で、`Unknown` の場合は評価した回数と上限を表示します。同じ盤面で確定した連続パス後の判定は、一回の計算の中で再利用します。

「新規作成」で空の盤を開き、盤サイズと初手を選びます。編集ツールを切り替え、交点をタップして石・生存対象・固定石・着手点を設定します。問題名を入れて「このブラウザに登録」を押すと、問題一覧から開き直せます。例題や貼り付けた SGF も初期局面で編集できます。

静的ファイルを再生成するには、Rust 1.94.0 の `wasm32-unknown-unknown` ターゲットと `wasm-bindgen` CLI 0.2.108 を用意し、リポジトリのルートから `bash web/build-static-preview.sh` を実行します。出力は `web/dist-static/` です。

### サーバー版を Codespaces で使う

1. [作業ブランチ](https://github.com/gasin/golver/tree/codex/game-model-ko-resources) の **Code → Codespaces** から Codespace を作成します。初回はビルドが自動で走り、作成後や再開時に Web サーバーが起動します。
2. プレビューが自動で開かない場合は **Ports** の **golver プレビュー**（`3000`）をブラウザで開きます。公開範囲は **Private** のまま使います。
3. 同じ GitHub アカウントで、スマホからその URL を開きます。**エディタ**に進むと、SGF の登録と死活計算を試せます。

URL は Codespace の起動中に使えます。停止したら [Codespaces の一覧](https://github.com/codespaces) から再開します。すでに作成済みの環境に設定を反映する場合は、VS Code のメニューから **Rebuild Container** を選びます。登録した SGF は Codespace の作業ツリーに保存されます。 [GitHub のポート転送手順](https://docs.github.com/en/codespaces/developing-in-a-codespace/forwarding-ports-in-your-codespace)
