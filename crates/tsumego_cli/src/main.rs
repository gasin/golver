//! CLI: `validate` (load + region), `solve` (validate + static life).

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Instant,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use clap::Parser;
use tsumego_core::{
    analyze_target_life_cache_snapshot, analyze_target_life_candidates_after_forced_path,
    analyze_target_life_decision_after_forced_path, analyze_target_life_exhaustive_debug,
    analyze_target_life_trace_candidates_at, analyze_target_life_with_config,
    analyze_target_life_with_config_trace, validate_v1,
    LifeSearchConfig, LifeStatus, TraceMove, TracePolicy,
};
use tsumego_core::solver::tsumego_spec::{self, MoveRanker, OutputMode, DEFAULT_CNN_MIN_CANDIDATES};
use tsumego_sgf::{load_setup, Setup};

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
    let field = status.lines().find_map(|line| line.strip_prefix("VmHWM:"))?;
    field.split_whitespace().next()?.parse().ok()
}

#[derive(Parser)]
#[command(name = "tsumego_cli")]
#[command(about = "Tsumego SGF: validate or static solve (life)")]
#[command(subcommand_required = true)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Parser)]
struct SgfArgs {
    #[arg(long, value_name = "FILE")]
    sgf: PathBuf,
    #[arg(long, default_value = "400")]
    max_region_points: usize,
}

#[derive(Parser)]
enum Cmd {
    /// Longest run of unique optimal decisions by the starting player (XQ only).
    ForcedLine {
        #[command(flatten)]
        args: SgfArgs,
        #[arg(long, default_value_t = 1_000_000)]
        budget: u64,
        /// Also score unique punishments of incorrect first board plays.
        #[arg(long)]
        refutations: bool,
    },
    /// Load SGF and run `validate_v1` (region derivation). Exits 0 only if both succeed.
    Validate {
        #[command(flatten)]
        args: SgfArgs,
    },
    /// Solve an SGF. An explicit XQ domain uses tsumego-spec by default.
    Solve {
        #[command(flatten)]
        args: SgfArgs,
        /// Select a current-spec CNN weight file explicitly.
        #[arg(long, value_name = "FILE")]
        model: Option<PathBuf>,
        /// Use the bundled CNN in place of the worktree's default model.
        #[arg(long, conflicts_with_all = ["model", "no_cnn"])]
        bundled_cnn: bool,
        /// Use the supplied model's order without heuristic correction of ordinary moves.
        #[arg(long, requires = "model", conflicts_with_all = ["finite_proof", "shared_proof"])]
        cnn_raw_order: bool,
        /// Adjust ordinary move order by the target's eye potential.
        #[arg(long, conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        eye_order: bool,
        /// Prefer legal moves that were best on a similar board in this search.
        #[arg(long, conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        similar_order: bool,
        /// Disable similar-board hints in the CNN initial-move search.
        #[arg(long, conflicts_with = "similar_order")]
        no_similar_order: bool,
        /// Prefer points where an extra opposing move would reach a board terminal.
        #[arg(long, conflicts_with_all = ["cnn_raw_order", "finite_proof"])]
        threat_order: bool,
        /// Disable CNN move ordering.
        #[arg(long, conflicts_with_all = ["model", "cnn_min_candidates"])]
        no_cnn: bool,
        /// Minimum continuing candidates before calling the CNN (default: 4).
        #[arg(long,
              value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(2..))]
        cnn_min_candidates: Option<usize>,
        /// Write up to 512 training comparisons. With --finite-proof, compare measured proof costs.
        #[arg(long, value_name = "FILE")]
        collect_cnn: Option<PathBuf>,
        /// Collect whole-board comparisons for an experimental ordering model.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["collect_cnn", "finite_proof",
              "shared_proof", "on_demand", "breadth_first", "legacy_trace"])]
        collect_board_order: Option<PathBuf>,
        /// Record exact results and minimum proof-tree sizes for individual moves.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["collect_cnn", "collect_board_order",
              "finite_proof", "shared_proof", "on_demand", "breadth_first", "legacy_trace"])]
        collect_move_targets: Option<PathBuf>,
        /// Record each labeled move's exact value and its before/after board.
        #[arg(long, value_name = "FILE", conflicts_with_all = ["collect_cnn", "collect_board_order",
              "collect_move_targets", "finite_proof", "shared_proof", "on_demand", "breadth_first", "legacy_trace"])]
        collect_move_values: Option<PathBuf>,
        /// Experimentally look for a finite board win. May return Unknown for any other result.
        #[arg(long, conflicts_with = "legacy_trace")]
        finite_proof: bool,
        /// Interleave finite proofs and the exact solver on one board graph (experimental).
        #[arg(long, conflicts_with_all = ["finite_proof", "legacy_trace", "collect_cnn"])]
        shared_proof: bool,
        /// Explicitly select the default on-demand expansion.
        #[arg(long, conflicts_with_all = ["finite_proof", "shared_proof", "collect_cnn"])]
        on_demand: bool,
        /// Expand the board graph first, including when requesting only the value.
        #[arg(long, conflicts_with_all = ["finite_proof", "shared_proof", "on_demand", "collect_cnn"])]
        breadth_first: bool,
        /// Print the work counters, exact value and solve time to stderr.
        #[arg(long)]
        stats: bool,
        /// Maximum move evaluations for the XQ solver.
        #[arg(long)]
        move_budget: Option<usize>,
        /// 派生領域に絞らず全盤を列挙（遅い・分岐爆発しやすい。入力が閉じていないときの保険用）。
        #[arg(long, default_value_t = false)]
        full_board_moves: bool,
        /// 置換表のキーから残り深さを除く（高速化の試行用。答えが非健全になることがある）。
        #[arg(long, default_value_t = false)]
        tt_omit_moves_left: bool,
        /// XQ を持たない旧形式の問題で選ばれた手順を表示する。
        #[arg(long, default_value_t = false)]
        legacy_trace: bool,
        /// Print the exact value and one value-preserving line without optimizing its length (XQ only).
        #[arg(long, conflicts_with_all = ["legacy_trace", "breadth_first", "finite_proof",
              "shared_proof", "collect_cnn", "collect_board_order", "collect_move_targets",
              "collect_move_values"])]
        show_value_line: bool,
        /// Print the exact value of each legal first move without building a line (XQ only).
        #[arg(long, conflicts_with_all = ["legacy_trace", "show_value_line", "breadth_first",
              "finite_proof", "shared_proof", "collect_cnn", "collect_board_order",
              "collect_move_targets", "collect_move_values"])]
        show_initial_values: bool,
        /// 指定手数（0始まり）で候補手の評価値一覧を表示（旧形式の --legacy-trace 用）。
        #[arg(long)]
        show_trace_candidates_at: Option<usize>,
        /// 指定手順の先で候補手の評価値一覧を表示（例: pass,2:0,3:0,2:2）。
        #[arg(long)]
        show_branch_after: Option<String>,
        /// 指定手順の先で強いデバッグログ（best更新遷移）を表示。
        #[arg(long, default_value_t = false)]
        show_branch_debug: bool,
        /// 終了時点の done cache 一覧を表示する。
        #[arg(long, default_value_t = false)]
        show_cache: bool,
        /// 全着手順の強ログ（衝突元ノードを含む）を表示する。
        #[arg(long, default_value_t = false)]
        show_all_debug: bool,
    },
}

fn life_status_label(s: LifeStatus) -> &'static str {
    match s {
        LifeStatus::Alive => "Alive",
        LifeStatus::Ko => "Ko",
        LifeStatus::Dead => "Dead",
        LifeStatus::Unsettled => "Unsettled",
    }
}

fn trace_move_label(mv: TraceMove) -> String {
    match mv {
        TraceMove::Pass => "Pass".to_string(),
        TraceMove::Play(p) => format!("Play({}, {})", p.x, p.y),
    }
}

fn parse_trace_path(s: &str) -> Option<Vec<TraceMove>> {
    let mut out = Vec::new();
    for raw in s.split(',') {
        let t = raw.trim().to_ascii_lowercase();
        if t == "pass" {
            out.push(TraceMove::Pass);
            continue;
        }
        let mut it = t.split(':');
        let x = it.next()?.parse::<u8>().ok()?;
        let y = it.next()?.parse::<u8>().ok()?;
        if it.next().is_some() {
            return None;
        }
        out.push(TraceMove::Play(tsumego_core::Point { x, y }));
    }
    Some(out)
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
    let name = |point: Option<tsumego_core::Point>| point.map_or_else(|| "pass".to_owned(), |p| p.to_sgf());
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
        let moves = line.steps.iter().map(|step| format!("{}{}", name(step.point), if step.paid_ko { "*" } else { "" }));
        println!("pv=[{}]", moves.collect::<Vec<_>>().join(" "));
        if !line.deactivations.is_empty() {
            println!("deactivations={:?}", line.deactivations);
        }
        println!("end={:?}", line.end);
    } else {
        println!("pv=Unknown");
    }
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::ForcedLine { args, budget, refutations } => {
            let run = || -> Result<(), String> {
                let Setup { problem, targets, move_points } =
                    load_setup(&args.sgf, args.max_region_points).map_err(|e| e.to_string())?;
                let points = move_points.ok_or("forced-line requires XQ")?;
                let game = tsumego_spec::Game::new(&problem.board, problem.to_play, &targets, &points)?;
                let Some(line) = game.score_puzzle(budget, refutations)? else {
                    println!("Unknown");
                    return Ok(());
                };
                let coord = |m: Option<tsumego_core::Point>| {
                    m.map_or_else(|| "pass".to_owned(), |p| p.to_sgf())
                };
                println!("value={} score={} work={}", line.value, line.score, line.work);
                let print_path = |steps: Vec<tsumego_spec::ForcedStep>, stop: Vec<Option<tsumego_core::Point>>| {
                    for step in steps {
                        let choices = step.alternatives.into_iter()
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
                    let replies = r.replies.into_iter()
                        .map(|(m, v)| format!("{}={v}", coord(m)))
                        .collect::<Vec<_>>().join(" ");
                    println!("mistake {} value={} score={} {replies}", r.mistake.to_sgf(), r.value, r.score);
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
            let SgfArgs {
                sgf,
                max_region_points,
            } = args;
            match load_setup(&sgf, max_region_points) {
                Err(e) => {
                    eprintln!("LoadProblemError: {}", e);
                    std::process::exit(1);
                }
                Ok(Setup { problem, targets, move_points }) => {
                    let result = match move_points {
                        Some(points) => tsumego_spec::Game::new(&problem.board, problem.to_play, &targets, &points)
                            .map(|_| ())
                            .map_err(str::to_owned),
                        None => validate_v1(problem).map(|_| ()).map_err(|e| e.to_string()),
                    };
                    if let Err(error) = result {
                        eprintln!("ValidationError: {error}");
                        std::process::exit(1);
                    }
                    println!("Ok");
                }
            }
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
            on_demand,
            breadth_first,
            stats,
            move_budget,
            full_board_moves,
            tt_omit_moves_left,
            legacy_trace,
            show_value_line,
            show_initial_values,
            show_trace_candidates_at,
            show_branch_after,
            show_branch_debug,
            show_cache,
            show_all_debug,
        } => {
            let SgfArgs {
                sgf,
                max_region_points,
            } = args;
            let Setup { problem, targets, move_points } = match load_setup(&sgf, max_region_points) {
                Err(e) => {
                    eprintln!("LoadProblemError: {}", e);
                    std::process::exit(1);
                }
                Ok(p) => p,
            };
            if let Some(points) = move_points {
                if legacy_trace || full_board_moves || tt_omit_moves_left || show_trace_candidates_at.is_some()
                    || show_branch_after.is_some() || show_branch_debug || show_cache || show_all_debug
                {
                    eprintln!("Legacy debug flags are unavailable for SGF with an XQ move domain");
                    std::process::exit(1);
                }
                let model_path = model.as_deref().or_else(|| {
                    if bundled_cnn || no_cnn || show_initial_values || finite_proof || shared_proof
                        || collect_cnn.is_some() || collect_board_order.is_some() || collect_move_targets.is_some()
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
                    let model = MoveRanker::from_bytes(&bytes)
                        .unwrap_or_else(|error| model_error(path, error));
                    if cnn_raw_order { model.without_tactical_correction() } else { model }
                });
                let bundled = if finite_proof || shared_proof { MoveRanker::bundled_proof_cost } else { MoveRanker::bundled };
                let ranker = custom_ranker.as_ref().or_else(|| (!no_cnn).then(bundled));
                let game = tsumego_spec::Game::new(&problem.board, problem.to_play, &targets, &points)
                    .unwrap_or_else(|error| {
                        eprintln!("ValidationError: {error}");
                        std::process::exit(1);
                    });
                let game = if eye_order { game.with_eye_order() } else { game };
                let game = if similar_order {
                    game.with_similar_order()
                } else if cnn_raw_order || no_similar_order {
                    game.without_similar_order()
                } else {
                    game
                };
                let game = if threat_order { game.with_threat_order() } else { game };
                let start = Instant::now();
                let work = move_budget.unwrap_or(10_000_000) as u64;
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
                    game.prove_board_terminal(work, ranker, minimum).map(|report| (report, None))
                } else if shared_proof {
                    game.solve_with_shared_proof(work, ranker, minimum).map(|report| (report, None))
                } else if on_demand {
                    game.solve_on_demand(work, output, ranker, minimum).map(|report| (report, None))
                } else if breadth_first {
                    game.solve_breadth_first(work, ranker, minimum).map(|report| (report, None))
                } else {
                    game.solve_with_order(work, output, ranker, minimum,
                        if collect_cnn.is_some() { 512 } else { 0 })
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
                    eprintln!("rule_states={} attack_states={} board_states={} generated_moves={} board_layouts={}",
                        report.rule_states, report.attack_states, report.board_states,
                        report.generated_moves, report.board_layouts);
                    if let Some(rss) = peak_rss_kib() {
                        eprintln!("value={value} solve_ns={solve_ns} peak_rss_kib={rss}");
                    } else {
                        eprintln!("value={value} solve_ns={solve_ns}");
                    }
                }
                if let Some(path) = collect_cnn.or(collect_board_order).or(collect_move_targets).or(collect_move_values) {
                    let examples = examples.unwrap_or_else(|| game.collect_proof_costs(work)
                        .unwrap_or_else(|error| {
                            eprintln!("TrainingDataError: {error}");
                            std::process::exit(1);
                        }));
                    let mut output = fs::OpenOptions::new();
                    output.write(true).create_new(true);
                    #[cfg(unix)]
                    output.mode(0o600);
                    output.open(&path)
                        .and_then(|file| examples.write(std::io::BufWriter::new(file)))
                        .unwrap_or_else(|error| {
                            eprintln!("TrainingDataError: {}: {error}", path.display());
                            std::process::exit(1);
                        });
                }
                print_spec(report, output);
                return;
            }
            if model.is_some() || bundled_cnn || no_cnn || cnn_min_candidates.is_some()
                || eye_order || similar_order || no_similar_order || threat_order
                || move_budget.is_some() || collect_cnn.is_some() || collect_board_order.is_some()
                || collect_move_targets.is_some() || collect_move_values.is_some() || stats
                || finite_proof || shared_proof || on_demand || breadth_first
                || show_value_line || show_initial_values
            {
                eprintln!("CNN options, --move-budget, search modes and --stats require an XQ move domain");
                std::process::exit(1);
            }
            if let Err(e) = validate_v1(problem.clone()) {
                eprintln!("ValidationError: {}", e);
                std::process::exit(1);
            }
            let cfg = LifeSearchConfig {
                restrict_moves_to_derived_region: !full_board_moves,
                transposition_cache_omit_moves_left: tt_omit_moves_left,
            };
            if legacy_trace {
                match analyze_target_life_with_config_trace(&problem, cfg) {
                    Err(e) => {
                        eprintln!("ValidationError: {}", e);
                        std::process::exit(1);
                    }
                    Ok(t) => {
                        println!("{}", life_status_label(t.analysis.status));
                        for (i, s) in t.principal_variation.iter().enumerate() {
                            println!(
                                "#{:02} {:?} {} => {} (retake={}, cost {} -> {})",
                                i + 1,
                                s.to_play,
                                trace_move_label(s.chosen_move),
                                life_status_label(s.chosen_status),
                                s.is_ko_retake,
                                s.retake_cost_before,
                                s.retake_cost_after
                            );
                        }
                        println!("end: {:?}", t.end_reason);
                        if let Some(ply) = show_trace_candidates_at {
                            match analyze_target_life_trace_candidates_at(&problem, cfg, ply) {
                                Ok(cands) => {
                                    println!("candidates at ply {}:", ply);
                                    for c in cands {
                                        println!(
                                            "- {} => {} (retake={}, cost {} -> {})",
                                            trace_move_label(c.mv),
                                            life_status_label(c.status),
                                            c.is_ko_retake,
                                            c.retake_cost_before,
                                            c.retake_cost_after
                                        );
                                    }
                                }
                                Err(e) => {
                                    eprintln!("ValidationError: {}", e);
                                    std::process::exit(1);
                                }
                            }
                        }
                        if let Some(path) = show_branch_after.as_deref() {
                            let Some(parsed) = parse_trace_path(path) else {
                                eprintln!("Invalid --show-branch-after. Use: pass,2:0,3:0,2:2");
                                std::process::exit(1);
                            };
                            match analyze_target_life_candidates_after_forced_path(&problem, cfg, &parsed) {
                                Ok(cands) => {
                                    println!("candidates after [{}]:", path);
                                    for c in cands {
                                        println!(
                                            "- {} => {} (retake={}, cost {} -> {})",
                                            trace_move_label(c.mv),
                                            life_status_label(c.status),
                                            c.is_ko_retake,
                                            c.retake_cost_before,
                                            c.retake_cost_after
                                        );
                                    }
                                }
                                Err(e) => {
                                    eprintln!("ValidationError: {}", e);
                                    std::process::exit(1);
                                }
                            }
                            if show_branch_debug {
                                match analyze_target_life_decision_after_forced_path(&problem, cfg, &parsed) {
                                    Ok(dbg) => {
                                        let pol = match dbg.policy {
                                            TracePolicy::MinForDefender => "min-for-defender",
                                            TracePolicy::MaxForDefender => "max-for-defender",
                                        };
                                        println!("decision debug: to_play={:?}, policy={}", dbg.to_play, pol);
                                        for (i, r) in dbg.candidates.iter().enumerate() {
                                            println!(
                                                "  {:02}. {} sub={} retake={} cost {}->{} best {:?} -> {} update={} break={}",
                                                i + 1,
                                                trace_move_label(r.mv),
                                                life_status_label(r.status),
                                                r.is_ko_retake,
                                                r.retake_cost_before,
                                                r.retake_cost_after,
                                                r.best_before.map(life_status_label),
                                                life_status_label(r.best_after),
                                                r.became_best,
                                                r.early_break
                                            );
                                        }
                                        println!(
                                            "chosen: {}",
                                            dbg.chosen.map(trace_move_label).unwrap_or_else(|| "<none>".into())
                                        );
                                    }
                                    Err(e) => {
                                        eprintln!("ValidationError: {}", e);
                                        std::process::exit(1);
                                    }
                                }
                            }
                        }
                        if show_cache {
                            match analyze_target_life_cache_snapshot(&problem, cfg) {
                                Ok(rows) => {
                                    println!("done cache entries: {}", rows.len());
                                    for (i, r) in rows.iter().enumerate() {
                                        println!(
                                            "#{:04} fp={} to_play={:?} ko_ban={:?} target=({}, {}) region={} rcost={} status={} best={}",
                                            i + 1,
                                            r.board_fp,
                                            r.to_play,
                                            r.ko_ban,
                                            r.target.x,
                                            r.target.y,
                                            r.max_region_points,
                                            r.retake_cost,
                                            life_status_label(r.status),
                                            r.best_move.map(trace_move_label).unwrap_or_else(|| "<none>".into())
                                        );
                                    }
                                }
                                Err(e) => {
                                    eprintln!("ValidationError: {}", e);
                                    std::process::exit(1);
                                }
                            }
                        }
                        if show_all_debug {
                            match analyze_target_life_exhaustive_debug(&problem, cfg, 5000) {
                                Ok(rep) => {
                                    println!("all-debug final: {}", life_status_label(rep.final_status));
                                    for line in rep.logs {
                                        println!("{}", line);
                                    }
                                }
                                Err(e) => {
                                    eprintln!("ValidationError: {}", e);
                                    std::process::exit(1);
                                }
                            }
                        }
                    }
                }
            } else {
                match analyze_target_life_with_config(&problem, cfg) {
                    Err(e) => {
                        eprintln!("ValidationError: {}", e);
                        std::process::exit(1);
                    }
                    Ok(a) => println!("{}", life_status_label(a.status)),
                }
                if show_cache {
                    match analyze_target_life_cache_snapshot(&problem, cfg) {
                        Ok(rows) => {
                            println!("done cache entries: {}", rows.len());
                            for (i, r) in rows.iter().enumerate() {
                                println!(
                                    "#{:04} fp={} to_play={:?} ko_ban={:?} target=({}, {}) region={} rcost={} status={} best={}",
                                    i + 1,
                                    r.board_fp,
                                    r.to_play,
                                    r.ko_ban,
                                    r.target.x,
                                    r.target.y,
                                    r.max_region_points,
                                    r.retake_cost,
                                    life_status_label(r.status),
                                    r.best_move.map(trace_move_label).unwrap_or_else(|| "<none>".into())
                                );
                            }
                        }
                        Err(e) => {
                            eprintln!("ValidationError: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
                if show_all_debug {
                    match analyze_target_life_exhaustive_debug(&problem, cfg, 5000) {
                        Ok(rep) => {
                            println!("all-debug final: {}", life_status_label(rep.final_status));
                            for line in rep.logs {
                                println!("{}", line);
                            }
                        }
                        Err(e) => {
                            eprintln!("ValidationError: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
    }
}
