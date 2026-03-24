//! `fixtures/sgf/cases/*/case.toml` の `expect.validate` / `expect.life` と SGF スモーク。
//!
//! `life` は `analyze_target_life` の [`LifeStatus`](tsumego_core::solver::LifeStatus) を
//! `Debug` 表記（`Alive` / `Dead` / `Unsettled` / `Ko`）で突き合わせる。`"-"` は照合しない。

use std::path::{Path, PathBuf};
use std::time::Instant;

use tsumego_core::{analyze_target_life, validate_v1};
use tsumego_sgf::{load_problem, load_sgf_fixture_cases, parse_sgf_to_problem};

fn sgf_fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf")
}

fn fixture_path(rel: &str) -> PathBuf {
    sgf_fixture_root().join(rel)
}

#[test]
fn parse_minimal_sgf_to_problem() {
    const MINIMAL_SGF: &str = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;
    let p = parse_sgf_to_problem(MINIMAL_SGF, 400).unwrap();
    assert_eq!(p.board.size, 5);
    assert!(p
        .board
        .cell(tsumego_core::types::Point::new(2, 2))
        .unwrap()
        .is_some());
    assert_eq!(p.target.x, 2);
    assert_eq!(p.target.y, 2);
}

#[test]
fn validate_region_after_parse() {
    let sgf = r#"(;SZ[5]PL[W]AB[bb]AW[ab][ba]TR[bb]MA[ab])"#;
    let p = parse_sgf_to_problem(sgf, 400).unwrap();
    assert_eq!(p.board.size, 5);
    let r = validate_v1(p).unwrap();
    assert!(!r.region.points.is_empty());
}

#[test]
fn cases_manifest_validate_and_life() {
    let root = sgf_fixture_root();
    let cases = load_sgf_fixture_cases(&root).expect("load fixture cases");
    let n = cases.len();
    for (i, c) in cases.into_iter().enumerate() {
        let t0 = Instant::now();
        let p = load_problem(&fixture_path(&c.file), c.max_region_points);
        match p {
            Ok(problem) => {
                assert_eq!(
                    c.expected_load, "ok",
                    "case {} expected load={} but got ok",
                    c.slug, c.expected_load
                );
                if c.expected_validate == "-" {
                    eprintln!(
                        "[sgf_acceptance {}/{}] {} ok ({:.1?}) [validate/life skipped]",
                        i + 1,
                        n,
                        c.slug,
                        t0.elapsed()
                    );
                    continue;
                }
                let validate_result = validate_v1(problem.clone());
                match validate_result {
                    Ok(v) => {
                        assert_eq!(
                            c.expected_validate,
                            "ok",
                            "case {} expected validate={} but got ok (region points={})",
                            c.slug,
                            c.expected_validate,
                            v.region.points.len()
                        );
                        if c.expected_life != "-" {
                            let life_result = analyze_target_life(&problem);
                            match life_result {
                                Ok(analysis) => {
                                    let got = format!("{:?}", analysis.status);
                                    assert_eq!(
                                        c.expected_life, got,
                                        "case {} life mismatch (analyze_target_life)",
                                        c.slug
                                    );
                                }
                                Err(e) => panic!(
                                    "case {} analyze_target_life: {}",
                                    c.slug,
                                    e.stable_tag()
                                ),
                            }
                        }
                    }
                    Err(e) => {
                        let got = e.stable_tag();
                        assert_eq!(
                            c.expected_validate, got,
                            "case {} validate mismatch",
                            c.slug
                        );
                    }
                }
            }
            Err(e) => {
                let got = e.stable_tag();
                assert_eq!(c.expected_load, got, "case {} load mismatch", c.slug);
            }
        }
        eprintln!(
            "[sgf_acceptance {}/{}] {} ok ({:.1?})",
            i + 1,
            n,
            c.slug,
            t0.elapsed()
        );
    }
}
