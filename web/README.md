# golver のWeb版

- [静的版](#静的版をビルドする)は、WebAssembly でブラウザ内の死活判定を行う。 [golver 詰碁プレビュー](https://golver-sgf-preview.fuzzywhale19.chatgpt.site)
- サーバー版は、Rust / Axum のフィクスチャビューアと React / Vite の編集画面を使う。

## サーバー版を開発する

Axum 版は、`XQ` がある問題を CLI と同じ [現行仕様](https://github.com/gasin/tsumego-spec) で評価します。探索上限は1,000万評価です。`XQ` がない問題は互換解析を使います。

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

## 静的版をビルドする

静的版では Rust ソルバが WebAssembly としてブラウザ内で動きます。盤面の編集、ブラウザへの問題登録、最善手順の再生ができます。資源を無効にする裁定は着手手数を増やさず、その手直後に表示します。判定は生き・死に・コウで表示し、コウでは μ と β をパス・コウ材の順で併記します。

「問題を選ぶ」の「仕様書の例題」には、仕様書の盤面付き例題を掲載順に収録しています。追加の2題は「その他のサンプル」から選べます。

「実行モード」で次の二つから選べます。

- **最善手順（1例）**（既定）では、双方が各局面の最善値を保つ手順を一つ表示します。
- **初手ごとの最善値**では、各合法初手のあとに双方が最善を尽くしたときの値を一覧表示します。盤上の交点とパスボタンには評価を色で表示します。

ブラウザ内の探索は Wasm の線形メモリで制限します。「メモリ上限」は 128 MiB、256 MiB（既定）、512 MiB、1 GiB、2 GiB から選べます。探索を上限より手前で止め、計算後は Worker を終了します。120秒のタイムアウトもあります。

例題では選んだモードの計算済み結果を表示します。編集・登録した盤面は、モードを選んでから「死活を計算」を押します。問題局面から石を打つかパスを選ぶと、その手までの履歴を保ったまま「この局面から計算」で解き直せます。手順や初手別の値が予算内にそろわない場合は、確定した局面全体の値を表示します。

Rust の `wasm32-unknown-unknown` ターゲット、`wasm-bindgen` CLI 0.2.108、Node.js 22 を用意し、次のコマンドを実行します。出力は `web/dist-static/` です。

```sh
cargo build --release --locked -p tsumego_cli
bash web/build-static-preview.sh target/release/tsumego_cli
node web/bench-static-fixtures.mjs 5
```

ビルドでは検証用に1,000万評価を使い、各モードの代表手順や初手別の値を CLI と Wasm で照合します。公開版は [golver](https://golver.pages.dev/) で確認できます。

### サーバー版を Codespaces で使う

1. [main](https://github.com/gasin/golver/tree/main) の **Code → Codespaces** から Codespace を作成します。初回はビルドが自動で走り、作成後や再開時に Web サーバーが起動します。
2. プレビューが自動で開かない場合は **Ports** の **golver プレビュー**（`3000`）をブラウザで開きます。公開範囲は **Private** のまま使います。
3. 同じ GitHub アカウントで、スマホからその URL を開きます。**エディタ**に進むと、SGF の登録と死活計算を試せます。

URL は Codespace の起動中に使えます。停止したら [Codespaces の一覧](https://github.com/codespaces) から再開します。すでに作成済みの環境に設定を反映する場合は、VS Code のメニューから **Rebuild Container** を選びます。登録した SGF は Codespace の作業ツリーに保存されます。 [GitHub のポート転送手順](https://docs.github.com/en/codespaces/developing-in-a-codespace/forwarding-ports-in-your-codespace)

## Cloudflare Pages で公開する

Cloudflare Pages は公開ブランチ `release/web` をビルドします。GitHub Actions の **Solver checks** で検証したコミットを、公開するときにだけ `release/web` に反映します。

### 初回の設定

1. Cloudflare の **Workers & Pages → Pages → Connect GitHub** で、`gasin/golver` を接続します。GitHub App が参照できるリポジトリに `gasin/golver` を追加します。既存の Direct Upload プロジェクトから切り替える場合は、新しい Pages プロジェクトを作成します。
2. Pages のビルド設定を次のようにします。

   | 項目 | 値 |
   | --- | --- |
   | Production branch | `release/web` |
   | Framework preset | None |
   | Root directory | リポジトリのルート（空欄） |
   | Build command | `bash web/build-cloudflare-pages.sh` |
   | Build output directory | `web/dist-static` |
   | Build system | Version 3 |
   | Environment variable | `SKIP_DEPENDENCY_INSTALL=1` |

   Version 3 に含まれる Node.js と Python を使います。スクリプトが Rust と wasm-bindgen を用意して静的版をビルドします。
3. **Settings → Build → Branch control** で、Production の自動デプロイをオン、Preview branches を **None** にします。
4. 新しい `*.pages.dev` の URL で例題を選び、死活計算ができることを確認します。その後、既存プロジェクトから `golver.gasin.dev` を外し、新しいプロジェクトの **Custom domains** に追加します。

### 更新を公開する

`main` の公開したいコミットで **Solver checks** が通ったら、このコミットをマージコミットを作らず `release/web` に進めます。

```sh
git fetch origin
git push origin <検証済みのコミットSHA>:refs/heads/release/web
```

Cloudflare Pages で本番デプロイの成功とコミット SHA を確認します。

[Cloudflare Pages の Git 連携](https://developers.cloudflare.com/pages/get-started/git-integration/) · [ブランチ設定](https://developers.cloudflare.com/pages/configuration/branch-build-controls/) · [独自ドメインの設定](https://developers.cloudflare.com/pages/configuration/custom-domains/)
