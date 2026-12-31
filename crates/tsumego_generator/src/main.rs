//! Exhaustive corner puzzle generator. See docs/GENERATION.md.
mod book;
mod checkpoint;
mod collection;
mod selection;
mod shape;

use clap::Parser;
use selection::{select, MIN_FORCED_DECISIONS};
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use tsumego_core::solver::tsumego_spec::MAX_WORK;
use tsumego_core::Point;

type Play = Option<Point>;
type Check<T> = Result<T, &'static str>;

#[derive(Parser)]
#[command(about = "Generate corner problems, with a white wall on a 9x9 board")]
struct Args {
    /// Fresh output directory.
    output: PathBuf,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=8))]
    min_stones: u32,
    #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..=8))]
    max_stones: u32,
    /// Work per opening screen and per retained forced-line search.
    #[arg(long, default_value_t = 20_000, value_parser = clap::value_parser!(u64).range(1..=MAX_WORK))]
    budget: u64,
    /// Work for same-point replies, then per continuation, wall or single-chain opening check.
    #[arg(long, default_value_t = 500_000, value_parser = clap::value_parser!(u64).range(1..=MAX_WORK))]
    verify_budget: u64,
    /// Concurrent solver jobs.
    #[arg(long, default_value = "3")]
    workers: std::num::NonZeroUsize,
}

#[derive(Parser)]
enum Command {
    /// Enumerate and solve the 4x4 corner.
    Corner4(Args),
    /// Enumerate a five-column by four-row corner in a deterministic mixed order.
    #[command(name = "corner5x4")]
    Corner5x4 {
        #[command(flatten)]
        args: Args,
        /// Reuse finished screens. Give each invocation a fresh output directory.
        #[arg(long)]
        checkpoint: Option<PathBuf>,
        /// First shape index. Each shape is tested with both players to move.
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Limit the number of shapes in a pilot run.
        #[arg(long)]
        limit: Option<std::num::NonZeroUsize>,
    },
    /// Reapply current selection rules only to the existing puzzles in a collection.
    Rescreen {
        source: PathBuf,
        #[command(flatten)]
        args: Args,
    },
    /// Export a completed corner run to a fresh collection directory.
    Export {
        source: PathBuf,
        destination: PathBuf,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut subset = None;
    let (args, width, offset, limit, checkpoint) = match Command::parse() {
        Command::Corner4(args) => (args, 4, 0, None, None),
        Command::Corner5x4 {
            args,
            offset,
            limit,
            checkpoint,
        } => (args, 5, offset, limit, checkpoint),
        Command::Rescreen { source, args } => {
            if (args.min_stones, args.max_stones) != (1, 8) {
                return Err("stone filters only apply to enumeration".into());
            }
            let run: Json = serde_json::from_slice(&fs::read(source.join("run.json"))?)?;
            let width = run
                .get("width")
                .map_or(Some(4), Json::as_u64)
                .ok_or("invalid width")?;
            let rows: Vec<Json> = serde_json::from_slice(&fs::read(source.join("puzzles.json"))?)?;
            if rows.is_empty() {
                return Err("empty collection".into());
            }
            let width: u8 = width.try_into()?;
            let mut cases = Vec::with_capacity(rows.len());
            for row in rows {
                let sgf = row["sgf"].as_str().ok_or("missing SGF")?;
                cases.push(collection::parse_shape(sgf, width)?);
            }
            subset = Some(cases);
            (args, width, 0, None, None)
        }
        Command::Export {
            source,
            destination,
        } => return collection::export(&source, &destination),
    };
    if args.min_stones > args.max_stones {
        return Err("min-stones exceeds max-stones".into());
    }

    let rescreen = subset.is_some();
    let mut all =
        subset.unwrap_or_else(|| shape::enumerate(width, args.min_stones, args.max_stones));
    let total = all.len() / 2;
    let cases = if rescreen {
        &all[..]
    } else {
        if width == 5 {
            // Multiplication by an odd number permutes u32 masks, keeping
            // Black and White together without favoring the low columns.
            all.sort_by_key(|s| s.black.wrapping_mul(0x9e3779b9));
        }
        if offset >= total {
            return Err("offset outside shape range".into());
        }
        let end = limit.map_or(total, |n| offset.saturating_add(n.get()).min(total));
        &all[offset * 2..end * 2]
    };
    if let Some(parent) = args.output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(&args.output)?;
    if let Some(path) = &checkpoint {
        fs::create_dir_all(path)?;
    }
    let mut counts = BTreeMap::new();
    let mut pool = vec![];
    let file = |name: &str| File::create(args.output.join(name)).map(BufWriter::new);
    let mut errors = file("unresolved.jsonl")?;
    let batch_size = if checkpoint.is_some() {
        128
    } else {
        cases.len()
    };
    for (i, chunk) in cases.chunks(batch_size).enumerate() {
        let start = offset + i * batch_size / 2;
        let cache = checkpoint.as_ref().map(|p| {
            p.join(format!(
                "corner5x4-v4-{}-{}-{start}.json",
                args.min_stones, args.max_stones
            ))
        });
        for (shape, result) in chunk
            .iter()
            .zip(checkpoint::batch(&args, chunk, cache.as_deref())?)
        {
            use checkpoint::Screen;
            let label = match result {
                Screen::Candidate(p) => {
                    pool.push(*p);
                    continue;
                }
                Screen::Rejected(label) => label,
                Screen::Pending(reason) => {
                    writeln!(
                        errors,
                        "{}",
                        json!({"sgf":shape.joint_setup().to_sgf(),"reason":reason})
                    )?;
                    "unresolved".into()
                }
            };
            *counts.entry(label).or_default() += 1;
        }
        if cache.is_some() {
            eprintln!(
                "Screened {} / {} ({} candidates)",
                i * batch_size + chunk.len(),
                cases.len(),
                pool.len()
            );
        }
    }
    let selected = select(pool, &mut counts);
    fs::create_dir(args.output.join("sgf"))?;
    let mut out = file("puzzles.jsonl")?;
    let mut records = vec![];
    for p in selected {
        let data = match book::record(&p, args.verify_budget) {
            Ok(data) => data,
            Err(reason) => {
                writeln!(
                    errors,
                    "{}",
                    json!({"sgf":p.shape.joint_setup().to_sgf(),"reason":reason})
                )?;
                *counts.entry("unresolved".into()).or_default() += 1;
                continue;
            }
        };
        fs::write(
            args.output
                .join(format!("sgf/{:03}.sgf", records.len() + 1)),
            data["sgf"].as_str().unwrap(),
        )?;
        writeln!(out, "{data}")?;
        records.push(data);
    }
    counts.insert("kept".into(), records.len());
    errors.flush()?;
    out.flush()?;
    fs::write(args.output.join("index.html"), book::html(&records, width))?;
    let mut run = json!({
        "spec_version": tsumego_core::solver::tsumego_spec::SPEC_VERSION,
        "screen_revision": checkpoint::SCREEN_REVISION,
        "shapes": cases.len()/2, "positions": cases.len(), "counts": counts,
        "min_stones": args.min_stones, "max_stones": args.max_stones,
        "budget": args.budget, "verify_budget": args.verify_budget,
        "min_forced_decisions": MIN_FORCED_DECISIONS,
        "require_same_joint_opening": true, "all_initial_chains": true
    });
    if rescreen {
        run["scope"] = json!("existing_puzzles");
        run["width"] = json!(width);
        for field in ["shapes", "min_stones", "max_stones"] {
            run.as_object_mut().unwrap().remove(field);
        }
    } else if width == 5 {
        run["width"] = json!(width);
        run["offset"] = json!(offset);
        run["total_shapes"] = json!(total);
    }
    fs::write(
        args.output.join("run.json"),
        serde_json::to_string_pretty(&run)?,
    )?;
    println!("{run}");
    Ok(())
}

#[cfg(test)]
mod tests;
