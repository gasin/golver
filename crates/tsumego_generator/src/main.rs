//! Exhaustive corner puzzle generator. See docs/GENERATION.md.
mod book;
mod collection;
mod shape;

use clap::Parser;
use serde_json::{json, Value as Json};
use shape::Shape;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tsumego_core::solver::tsumego_spec::{ForcedLine, Game, OutputMode, Solution, Value, MAX_WORK};
use tsumego_core::Point;

type Play = Option<Point>;
type Check<T> = Result<T, &'static str>;

#[derive(Parser)]
#[command(about = "Generate problems in a 4x4 corner, with a white wall on a 9x9 board")]
struct Args {
    /// Fresh output directory.
    output: PathBuf,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=8))]
    min_stones: u32,
    #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..=8))]
    max_stones: u32,
    /// Work per starting position for the forced-line screen.
    #[arg(long, default_value_t = 20_000, value_parser = clap::value_parser!(u64).range(1..=MAX_WORK))]
    budget: u64,
    /// Work for refutations, then per continuation or wall check.
    #[arg(long, default_value_t = 500_000, value_parser = clap::value_parser!(u64).range(1..=MAX_WORK))]
    verify_budget: u64,
    /// Concurrent solver jobs.
    #[arg(long, default_value = "3")]
    workers: std::num::NonZeroUsize,
}

struct Puzzle {
    shape: Shape,
    key: [u16; 4],
    line: ForcedLine,
    mistakes: Vec<Point>,
    solution: Vec<Play>,
}

fn coord(m: Play) -> String {
    m.map_or_else(|| "pass".into(), Point::to_sgf)
}

fn solve(game: &Game, moves: &[Play], mode: OutputMode, budget: u64) -> Check<Solution> {
    let state = game.continue_after(moves, budget, Some(mode))?;
    let solution = state
        .report
        .and_then(|r| r.solution)
        .ok_or("incomplete continuation")?;
    if mode == OutputMode::InitialValues && !solution.initial_complete {
        return Err("incomplete initial values");
    }
    Ok(solution)
}

// Follow every value-preserving branch, including ties, with the original history.
fn short_finish(game: &Game, path: &mut Vec<Play>, value: Value, budget: u64) -> Check<bool> {
    if path.len() == 3 {
        return Ok(game
            .continue_after(path, budget, None)?
            .legal_moves
            .is_empty());
    }
    let s = solve(game, path, OutputMode::InitialValues, budget)?;
    if s.value != value {
        return Err("continuation value changed");
    }
    if s.initial.is_empty() {
        return Ok(true);
    }
    if !s.initial.iter().any(|&(_, v)| v == value) {
        return Err("missing optimal move");
    }
    for (m, v) in s.initial {
        if v != value {
            continue;
        }
        path.push(m);
        let found = short_finish(game, path, value, budget)?;
        path.pop();
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

// At least one wrong placement needs a punishment away from the answer.
// Even a suboptimal reply counts if it worsens the original result.
fn different_replies(line: &ForcedLine, answer: Point) -> Vec<Point> {
    line.refutations
        .iter()
        .filter(|r| {
            !r.replies.is_empty()
                && !r.replies.iter().any(|&(m, v)| {
                    m == Some(answer) && v.cmp(&line.value) == r.value.cmp(&line.value)
                })
        })
        .map(|r| r.mistake)
        .collect()
}

fn replaceable(shape: Shape, answer: Point, value: Value, budget: u64) -> Check<bool> {
    let mut pending = Ok(false);
    for edited in shape.replacements() {
        let game = edited.setup().game()?;
        match solve(&game, &[], OutputMode::InitialValues, budget) {
            Ok(s) => {
                if s.value == value
                    && s.initial
                        .iter()
                        .filter(|(_, v)| *v == value)
                        .map(|&(m, _)| m)
                        .eq([Some(answer)])
                {
                    return Ok(true);
                }
            }
            Err(e) => pending = Err(e),
        }
    }
    pending
}

enum Decision {
    Reject(&'static str),
    Keep(Box<Puzzle>),
}

fn assess(shape: Shape, args: &Args) -> Check<Decision> {
    let game = shape.setup().game()?;
    let first = game.forced_line(args.budget)?.ok_or("screen budget")?;
    let Some(answer) = first.steps.first().and_then(|s| s.play) else {
        return Ok(Decision::Reject("no_unique_placement"));
    };
    let budget = args.verify_budget;
    let line = game
        .score_puzzle(budget, true)?
        .ok_or("refutation budget")?;
    if line.value != first.value || line.steps.first().and_then(|s| s.play) != Some(answer) {
        return Err("opening changed on verification");
    }
    let mistakes = different_replies(&line, answer);
    if mistakes.is_empty() {
        return Ok(Decision::Reject("obvious"));
    }
    if short_finish(&game, &mut vec![Some(answer)], line.value, budget)? {
        return Ok(Decision::Reject("short"));
    }
    if replaceable(shape, answer, line.value, budget)? {
        return Ok(Decision::Reject("replaceable"));
    }
    let key = shape.after_first(&game.continue_after(&[Some(answer)], budget, None)?.board);
    let mut solution: Vec<_> = line.steps.iter().map(|s| s.play).collect();
    if !line.stop_moves.is_empty() {
        let rest = solve(&game, &solution, OutputMode::ValueLine, budget)?;
        if rest.value != line.value {
            return Err("tail value changed");
        }
        solution.extend(
            rest.line
                .ok_or("incomplete tail")?
                .steps
                .iter()
                .map(|s| s.point),
        );
    }
    Ok(Decision::Keep(Box::new(Puzzle {
        shape,
        key,
        line,
        mistakes,
        solution,
    })))
}

fn contains(long: &Puzzle, short: &Puzzle) -> bool {
    if long.line.value != short.line.value {
        return false;
    }
    long.solution
        .windows(short.solution.len())
        .enumerate()
        .any(|(k, w)| {
            (long.shape.turn == short.shape.turn) == (k % 2 == 0)
                && (w == short.solution
                    || w.iter()
                        .map(|m| m.map(|p| Point::new(p.y, p.x)))
                        .eq(short.solution.iter().copied()))
        })
}

fn select(mut pool: Vec<Puzzle>, counts: &mut BTreeMap<&'static str, usize>) -> Vec<Puzzle> {
    pool.sort_by_key(|p| {
        (
            Reverse(p.solution.len()),
            Reverse(p.line.score),
            p.shape.black.count_ones(),
            p.shape.black,
            p.shape.turn.as_str(),
        )
    });
    let mut openings = Vec::new();
    let mut kept = Vec::new();
    for p in pool {
        let opening = (p.shape.turn, p.key, p.line.value);
        if openings.contains(&opening) {
            *counts.entry("converging").or_default() += 1;
            continue;
        }
        openings.push(opening);
        if kept.iter().any(|q| contains(q, &p)) {
            *counts.entry("included").or_default() += 1;
            continue;
        }
        kept.push(p);
    }
    kept
}

fn run(args: &Args, cases: &[Shape]) -> Vec<(Shape, Check<Decision>)> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..args.workers.get().min(cases.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut rows = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&shape) = cases.get(i) else { break };
                        if i % 2000 == 0 {
                            eprintln!("Starting {} / {}", i + 1, cases.len())
                        }
                        rows.push((i, shape, assess(shape, args)));
                    }
                    rows
                })
            })
            .collect();
        let mut rows: Vec<_> = threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();
        rows.sort_by_key(|r| r.0);
        rows.into_iter().map(|(_, s, d)| (s, d)).collect()
    })
}

#[derive(Parser)]
enum Command {
    /// Enumerate and solve the 4x4 corner.
    Corner4(Args),
    /// Export a completed corner4 run to a fresh collection directory.
    Export {
        source: PathBuf,
        destination: PathBuf,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = match Command::parse() {
        Command::Corner4(args) => args,
        Command::Export {
            source,
            destination,
        } => return collection::export(&source, &destination),
    };
    if args.min_stones > args.max_stones {
        return Err("min-stones exceeds max-stones".into());
    }
    if let Some(parent) = args.output.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(&args.output)?;
    let cases = shape::enumerate(args.min_stones, args.max_stones);
    let mut counts = BTreeMap::new();
    let mut pool = vec![];
    let file = |name: &str| File::create(args.output.join(name)).map(BufWriter::new);
    let mut errors = file("unresolved.jsonl")?;
    for (shape, result) in run(&args, &cases) {
        let label = match result {
            Ok(Decision::Keep(p)) => {
                pool.push(*p);
                continue;
            }
            Ok(Decision::Reject(label)) => label,
            Err(reason) => {
                writeln!(
                    errors,
                    "{}",
                    json!({"sgf":shape.setup().to_sgf(),"reason":reason})
                )?;
                "unresolved"
            }
        };
        *counts.entry(label).or_default() += 1;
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
                    json!({"sgf":p.shape.setup().to_sgf(),"reason":reason})
                )?;
                *counts.entry("unresolved").or_default() += 1;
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
    counts.insert("kept", records.len());
    errors.flush()?;
    out.flush()?;
    fs::write(args.output.join("index.html"), book::html(&records))?;
    let run = json!({
        "shapes": cases.len()/2, "positions": cases.len(), "counts": counts,
        "min_stones": args.min_stones, "max_stones": args.max_stones,
        "budget": args.budget, "verify_budget": args.verify_budget
    });
    fs::write(
        args.output.join("run.json"),
        serde_json::to_string_pretty(&run)?,
    )?;
    println!("{run}");
    Ok(())
}

#[cfg(test)]
mod tests;
