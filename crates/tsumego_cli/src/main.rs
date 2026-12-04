//! CLI: `validate` (load + region), `solve` (validate + static life).

use std::{fs, path::PathBuf};

use clap::Parser;
use tsumego_core::solver::game_model::{Resources, SolveError};
use tsumego_core::solver::local_game::{LocalGame, DEFAULT_MOVE_BUDGET};
use tsumego_core::solver::move_ranker::{MoveRanker, DEFAULT_CNN_MIN_CANDIDATES};
use tsumego_core::{
    analyze_target_life_cache_snapshot, analyze_target_life_candidates_after_forced_path,
    analyze_target_life_decision_after_forced_path, analyze_target_life_exhaustive_debug,
    analyze_target_life_trace_candidates_at, analyze_target_life_with_config,
    analyze_target_life_with_config_trace, validate_v1,
    LifeSearchConfig, LifeStatus, TraceMove, TracePolicy,
};
use tsumego_core::solver::tsumego_spec;
use tsumego_sgf::{load_setup, Setup};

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
    /// Load SGF and run `validate_v1` (region derivation). Exits 0 only if both succeed.
    Validate {
        #[command(flatten)]
        args: SgfArgs,
    },
    /// Solve an SGF. An explicit XQ domain uses tsumego-spec by default.
    Solve {
        #[command(flatten)]
        args: SgfArgs,
        /// Use the previous rules for an explicit XQ domain.
        #[arg(long)]
        legacy_rules: bool,
        /// Use a local CNN model with --legacy-rules.
        #[arg(long, value_name = "FILE")]
        model: Option<PathBuf>,
        /// Minimum continuing candidates before calling the CNN.
        #[arg(long, requires = "model", default_value_t = DEFAULT_CNN_MIN_CANDIDATES,
              value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(2..))]
        cnn_min_candidates: usize,
        /// Maximum move evaluations for the XQ solver.
        #[arg(long)]
        move_budget: Option<usize>,
        /// 派生領域に絞らず全盤を列挙（遅い・分岐爆発しやすい。入力が閉じていないときの保険用）。
        #[arg(long, default_value_t = false)]
        full_board_moves: bool,
        /// 置換表のキーから残り深さを除く（高速化の試行用。答えが非健全になることがある）。
        #[arg(long, default_value_t = false)]
        tt_omit_moves_left: bool,
        /// 選ばれた手順（principal variation）を表示する。
        #[arg(long, default_value_t = false)]
        show_trace: bool,
        /// 指定手数（0始まり）で候補手の評価値一覧を表示（traceと併用推奨）。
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

fn print_spec(game: tsumego_spec::Game, budget: u64, trace: bool) {
    let report = game.solve(budget, trace).unwrap_or_else(|error| {
        eprintln!("SolveError: {error}");
        std::process::exit(1);
    });
    let Some(solution) = report.solution else {
        println!("Unknown");
        return;
    };
    if !trace {
        println!("{}", solution.value.status_name());
        return;
    }
    let name = |point: Option<tsumego_core::Point>| point.map_or_else(|| "pass".to_owned(), |p| p.to_sgf());
    println!("value={}", solution.value);
    for (movement, value) in solution.initial {
        println!("move {} {value}", name(movement));
    }
    if let Some(line) = solution.line {
        let moves = line.steps.iter().map(|step| format!("{}{}", name(step.point), if step.paid_ko { "*" } else { "" }));
        println!("pv=[{}]", moves.collect::<Vec<_>>().join(" "));
        if !line.deactivations.is_empty() {
            println!("deactivations={:?}", line.deactivations);
        }
        println!("end={:?}", line.end);
    }
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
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
            legacy_rules,
            model,
            cnn_min_candidates,
            move_budget,
            full_board_moves,
            tt_omit_moves_left,
            show_trace,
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
                if !legacy_rules {
                    if model.is_some() || full_board_moves || tt_omit_moves_left || show_trace_candidates_at.is_some()
                        || show_branch_after.is_some() || show_branch_debug || show_cache || show_all_debug {
                        eprintln!("CNN and legacy debug flags for XQ require --legacy-rules");
                        std::process::exit(1);
                    }
                    let game = tsumego_spec::Game::new(&problem.board, problem.to_play, &targets, &points)
                        .unwrap_or_else(|error| {
                            eprintln!("ValidationError: {error}");
                            std::process::exit(1);
                        });
                    print_spec(game, move_budget.unwrap_or(10_000_000) as u64, show_trace);
                    return;
                }
                if targets.len() != 1 {
                    eprintln!("Legacy rules require exactly one target");
                    std::process::exit(1);
                }
                if full_board_moves
                    || tt_omit_moves_left
                    || show_trace
                    || show_trace_candidates_at.is_some()
                    || show_branch_after.is_some()
                    || show_branch_debug
                    || show_cache
                    || show_all_debug
                {
                    eprintln!("Legacy solver flags are unavailable for SGF with an XQ move domain");
                    std::process::exit(1);
                }
                let mut game = LocalGame::new(&problem, &points).unwrap_or_else(|error| {
                    eprintln!("ValidationError: {error}");
                    std::process::exit(1);
                });
                let ranker = model.as_ref().map(|path| {
                    let bytes = fs::read(path).unwrap_or_else(|error| {
                        eprintln!("ModelError: {}: {error}", path.display());
                        std::process::exit(1);
                    });
                    MoveRanker::from_bytes(&bytes).unwrap_or_else(|error| {
                        eprintln!("ModelError: {}: {error}", path.display());
                        std::process::exit(1);
                    })
                });
                if let Some(ranker) = &ranker {
                    game = game
                        .with_move_ranker(ranker)
                        .with_cnn_min_candidates(cnn_min_candidates);
                }
                match game.solve(Resources::default(), move_budget.unwrap_or(DEFAULT_MOVE_BUDGET)) {
                    Ok(value) => println!("{}", value.status_name()),
                    Err(SolveError::BudgetExceeded) => println!("Unknown"),
                    Err(error) => {
                        eprintln!("SolveError: {error}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            if model.is_some() || move_budget.is_some() {
                eprintln!("--model and --move-budget require an XQ move domain");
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
            if show_trace {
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
