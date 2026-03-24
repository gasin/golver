//! `fixtures/sgf/cases/*/case.toml` の **`expect.load`** のみ（`load_problem` が返すか・`LoadProblemError::stable_tag`）。
//!
//! `expect.validate` は [`tsumego_integration`](../../tsumego_integration) の `tests/sgf_acceptance.rs` で検証する。

use tsumego_sgf::{load_problem, load_sgf_fixture_cases};

fn sgf_fixture_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf")
}

fn fixture_path(rel: &str) -> std::path::PathBuf {
    sgf_fixture_root().join(rel)
}

#[test]
fn cases_manifest_load_expectations() {
    let root = sgf_fixture_root();
    let cases = load_sgf_fixture_cases(&root).expect("load fixture cases");
    for c in cases {
        let p = load_problem(&fixture_path(&c.file), c.max_region_points);
        match p {
            Ok(_) => {
                assert_eq!(
                    c.expected_load, "ok",
                    "case {} expected load={} but got ok",
                    c.slug, c.expected_load
                );
            }
            Err(e) => {
                let got = e.stable_tag();
                assert_eq!(c.expected_load, got, "case {} load mismatch", c.slug);
            }
        }
    }
}
