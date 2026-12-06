# golver の構成

## ソルバの入口

`XQ` で着手範囲を指定した SGF は、CLI・Wasm・Axum が共通の `tsumego_spec::Game` を通して解く。結果は生き、死に、四成分つきのコウ。値が確定する前に予算を使い切ると `Unknown` になる。 [tsumego-spec](https://gasin.github.io/tsumego-spec/introduction.html) · [SGF と探索の接続](../crates/tsumego_core/src/solver/tsumego_spec.rs)

CLI と Axum は `XQ` を省いた入力を、着手範囲を導出する互換の死活解析で扱う。旧モデルの資料は `LocalGame` と `game_model` による回帰検証の説明を含む。 [互換解析の実装](../crates/tsumego_core/src/solver/static_life.rs) · [互換モデルの探索](SEARCH.md)

## 現行の探索

値だけを求める場合は、必要になった局面から展開する。手順つきでは、既定で幅優先に展開してから比較し、値、代表手順、全合法初手の値を順に求める。 [現行ソルバの探索仕様](SPEC_SEARCH.md) · [データ構造](SEARCH_DATA.md)

## 履歴と結果を再利用する条件

合法手と盤面終端は履歴と独立したデータとして保持する。有限手で盤面終端に至る証明は、再訪との照合を経て使う。値の上下界と確定値は、再訪用の履歴が空の入口で再利用する。 [終端証明とキャッシュ](SPEC_SEARCH.md#終端証明とキャッシュ)

## 実装の担当

| ファイル | 担当 |
| --- | --- |
| [spec_engine.rs](../crates/tsumego_core/src/solver/spec_engine.rs) | 盤面操作、終端判定、値の比較と結果の組み立て。 |
| [history.rs](../crates/tsumego_core/src/solver/spec_engine/history.rs) | 資源の消費、再訪時の判定、コウの有理数評価。 |
| [board_graph.rs](../crates/tsumego_core/src/solver/spec_engine/board_graph.rs)・[board_builder.rs](../crates/tsumego_core/src/solver/spec_engine/board_builder.rs) | 盤面と局面の索引、展開、強連結成分、盤面終端の証明。 |
| [entry_cache.rs](../crates/tsumego_core/src/solver/spec_engine/entry_cache.rs) | 再訪履歴が空の入口で使う上下界と確定値。 |
| [finite_proof.rs](../crates/tsumego_core/src/solver/spec_engine/finite_proof.rs)・[cnn_order.rs](../crates/tsumego_core/src/solver/spec_engine/cnn_order.rs) | 手数を限った有限証明と候補手の順位付け。 |
| [finish.rs](../crates/tsumego_core/src/solver/spec_engine/finish.rs) | 生き・死にの手順で、決着までの手数を求める。 |

探索の改善は、値のみと手順つきを分けて、確定値・初手別の値・手順を照合する。ルール評価、盤面終端の評価、局面展開を個別に比べると、改善対象を絞れる。 [検証手順](VERIFICATION.md) · [性能基準](benchmarks/README.md) · [Web の構成](../web/README.md)
