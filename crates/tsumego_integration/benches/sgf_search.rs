use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::{Parser, ValueEnum};
use tsumego_core::solver::game_model::{
    Move, PassConsumption, Resources, SearchLine, SearchReport, SearchStats, Side, SolveError,
    TraceEnd, Value,
};
use tsumego_core::solver::local_game::LocalGame;
use tsumego_core::solver::move_ranker::{MoveRanker, DEFAULT_CNN_MIN_CANDIDATES};
use tsumego_core::{Color, Point, Problem};
use tsumego_integration::ko_scenarios::{load_case_problem, load_scenarios};
use tsumego_sgf::{
    load_problem_with_move_points, load_sgf_fixture_cases, problem_with_move_points_to_sgf,
};

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    Value,
    Trace,
}

#[derive(Parser)]
struct Options {
    // Cargo appends this flag when running a benchmark target.
    #[arg(long = "bench", hide = true)]
    _cargo_bench: bool,
    /// Move budget for each solve.
    #[arg(long, default_value_t = 1_000_000)]
    budget: usize,
    /// Timed runs per case and mode, following one warm-up run.
    #[arg(long, default_value = "5")]
    runs: NonZeroUsize,
    /// Which output to measure. The default measures both.
    #[arg(long)]
    mode: Option<Mode>,
    /// Measure one or more SGF files (paths relative to the repository root). May be repeated.
    #[arg(long, value_name = "PATH", num_args = 1..)]
    sgf: Vec<PathBuf>,
    /// Append all fixtures/benchmarks/*.sgf to the normal fixture suite, sorted by path.
    #[arg(long, conflicts_with = "sgf")]
    include_benchmarks: bool,
    /// Include visited and cached board counts, raw ko value, SGF trace and normalized input.
    /// Counts boards during warm-up. Timed runs use the ordinary solver.
    #[arg(long)]
    compare_data: bool,
    /// Use a local CNN model to order continuing moves.
    #[arg(long, value_name = "FILE")]
    model: Option<PathBuf>,
    /// Minimum continuing candidates before calling the CNN.
    #[arg(long, requires = "model", default_value_t = DEFAULT_CNN_MIN_CANDIDATES,
          value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(2..))]
    cnn_min_candidates: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    let ranker = options
        .model
        .as_ref()
        .map(|path| -> Result<_, Box<dyn std::error::Error>> {
            Ok(MoveRanker::from_bytes(&fs::read(path)?)?)
        })
        .transpose()?;
    let ranker = ranker.as_ref();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let header = "fixture\tturn\ttarget\tmode\tlimit\truns\tresult\tevaluations\tnormal\tpass_adjudication\trebased_cache_hits\tmedian_ms";
    if options.compare_data {
        println!("{header}\tvisited_boards\tko_pass_delta\tko_threat_delta\tko_pass_order\tko_threat_order\tsgf_path\ttrace_end\tfirst_seen_at\tinfinite_passes\tinput_sgf\tcached_boards\tcached_nonterminal_boards");
    } else {
        println!("{header}");
    }
    if !options.sgf.is_empty() {
        for path in &options.sgf {
            measure_sgf(&root, path, &options, ranker)?;
        }
        return Ok(());
    }

    let fixture_root = root.join("fixtures/sgf");
    for case in load_sgf_fixture_cases(&fixture_root)? {
        if case.expected_load != "ok" || case.expected_validate != "ok" {
            continue;
        }
        let (base, points) = load_case_problem(&fixture_root, &case)?;
        let Some(mut points) = points else { continue };
        points.sort_by_key(|point| point.to_sgf());
        measure(&case.slug, &base, &points, &options, ranker)?;

        let mut seen = HashSet::from([(base.to_play, base.target)]);
        for (name, scenario) in load_scenarios(&fixture_root, &case.slug)? {
            if !scenario.is_root() {
                continue;
            }
            let label = format!("{}--{name}", case.slug);
            let problem = scenario
                .problem(&base)
                .map_err(|error| format!("{label}: {error}"))?;
            if seen.insert((problem.to_play, problem.target)) {
                measure(&label, &problem, &points, &options, ranker)?;
            }
        }
    }
    if options.include_benchmarks {
        let directory = Path::new("fixtures/benchmarks");
        let mut files = Vec::new();
        for entry in fs::read_dir(root.join(directory))? {
            let path = directory.join(entry?.file_name());
            if path.extension().is_some_and(|ext| ext == "sgf") && root.join(&path).is_file() {
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            measure_sgf(&root, &path, &options, ranker)?;
        }
    }
    Ok(())
}

fn measure_sgf(
    root: &Path,
    path: &Path,
    options: &Options,
    ranker: Option<&MoveRanker>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (problem, points) = load_problem_with_move_points(&root.join(path), 361)?;
    let mut points = points.ok_or_else(|| format!("{}: XQ is required", path.display()))?;
    points.sort_by_key(|point| point.to_sgf());
    measure(
        &path.display().to_string(),
        &problem,
        &points,
        options,
        ranker,
    )
}

fn measure(
    fixture: &str,
    problem: &Problem,
    points: &[Point],
    options: &Options,
    ranker: Option<&MoveRanker>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut game =
        LocalGame::new(problem, points).map_err(|error| format!("{fixture}: {error}"))?;
    if let Some(ranker) = ranker {
        game = game
            .with_move_ranker(ranker)
            .with_cnn_min_candidates(options.cnn_min_candidates);
    }
    let fixture = if options.compare_data && fixture.contains(['\t', '\r', '\n', '"']) {
        Cow::Owned(format!("\"{}\"", fixture.replace('"', "\"\"")))
    } else {
        Cow::Borrowed(fixture)
    };
    let modes = options.mode.as_slice();
    let modes = if modes.is_empty() {
        &[Mode::Value, Mode::Trace]
    } else {
        modes
    };
    let mut value_only = None;
    for &mode in modes {
        let (warmup, board_counts) = if options.compare_data {
            let trace = matches!(mode, Mode::Trace);
            let (report, count) =
                game.solve_counting_board_states(Resources::default(), options.budget, trace);
            (Sample::from_report(report, trace)?, Some(count))
        } else {
            (solve(&game, mode, options.budget, false)?, None)
        };
        match mode {
            Mode::Value => value_only = warmup.value().cloned(),
            Mode::Trace => {
                if let (Some(expected), Some(actual)) = (&value_only, warmup.value()) {
                    // Value compares the pass streams even when their ω spans are encoded differently.
                    assert_eq!(expected, actual, "{fixture}: value and trace disagree");
                }
            }
        }
        let ko_fields = options.compare_data.then(|| warmup.ko_fields());
        let mut samples = Vec::with_capacity(options.runs.get());
        for _ in 0..options.runs.get() {
            let start = Instant::now();
            let actual = solve(&game, mode, options.budget, options.compare_data)?;
            samples.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(actual, warmup, "{fixture}: inconsistent solve");
            if let Some(expected) = &ko_fields {
                // Equal pass streams may have different recorded finite and infinite spans.
                assert_eq!(
                    &actual.ko_fields(),
                    expected,
                    "{fixture}: inconsistent raw ko value"
                );
            }
        }
        samples.sort_by(f64::total_cmp);
        let middle = samples.len() / 2;
        let median_ms = if samples.len() % 2 == 0 {
            (samples[middle - 1] + samples[middle]) / 2.0
        } else {
            samples[middle]
        };
        let stats = warmup.stats;
        let extra = match (board_counts, ko_fields) {
            (Some(counts), Some(ko_fields)) => {
                let trace_fields = warmup.trace_fields(problem.to_play, points);
                let sgf = problem_with_move_points_to_sgf(problem, Some(points));
                format!(
                    "\t{}\t{}\t{}\t{sgf}\t{}\t{}",
                    counts.visited,
                    ko_fields.join("\t"),
                    trace_fields.join("\t"),
                    counts.cached,
                    counts.cached_nonterminal
                )
            }
            _ => String::new(),
        };
        println!(
            "{fixture}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{median_ms:.3}{extra}",
            problem.to_play.as_str(),
            problem.target.to_sgf(),
            match mode {
                Mode::Value => "value",
                Mode::Trace => "trace",
            },
            options.budget,
            options.runs,
            warmup.value().map_or("Unknown", Value::status_name),
            stats.total_moves(),
            stats.normal_moves,
            stats.pass_adjudication_moves,
            stats.rebased_cache_hits,
        );
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Value(Value),
    Trace(SearchLine),
}

#[derive(Debug, PartialEq, Eq)]
struct Sample {
    answer: Option<Answer>,
    stats: SearchStats,
}

impl Sample {
    fn new(result: Result<Answer, SolveError>, stats: SearchStats) -> Result<Self, SolveError> {
        let answer = match result {
            Ok(answer) => Some(answer),
            Err(SolveError::BudgetExceeded) => None,
            Err(error) => return Err(error),
        };
        Ok(Self { answer, stats })
    }

    fn from_report(report: SearchReport, keep_trace: bool) -> Result<Self, SolveError> {
        Self::new(
            report.result.map(|line| {
                if keep_trace {
                    Answer::Trace(line)
                } else {
                    Answer::Value(line.value)
                }
            }),
            report.stats,
        )
    }

    fn value(&self) -> Option<&Value> {
        self.answer.as_ref().map(|answer| match answer {
            Answer::Value(value) => value,
            Answer::Trace(line) => &line.value,
        })
    }

    fn ko_fields(&self) -> [String; 4] {
        let Some(Value::Ko {
            entry_resources,
            tie_break,
        }) = self.value()
        else {
            return Default::default();
        };
        let side = |side| match side {
            Side::Attack => "attack",
            Side::Defense => "defense",
        };
        let passes = tie_break
            .passes
            .iter()
            .map(|pass| match *pass {
                PassConsumption::Once(s) => side(s).to_string(),
                PassConsumption::Infinite(s) => format!("omega({})", side(s)),
            })
            .collect::<Vec<_>>()
            .join(",");
        let threats = tie_break
            .ko_threats
            .iter()
            .copied()
            .map(side)
            .collect::<Vec<_>>()
            .join(",");
        [
            entry_resources.passes.to_string(),
            entry_resources.ko_threats.to_string(),
            passes,
            threats,
        ]
    }

    fn trace_fields(&self, mut color: Color, points: &[Point]) -> [String; 4] {
        let Some(Answer::Trace(line)) = &self.answer else {
            return Default::default();
        };
        let mut sgf_path = String::new();
        for played in &line.moves {
            let coordinate = match played {
                Move::Pass => String::new(),
                Move::Play(index) => points[*index].to_sgf(),
            };
            write!(sgf_path, ";{}[{coordinate}]", color.as_str()).unwrap();
            color = color.opponent();
        }
        let (end, first_seen) = match line.end {
            TraceEnd::Board => ("board", String::new()),
            TraceEnd::PassAdjudication => ("passes", String::new()),
            TraceEnd::Repetition { first_seen_at } => ("repetition", first_seen_at.to_string()),
        };
        let intervals = line
            .infinite_passes
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",");
        [sgf_path, end.to_owned(), first_seen, intervals]
    }
}

fn solve(
    game: &LocalGame<'_>,
    mode: Mode,
    budget: usize,
    keep_trace: bool,
) -> Result<Sample, SolveError> {
    let resources = Resources::default();
    match mode {
        Mode::Value => {
            let (result, stats) = game.solve_with_stats(resources, budget);
            Sample::new(result.map(Answer::Value), stats)
        }
        Mode::Trace => Sample::from_report(game.solve_with_report(resources, budget), keep_trace),
    }
}
