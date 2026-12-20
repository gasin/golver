# 詰碁生成（実験用）

9路盤に黒の生存対象と白の外壁を作り、両手番を別々に採点する。
生成と採点には Python 3.10 以降の標準ライブラリと Golver の CLI を使う。外部問題集は不要。

## 生成と再採点

リポジトリのルートで実行する。出力には毎回新しいディレクトリを指定する。

```sh
cargo build --release --locked -p tsumego_cli
cli=target/release/tsumego_cli
out=$(mktemp -d)
python3 -m scripts.generation.generate_forced "$out/base" --cli "$cli" --seed 24319 --count 500 --budget 150000 --workers 3
python3 -m scripts.generation.generate_forced "$out/branches" --cli "$cli" --pool "$out/base/puzzles.jsonl" --refutations --budget 4000000 --workers 3
```

- `puzzles.jsonl` に初手が一択の問題を保存する。`sgf` が問題、`value` が最善値、`steps` が代表手順、`stop` が一択の途切れた局面の候補。終端なら `stop` は空になる。
- `--budget` は1問の全変化で共有する。予算切れや再評価の不一致は `unresolved.jsonl` に分ける。`run.json` は集計。
- `--min-empty` と `--max-empty` は着手領域内の初期空点数を指定する。`--ko-only` はコウの問題に絞る。`--pool` に `--neighbors` または `--black-neighbors` を加えると白石または黒石を一つ増減して再採点する。

## 一択と誤答

1問だけなら `target/release/tsumego_cli forced-line --sgf problem.sgf --budget 4000000 --refutations` を使う。
各手までの履歴を再生し、パスを含む全合法手の値を比較する。コウは四成分すべてを使う。

`score` は初手側が最善値を保つために一択となる回数。初手側が選べるとき、または終端で数え終える。
相手は最善値を保つ応手のうち、一択が最も長く続く手を選ぶ。同点ならパスが少ない手順を優先する。
`--min-forced-replies 3` なら、代表手順の2・4・6手目も一択となる問題に絞る。

`--refutations` は不正解の盤上初手ごとに、咎める側の一択を数える。
正解図より初手側を不利にできる応手が複数あれば、最善の応手が一つでもそこで止める。
誤答側は誤答後の最善値を維持する。`refutations` に応手の値と手順、`trap` に最も長く一択が続く誤答、`balance` に正解・誤答の短い方の点数を記録する。

## 任意の選別

```sh
python3 -m scripts.generation.rank_surprises "$out/branches/puzzles.jsonl" "$out/close.jsonl" --close-ko \
  --katago "$KATAGO" --config "$KATAGO_CONFIG" --model "$KATAGO_MODEL"
```

KataGo の実行ファイル・解析設定・重みを別途指定する。盤上の合法手に限って方策を正規化し、回転・反転の8通りを平均する。
`--close-ko` は正解も誤答もコウで、誤答が方策の上位2手に入り、誤答後の2〜6手目が上記の基準で一択になる形を探す。
正解図では2手目が一択かつ方策の1位以外であることも求める。候補が0件のこともある。
方策順位は人間の第一感の目安で、正誤は Golver で判定する。

`scripts/generation/reduce_tsumego.py` は石を削りながら最善値と代表手順が変わらないことを確かめる。誤答の変化は削減後に再採点する。
