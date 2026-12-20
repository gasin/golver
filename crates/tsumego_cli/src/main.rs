//! Validate and solve SGF positions with explicit playing areas.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Instant,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use clap::Parser;
use tsumego_core::solver::tsumego_spec::{
    self, MoveRanker, OutputMode, DEFAULT_CNN_MIN_CANDIDATES,
};
use tsumego_sgf::load_setup;

const LOCAL_ORDER_MODEL: &str = "gotools-default-order.cnn";

fn model_error(path: &Path, error: impl std::fmt::Display) -> ! {
    eprintln!("ModelError: {}: {error}", path.display());
    std::process::exit(1);
}

fn peak_rss_kib() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let field = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    field.split_whitespace().next()?.parse().ok()
}

#[derive(Parser)]
#[command(name = "tsumego_cli")]
#[command(about = "Tsumego SGF: validate or solve with tsumego-spec")]
#[command(subcommand_required = true)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Parser)]
struct SgfArgs {
    /// Root position with player (PL), target stones (TR) and playing area (XQ).
    #[arg(long, value_name = "FILE")]
    sgf: PathBuf,
}

#[derive(Parser)]
enum Cmd {
    /// Longest run of unique optimal decisions by the starting player.
    ForcedLine {
        #[command(flatten)]
        args: SgfArgs,
        #[arg(long, default_value_t = 1_000_000)]
        budget: u64,
        /// Also score unique punishments of incorrect first board plays.
        #[arg(long)]
        refutations: bool,
    },
    /// Validate an SGF position and its required XQ playing area.
    Validate {
        #[command(flatten)]
        args: SgfArgs,
    },
    /// Solve an SGF with an explicit XQ playing area. Search expands positions on demand by default.
    Solve {
        #[command(flatten)]
        args: SgfArgs,
        /// Select a current-spec CNN weight file explicitly.
        #[arg(long, help_heading = "Move ordering", value_name = "FILE")]
        model: Option<PathBuf>,
        /// Use the bundled CNN in place of the worktree's default model.
        #[arg(long, help_heading = "Move ordering", conflicts_with_all = ["model", "no_cnn"])]
        bundled_cnn: bool,
        /// Use the supplied model's order without heuristic correction of ordinary moves.
        #[arg(long, help_heading = "Experimental move ordering", requires = "model", conflicts_with_all = ["finite_proof", "shared_proof"])]
        cnn_raw_order: bool,
        /// Adjust ordinary move order by the target's eye potential.
        #[arg(long, help_heading = "Experimental move ordering", conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        eye_order: bool,
        /// Prefer legal moves that were best on a similar board in this search.
        #[arg(long, help_heading = "Experimental move ordering", conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        similar_order: bool,
        /// Disable similar-board hints in the CNN initial-move search.
        #[arg(
            long,
            help_heading = "Experimental move ordering",
            conflicts_with = "similar_order"
        )]
        no_similar_order: bool,
        /// Prefer points where an extra opposing move would reach a board terminal.
        #[arg(long, help_heading = "Experimental move ordering", conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        threat_order: bool,
        /// Disable CNN move ordering.
        #[arg(long, help_heading = "Move ordering", conflicts_with_all = ["model", "cnn_min_candidates"])]
        no_cnn: bool,
        /// Minimum continuing candidates before calling the CNN (default: 4).
        #[arg(long, help_heading = "Move ordering",
              value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(2..))]
        cnn_min_candidates: Option<usize>,
        /// Write up to 512 training comparisons. With --finite-proof, compare measured proof costs.
        #[arg(long, help_heading = "Training data", value_name = "FILE")]
        collect_cnn: Option<PathBuf>,
        /// Collect whole-board comparisons for an experimental ordering model.
        #[arg(long, help_heading = "Training data", value_name = "FILE", conflicts_with_all = ["collect_cnn", "finite_proof",
              "shared_proof", "breadth_first"])]
        collect_board_order: Option<PathBuf>,
        /// Record exact results and minimum proof-tree sizes for individual moves.
        #[arg(long, help_heading = "Training data", value_name = "FILE", conflicts_with_all = ["collect_cnn", "collect_board_order",
              "finite_proof", "shared_proof", "breadth_first"])]
        collect_move_targets: Option<PathBuf>,
        /// Record each labeled move's exact value and its before/after board.
        #[arg(long, help_heading = "Training data", value_name = "FILE", conflicts_with_all = ["collect_cnn", "collect_board_order",
              "collect_move_targets", "finite_proof", "shared_proof", "breadth_first"])]
        collect_move_values: Option<PathBuf>,
        /// Experimentally look for a finite board win. May return Unknown for any other result.
        #[arg(long, help_heading = "Experimental search")]
        finite_proof: bool,
        /// Interleave finite proofs and the exact solver on one board graph (experimental).
        #[arg(long, help_heading = "Experimental search", conflicts_with_all = ["finite_proof", "collect_cnn"])]
        shared_proof: bool,
        /// Expand the board graph first, including when requesting only the value.
        #[arg(long, help_heading = "Experimental search", conflicts_with_all = ["finite_proof", "shared_proof", "collect_cnn"])]
        breadth_first: bool,
        /// Print the work counters, exact value and solve time to stderr.
        #[arg(long)]
        stats: bool,
        /// Maximum move evaluations for the XQ solver.
        #[arg(long)]
        move_budget: Option<usize>,
        /// Print the exact value and one value-preserving line without optimizing its length.
        #[arg(long, conflicts_with_all = ["breadth_first", "finite_proof",
              "shared_proof", "collect_cnn", "collect_board_order", "collect_move_targets",
              "collect_move_values"])]
        show_value_line: bool,
        /// Print the exact value of each legal first move without building a line.
        #[arg(long, conflicts_with_all = ["show_value_line", "breadth_first",
              "finite_proof", "shared_proof", "collect_cnn", "collect_board_order",
              "collect_move_targets", "collect_move_values"])]
        show_initial_values: bool,
    },
}

fn print_spec(report: tsumego_spec::Report, output: OutputMode) {
    let Some(solution) = report.solution else {
        println!("Unknown");
        return;
    };
    if output == OutputMode::Value {
        println!("{}", solution.value.status_name());
        return;
    }
    let name = |point: Option<tsumego_core::Point>| {
        point.map_or_else(|| "pass".to_owned(), |p| p.to_sgf())
    };
    println!("value={}", solution.value);
    for (movement, value) in solution.initial {
        println!("move {} {value}", name(movement));
    }
    if output == OutputMode::InitialValues {
        if !solution.initial_complete {
            println!("initial=Unknown");
        }
        return;
    }
    if let Some(line) = solution.line {
        let moves = line.steps.iter().map(|step| {
            format!(
                "{}{}",
                name(step.point),
                if step.paid_ko { "*" } else { "" }
            )
        });
        println!("pv=[{}]", moves.collect::<Vec<_>>().join(" "));
        if !line.deactivations.is_empty() {
            println!("deactivations={:?}", line.deactivations);
        }
        println!("end={:?}", line.end);
    } else {
        println!("pv=Unknown");
    }
}

fn load_game(path: &Path) -> tsumego_spec::Game {
    let setup = load_setup(path).unwrap_or_else(|error| {
        eprintln!("LoadProblemError: {error}");
        std::process::exit(1);
    });
    setup.game().unwrap_or_else(|error| {
        eprintln!("ValidationError: {error}");
        std::process::exit(1);
    })
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::ForcedLine {
            args,
            budget,
            refutations,
        } => {
            let run = || -> Result<(), String> {
                let game = load_game(&args.sgf);
                let Some(line) = game.score_puzzle(budget, refutations)? else {
                    println!("Unknown");
                    return Ok(());
                };
                let coord = |m: Option<tsumego_core::Point>| {
                    m.map_or_else(|| "pass".to_owned(), |p| p.to_sgf())
                };
                println!(
                    "value={} score={} work={}",
                    line.value, line.score, line.work
                );
                let print_path =
                    |steps: Vec<tsumego_spec::ForcedStep>,
                     stop: Vec<Option<tsumego_core::Point>>| {
                        for step in steps {
                            let choices = step
                                .alternatives
                                .into_iter()
                                .map(|(m, n)| format!("{}={n}", coord(m)))
                                .collect::<Vec<_>>()
                                .join(" ");
                            println!("play {} {} {choices}", coord(step.play), step.legal);
                        }
                        if stop.is_empty() {
                            println!("terminal");
                        } else {
                            let moves = stop.into_iter().map(coord).collect::<Vec<_>>();
                            println!("choice {}", moves.join(" "));
                        }
                    };
                print_path(line.steps, line.stop_moves);
                for r in line.refutations {
                    let replies = r
                        .replies
                        .into_iter()
                        .map(|(m, v)| format!("{}={v}", coord(m)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    println!(
                        "mistake {} value={} score={} {replies}",
                        r.mistake.to_sgf(),
                        r.value,
                        r.score
                    );
                    print_path(r.steps, r.stop_moves);
                }
                Ok(())
            };
            if let Err(e) = run() {
                eprintln!("ForcedLineError: {e}");
                std::process::exit(1);
            }
        }
        Cmd::Validate { args } => {
            load_game(&args.sgf);
            println!("Ok");
        }
        Cmd::Solve {
            args,
            model,
            bundled_cnn,
            cnn_raw_order,
            eye_order,
            similar_order,
            no_similar_order,
            threat_order,
            no_cnn,
            cnn_min_candidates,
            collect_cnn,
            collect_board_order,
            collect_move_targets,
            collect_move_values,
            finite_proof,
            shared_proof,
            breadth_first,
            stats,
            move_budget,
            show_value_line,
            show_initial_values,
        } => {
            let game = load_game(&args.sgf);
            let model_path = model.as_deref().or_else(|| {
                if bundled_cnn
                    || no_cnn
                    || show_initial_values
                    || finite_proof
                    || shared_proof
                    || collect_cnn.is_some()
                    || collect_board_order.is_some()
                    || collect_move_targets.is_some()
                    || collect_move_values.is_some()
                {
                    return None;
                }
                let local = Path::new(LOCAL_ORDER_MODEL);
                match fs::symlink_metadata(local) {
                    Ok(_) => Some(local),
                    Err(error) if error.kind() == ErrorKind::NotFound => None,
                    Err(error) => model_error(local, error),
                }
            });
            let custom_ranker = model_path.map(|path| {
                let bytes = fs::read(path).unwrap_or_else(|error| model_error(path, error));
                let model =
                    MoveRanker::from_bytes(&bytes).unwrap_or_else(|error| model_error(path, error));
                if cnn_raw_order {
                    model.without_tactical_correction()
                } else {
                    model
                }
            });
            let bundled = if finite_proof || shared_proof {
                MoveRanker::bundled_proof_cost
            } else {
                MoveRanker::bundled
            };
            let ranker = custom_ranker.as_ref().or_else(|| (!no_cnn).then(bundled));
            let game = if eye_order {
                game.with_eye_order()
            } else {
                game
            };
            let game = if similar_order {
                game.with_similar_order()
            } else if cnn_raw_order || no_similar_order {
                game.without_similar_order()
            } else {
                game
            };
            let game = if threat_order {
                game.with_threat_order()
            } else {
                game
            };
            let start = Instant::now();
            let work = move_budget
                .map(|n| n as u64)
                .unwrap_or(tsumego_spec::DEFAULT_MOVE_BUDGET);
            let minimum = cnn_min_candidates.unwrap_or(DEFAULT_CNN_MIN_CANDIDATES);
            let output = if show_value_line {
                OutputMode::ValueLine
            } else if show_initial_values {
                OutputMode::InitialValues
            } else {
                OutputMode::Value
            };
            let report = if collect_move_values.is_some() {
                game.collect_move_values(work, ranker, minimum)
                    .map(|(report, rows)| (report, Some(rows)))
            } else if collect_move_targets.is_some() {
                game.collect_move_targets(work, ranker, minimum)
                    .map(|(report, rows)| (report, Some(rows)))
            } else if collect_board_order.is_some() {
                game.collect_board_order(work, ranker, minimum)
                    .map(|(report, rows)| (report, Some(rows)))
            } else if finite_proof {
                game.prove_board_terminal(work, ranker, minimum)
                    .map(|report| (report, None))
            } else if shared_proof {
                game.solve_with_shared_proof(work, ranker, minimum)
                    .map(|report| (report, None))
            } else if breadth_first {
                game.solve_breadth_first(work, ranker, minimum)
                    .map(|report| (report, None))
            } else {
                game.solve_with_order(
                    work,
                    output,
                    ranker,
                    minimum,
                    if collect_cnn.is_some() { 512 } else { 0 },
                )
                .map(|(report, examples)| (report, Some(examples)))
            };
            let (report, examples) = report.unwrap_or_else(|error| {
                eprintln!("SolveError: {error}");
                std::process::exit(1);
            });
            if stats {
                let solve_ns = start.elapsed().as_nanos();
                let value = report.solution.as_ref().map_or_else(
                    || "Unknown".to_owned(),
                    |solution| solution.value.to_string(),
                );
                eprintln!(
                    "rule_states={} attack_states={} board_states={} generated_moves={} board_layouts={}",
                    report.rule_states,
                    report.attack_states,
                    report.board_states,
                    report.generated_moves,
                    report.board_layouts
                );
                if let Some(rss) = peak_rss_kib() {
                    eprintln!("value={value} solve_ns={solve_ns} peak_rss_kib={rss}");
                } else {
                    eprintln!("value={value} solve_ns={solve_ns}");
                }
            }
            if let Some(path) = collect_cnn
                .or(collect_board_order)
                .or(collect_move_targets)
                .or(collect_move_values)
            {
                let examples = examples.unwrap_or_else(|| {
                    game.collect_proof_costs(work).unwrap_or_else(|error| {
                        eprintln!("TrainingDataError: {error}");
                        std::process::exit(1);
                    })
                });
                let mut output = fs::OpenOptions::new();
                output.write(true).create_new(true);
                #[cfg(unix)]
                output.mode(0o600);
                output
                    .open(&path)
                    .and_then(|file| examples.write(std::io::BufWriter::new(file)))
                    .unwrap_or_else(|error| {
                        eprintln!("TrainingDataError: {}: {error}", path.display());
                        std::process::exit(1);
                    });
            }
            print_spec(report, output);
        }
    }
}
