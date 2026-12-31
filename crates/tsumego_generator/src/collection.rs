//! Publish only reviewed root positions. Keep expected answers separate for regression checks.
use super::{shape, Json};
use serde_json::json;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

pub fn parse_shape(sgf: &str, width: u8) -> Result<shape::Shape, Box<dyn std::error::Error>> {
    if !matches!(width, 4 | 5) {
        return Err("unexpected corner width".into());
    }
    let setup = tsumego_sgf::parse_setup(sgf)?;
    let mask = shape::points((1 << (4 * width)) - 1)
        .filter(|&p| setup.problem.board.cell(p).flatten().is_some())
        .map(shape::bit)
        .sum::<u32>();

    let shape = shape::Shape::from_mask(width, mask, setup.problem.to_play)
        .ok_or("invalid corner shape")?;
    if shape.joint_setup().to_sgf() != sgf {
        return Err("unexpected corner setup".into());
    }
    Ok(shape)
}

pub(super) fn check_run(run: &Json) -> Result<(), &'static str> {
    if run["spec_version"] != tsumego_core::solver::tsumego_spec::SPEC_VERSION {
        return Err("missing or incompatible rules version");
    }
    if run["screen_revision"] != super::checkpoint::SCREEN_REVISION {
        return Err("missing or incompatible screening revision");
    }
    if run["min_forced_decisions"] != super::selection::MIN_FORCED_DECISIONS {
        return Err("missing or incompatible forced decision threshold");
    }
    Ok(())
}

pub fn export(source: &Path, dest: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let run: Json = serde_json::from_str(&fs::read_to_string(source.join("run.json"))?)?;
    check_run(&run)?;
    if run["counts"]
        .get("unresolved")
        .is_some_and(|n| n.as_u64() != Some(0))
        || fs::metadata(source.join("unresolved.jsonl"))?.len() != 0
    {
        return Err("finish unresolved positions before exporting".into());
    }
    let width = match run.get("width") {
        None => 4,
        Some(n) if n.as_u64() == Some(4) => 4,
        Some(n) if n.as_u64() == Some(5) => 5,
        _ => return Err("unexpected corner width".into()),
    };
    // IDs must survive changes to ranking and additions to the collection.
    let mut puzzles = Vec::new();
    let mut expected = Vec::new();
    let mut seen = HashSet::new();
    let records = fs::read_to_string(source.join("puzzles.jsonl"))?;
    for line in records.lines() {
        let row: Json = serde_json::from_str(line)?;
        let sgf = row["sgf"].as_str().ok_or("missing SGF")?;
        let shape = parse_shape(sgf, width)?;
        let mask = shape.black;
        let turn = shape.turn.as_str();
        let id = if width == 4 {
            format!("corner4-{mask:04x}-{}-{turn}", shape.target.to_sgf())
        } else {
            format!("corner5x4-{mask:05x}-{}-{turn}", shape.target.to_sgf())
        };
        if !seen.insert(id.clone()) {
            return Err(format!("duplicate puzzle {id}").into());
        }
        let first = row["solution"][0].as_str().ok_or("missing first move")?;
        let value = row["value"].as_str().ok_or("missing value")?;
        puzzles.push(json!({"id":id, "sgf":sgf}).to_string());
        expected.push(json!({"id":id, "first":first, "value":value}).to_string());
    }
    if puzzles.is_empty() || run["counts"]["kept"].as_u64() != Some(puzzles.len() as u64) {
        return Err("empty or incomplete run".into());
    }
    fs::create_dir(dest)?;
    for (name, rows) in [("puzzles", puzzles), ("expected", expected)] {
        fs::write(
            dest.join(format!("{name}.json")),
            format!("[\n  {}\n]\n", rows.join(",\n  ")),
        )?;
    }
    fs::write(
        dest.join("run.json"),
        format!("{}\n", serde_json::to_string_pretty(&run)?),
    )?;
    Ok(())
}
