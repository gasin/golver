//! Static life and death analysis for the target string.
//!
//! # API layers
//!
//! - [`analyze_static_unconditional_life`]: Benson-style **unconditional life** only (no move search).
//! - [`analyze_static_heuristic`]: **Heuristic** true-eye region count; status is always [`LifeStatus::Unsettled`] when not Benson-alive path (never `Alive` / `Dead` here).
//! - [`analyze_target_life`]: **Composite** for UI / fixtures: Benson-alive → [`Alive`]; else **読み**（設定は [`LifeSearchConfig`]）。
//! - [`analyze_target_life_with_config`]: 同上で設定を明示して実行。

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::{derive_region, Board, Color, Point, Problem, ValidationError};

use super::rules;

/// 着手探索の設定。
///
/// # Move enumeration
///
/// `restrict_moves_to_derived_region` が true のとき、各ノードで [`crate::derive_region`] により
/// 「ターゲットから固定石・盤端を越えず到達できるマス」のみに着手候補を絞る（失敗時は全盤にフォールバック）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeSearchConfig {
    /// 真なら `derive_region` 内の空点だけを着手候補にする（パスは常に含む）。
    pub restrict_moves_to_derived_region: bool,
    /// **実験用・非健全**: 置換表のキーから `moves_left` を除く（盤・手番・コウ・target・領域上限のみ）。
    /// 残り深さが違うノードを同一視するため、ミニマックスの答えが誤る可能性がある。高速化の試行用。
    pub transposition_cache_omit_moves_left: bool,
}

impl Default for LifeSearchConfig {
    fn default() -> Self {
        Self {
            restrict_moves_to_derived_region: true,
            transposition_cache_omit_moves_left: false,
        }
    }
}

/// Target life/death classification (merged / UI-oriented).
///
/// [`analyze_target_life`] は既定設定での読みにより [`Dead`] を返し得る（攻めが target を取る手があるとき）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifeStatus {
    Alive,
    Ko,
    Dead,
    Unsettled,
}

/// Result of [`analyze_static_unconditional_life`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BensonAnalysis {
    /// True if the target chain survives Benson reduction (two+ vital regions).
    pub unconditional_alive: bool,
    /// When `unconditional_alive`, count of vital empty regions adjacent to the target chain; otherwise 0.
    pub vital_region_count: usize,
    pub chain_size: usize,
    pub liberties: usize,
}

/// Result of [`analyze_static_heuristic`] (no move search; approximate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaticHeuristicAnalysis {
    /// Count of adjacent empty regions classified as “true eye” under static rules.
    pub apparent_eye_regions: usize,
    pub chain_size: usize,
    pub liberties: usize,
    /// Always [`LifeStatus::Unsettled`] (eye count is still exposed as [`Self::apparent_eye_regions`]).
    pub status: LifeStatus,
}

/// Merged analysis (Benson + heuristic fallback), same shape as historical `LifeAnalysis`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifeAnalysis {
    pub status: LifeStatus,
    pub unconditional_alive: bool,
    pub chain_size: usize,
    pub liberties: usize,
    /// Eye count used for merged `status`: Benson vital regions if unconditionally alive, else heuristic.
    pub eyes: usize,
    /// Benson vital regions (0 if not unconditionally alive).
    pub benson_vital_regions: usize,
    /// Heuristic apparent-eye count (always computed).
    pub heuristic_eyes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifeTraceAnalysis {
    pub analysis: LifeAnalysis,
    pub principal_variation: Vec<TraceStep>,
    pub end_reason: TraceEndReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceCandidate {
    pub mv: TraceMove,
    pub status: LifeStatus,
    pub is_ko_retake: bool,
    pub retake_cost_before: i32,
    pub retake_cost_after: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceDecisionDebug {
    pub to_play: Color,
    pub policy: TracePolicy,
    pub candidates: Vec<TraceCandidateDebug>,
    pub chosen: Option<TraceMove>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheEntryDebug {
    pub board_fp: u64,
    pub to_play: Color,
    pub ko_ban: Option<Point>,
    pub target: Point,
    pub max_region_points: usize,
    /// 置換表キーは局面のみのためスナップショットでは常に 0。
    pub retake_cost: i32,
    pub status: LifeStatus,
    pub best_move: Option<TraceMove>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExhaustiveDebugReport {
    pub final_status: LifeStatus,
    pub logs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TracePolicy {
    MinForDefender,
    MaxForDefender,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceCandidateDebug {
    pub mv: TraceMove,
    pub status: LifeStatus,
    pub is_ko_retake: bool,
    pub retake_cost_before: i32,
    pub retake_cost_after: i32,
    pub best_before: Option<LifeStatus>,
    pub best_after: LifeStatus,
    pub became_best: bool,
    pub early_break: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceMove {
    Pass,
    Play(Point),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceStep {
    pub to_play: Color,
    pub chosen_move: TraceMove,
    pub chosen_status: LifeStatus,
    pub is_ko_retake: bool,
    pub retake_cost_before: i32,
    pub retake_cost_after: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceEndReason {
    BensonAlive,
    DepthLimit,
    TargetCaptured,
    NoSurvivorMove,
    RepetitionGuard,
    NoLegalMove,
}

/// Benson-style static unconditional life (no move trees).
pub fn analyze_static_unconditional_life(
    problem: &Problem,
) -> Result<BensonAnalysis, ValidationError> {
    let (color, chain) = target_chain(problem)?;
    let board = &problem.board;
    let liberties = collect_liberties(board, &chain);
    let (unconditional_alive, vital_region_count) =
        analyze_by_benson(board, problem.target, color, &liberties);

    Ok(BensonAnalysis {
        unconditional_alive,
        vital_region_count: if unconditional_alive {
            vital_region_count
        } else {
            0
        },
        chain_size: chain.len(),
        liberties: liberties.len(),
    })
}

/// Static heuristic: true-eye-like region count. Status is always [`LifeStatus::Unsettled`] (no `Dead` branch).
pub fn analyze_static_heuristic(
    problem: &Problem,
) -> Result<StaticHeuristicAnalysis, ValidationError> {
    let (color, chain) = target_chain(problem)?;
    let board = &problem.board;
    let liberties = collect_liberties(board, &chain);
    let apparent_eye_regions = count_true_eye_regions(board, &chain, color);

    Ok(StaticHeuristicAnalysis {
        apparent_eye_regions,
        chain_size: chain.len(),
        liberties: liberties.len(),
        status: LifeStatus::Unsettled,
    })
}

/// Composite analysis with default search config ([`LifeSearchConfig::default`]).
pub fn analyze_target_life(problem: &Problem) -> Result<LifeAnalysis, ValidationError> {
    analyze_target_life_with_config(problem, LifeSearchConfig::default())
}

pub fn analyze_target_life_trace(problem: &Problem) -> Result<LifeTraceAnalysis, ValidationError> {
    analyze_target_life_with_config_trace(problem, LifeSearchConfig::default())
}

pub fn analyze_target_life_cache_snapshot(
    problem: &Problem,
    config: LifeSearchConfig,
) -> Result<Vec<CacheEntryDebug>, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();
    let mut problem_mut = problem.clone();
    let _ = analyze_target_life_rec(
        &mut problem_mut,
        defender,
        &config,
        None,
        0,
        &mut done_cache,
        &mut in_progress,
    )?;

    let mut rows: Vec<CacheEntryDebug> = done_cache
        .into_iter()
        .map(|(k, v)| CacheEntryDebug {
            board_fp: k.board_fp,
            to_play: k.to_play,
            ko_ban: k.ko_ban,
            target: k.target,
            max_region_points: k.max_region_points,
            retake_cost: 0,
            status: v.analysis.status,
            best_move: v.best_move.map(to_trace_move),
        })
        .collect();
    rows.sort_by_key(|r| (r.board_fp, r.to_play as u8));
    Ok(rows)
}

pub fn analyze_target_life_exhaustive_debug(
    problem: &Problem,
    config: LifeSearchConfig,
    max_events: usize,
) -> Result<ExhaustiveDebugReport, ValidationError> {
    #[derive(Clone, Copy)]
    struct InProgInfo {
        node_id: usize,
        retake_cost: i32,
    }

    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let mut logs = Vec::new();
    let mut next_node_id: usize = 1;
    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, InProgInfo> = HashMap::new();

    fn push_log(logs: &mut Vec<String>, max_events: usize, msg: String) {
        if logs.len() < max_events {
            logs.push(msg);
        }
    }

    fn rec(
        problem: &mut Problem,
        defender: Color,
        config: &LifeSearchConfig,
        ko_ban: Option<Point>,
        retake_cost: i32,
        done_cache: &mut HashMap<LifeStateKey, LifeTtDone>,
        in_progress: &mut HashMap<LifeStateKey, InProgInfo>,
        logs: &mut Vec<String>,
        max_events: usize,
        next_node_id: &mut usize,
    ) -> Result<LifeAnalysis, ValidationError> {
        let state_key = LifeStateKey::new(problem, ko_ban);

        if let Some(done) = done_cache.get(&state_key) {
            push_log(
                logs,
                max_events,
                format!(
                    "DONE-HIT fp={} to_play={:?} ko_ban={:?} rcost={} => {:?}",
                    state_key.board_fp, state_key.to_play, state_key.ko_ban, retake_cost, done.analysis.status
                ),
            );
            return Ok(done.analysis.clone());
        }
        if let Some(info) = in_progress.get(&state_key) {
            let r = collision_status(problem, defender, retake_cost.cmp(&info.retake_cost))?;
            push_log(
                logs,
                max_events,
                format!(
                    "COLLISION at fp={} to_play={:?} ko_ban={:?}: current_rcost={} vs ancestor(node#{}, rcost={}) => {:?}",
                    state_key.board_fp,
                    state_key.to_play,
                    state_key.ko_ban,
                    retake_cost,
                    info.node_id,
                    info.retake_cost,
                    r.status
                ),
            );
            return Ok(r);
        }

        let node_id = *next_node_id;
        *next_node_id += 1;
        in_progress.insert(
            state_key,
            InProgInfo {
                node_id,
                retake_cost,
            },
        );
        push_log(
            logs,
            max_events,
            format!(
                "ENTER node#{} fp={} to_play={:?} ko_ban={:?} rcost={}",
                node_id, state_key.board_fp, state_key.to_play, state_key.ko_ban, retake_cost
            ),
        );

        let b = analyze_static_unconditional_life(problem)?;
        let h = analyze_static_heuristic(problem)?;
        let root = compose_from_benson_heuristic(&b, &h);
        if b.unconditional_alive {
            push_log(
                logs,
                max_events,
                format!("LEAF node#{} BensonAlive => Alive", node_id),
            );
            in_progress.remove(&state_key);
            done_cache.insert(
                state_key,
                LifeTtDone {
                    analysis: root.clone(),
                    best_move: None,
                },
            );
            return Ok(root);
        }

        let side = problem.to_play;
        let moves = enumerate_moves_for_problem(problem, config, ko_ban);
        if side != defender {
            let mut best: Option<LifeAnalysis> = None;
            let mut best_move: Option<rules::PlayoutMove> = None;
            for mv in moves {
                let (sub, label) = match mv {
                    rules::PlayoutMove::Pass => {
                        let saved_tp = problem.to_play;
                        problem.to_play = side.opponent();
                        let r = rec(
                            problem,
                            defender,
                            config,
                            None,
                            retake_cost,
                            done_cache,
                            in_progress,
                            logs,
                            max_events,
                            next_node_id,
                        )?;
                        problem.to_play = saved_tp;
                        (r, "Pass".to_string())
                    }
                    rules::PlayoutMove::Play(p) => {
                        let is_ko_retake = ko_ban == Some(p);
                        let child_retake_cost = if is_ko_retake {
                            if side == defender {
                                retake_cost + 1
                            } else {
                                retake_cost - 1
                            }
                        } else {
                            retake_cost
                        };
                        let Some((delta, next_ko_ban)) =
                            rules::apply_play(&mut problem.board, side, p, ko_ban)
                        else {
                            continue;
                        };
                        let saved_tp = problem.to_play;
                        problem.to_play = side.opponent();
                        let (r, label) = if rules::is_target_captured(
                            &problem.board,
                            problem.target,
                            defender,
                        ) {
                            rules::undo_play(&mut problem.board, &delta);
                            problem.to_play = saved_tp;
                            (
                                cap_for_attacker_ko_retake(dead_variant(&root), is_ko_retake),
                                format!("Play({}, {}) capture", p.x, p.y),
                            )
                        } else {
                            let inner = rec(
                                problem,
                                defender,
                                config,
                                next_ko_ban,
                                child_retake_cost,
                                done_cache,
                                in_progress,
                                logs,
                                max_events,
                                next_node_id,
                            );
                            rules::undo_play(&mut problem.board, &delta);
                            problem.to_play = saved_tp;
                            (
                                cap_for_attacker_ko_retake(inner?, is_ko_retake),
                                format!(
                                    "Play({}, {}) retake={} rcost {}->{}",
                                    p.x, p.y, is_ko_retake, retake_cost, child_retake_cost
                                ),
                            )
                        };
                        (r, label)
                    }
                };
                let before = best.as_ref().map(|b| b.status);
                let picked = pick_min_for_defender(best.clone(), sub.clone());
                let updated = best.as_ref() != Some(&picked);
                if updated {
                    best = Some(picked);
                    best_move = Some(mv);
                }
                push_log(
                    logs,
                    max_events,
                    format!(
                        "EVAL node#{} [{}] => {:?} | best {:?} -> {:?} updated={}",
                        node_id,
                        label,
                        sub.status,
                        before,
                        best.as_ref().map(|b| b.status),
                        updated
                    ),
                );
                if best.as_ref().is_some_and(|b| b.status == LifeStatus::Dead) {
                    push_log(logs, max_events, format!("BREAK node#{} attacker found Dead", node_id));
                    break;
                }
            }
            let out = best.unwrap_or(root);
            push_log(
                logs,
                max_events,
                format!("EXIT node#{} => {:?} best_move={:?}", node_id, out.status, best_move),
            );
            in_progress.remove(&state_key);
            done_cache.insert(
                state_key,
                LifeTtDone {
                    analysis: out.clone(),
                    best_move,
                },
            );
            return Ok(out);
        }

        let mut best: Option<LifeAnalysis> = None;
        let mut best_move: Option<rules::PlayoutMove> = None;
        let mut any_survivor = false;
        for mv in moves {
            let child_retake_cost = match mv {
                rules::PlayoutMove::Play(p) if ko_ban == Some(p) => retake_cost + 1,
                _ => retake_cost,
            };
            let (sub, label) = match mv {
                rules::PlayoutMove::Pass => {
                    if rules::is_target_captured(&problem.board, problem.target, defender) {
                        push_log(
                            logs,
                            max_events,
                            format!("EVAL node#{} [Pass] => skip(target captured)", node_id),
                        );
                        continue;
                    }
                    any_survivor = true;
                    let saved_tp = problem.to_play;
                    problem.to_play = side.opponent();
                    let r = rec(
                        problem,
                        defender,
                        config,
                        None,
                        child_retake_cost,
                        done_cache,
                        in_progress,
                        logs,
                        max_events,
                        next_node_id,
                    );
                    problem.to_play = saved_tp;
                    (
                        cap_for_defender_ko_retake(r?, false),
                        "Pass".to_string(),
                    )
                }
                rules::PlayoutMove::Play(p) => {
                    let Some((delta, next_ko_ban)) =
                        rules::apply_play(&mut problem.board, side, p, ko_ban)
                    else {
                        continue;
                    };
                    let label = format!("Play({}, {})", p.x, p.y);
                    let saved_tp = problem.to_play;
                    problem.to_play = side.opponent();
                    if rules::is_target_captured(&problem.board, problem.target, defender) {
                        rules::undo_play(&mut problem.board, &delta);
                        problem.to_play = saved_tp;
                        push_log(
                            logs,
                            max_events,
                            format!("EVAL node#{} [{}] => skip(target captured)", node_id, label),
                        );
                        continue;
                    }
                    any_survivor = true;
                    let r = rec(
                        problem,
                        defender,
                        config,
                        next_ko_ban,
                        child_retake_cost,
                        done_cache,
                        in_progress,
                        logs,
                        max_events,
                        next_node_id,
                    );
                    rules::undo_play(&mut problem.board, &delta);
                    problem.to_play = saved_tp;
                    (
                        cap_for_defender_ko_retake(r?, ko_ban == Some(p)),
                        label,
                    )
                }
            };
            let before = best.as_ref().map(|b| b.status);
            let picked = pick_max_for_defender(best.clone(), sub.clone());
            let updated = best.as_ref() != Some(&picked);
            if updated {
                best = Some(picked);
                best_move = Some(mv);
            }
            push_log(
                logs,
                max_events,
                format!(
                    "EVAL node#{} [{}] => {:?} | best {:?} -> {:?} updated={}",
                    node_id,
                    label,
                    sub.status,
                    before,
                    best.as_ref().map(|b| b.status),
                    updated
                ),
            );
            if best.as_ref().is_some_and(|b| b.status == LifeStatus::Alive) {
                push_log(logs, max_events, format!("BREAK node#{} defender found Alive", node_id));
                break;
            }
        }
        let out = if !any_survivor {
            dead_variant(&root)
        } else {
            best.expect("defender")
        };
        push_log(
            logs,
            max_events,
            format!("EXIT node#{} => {:?} best_move={:?}", node_id, out.status, best_move),
        );
        in_progress.remove(&state_key);
        done_cache.insert(
            state_key,
            LifeTtDone {
                analysis: out.clone(),
                best_move,
            },
        );
        Ok(out)
    }

    let mut problem_mut = problem.clone();
    let final_analysis = rec(
        &mut problem_mut,
        defender,
        &config,
        None,
        0,
        &mut done_cache,
        &mut in_progress,
        &mut logs,
        max_events,
        &mut next_node_id,
    )?;

    Ok(ExhaustiveDebugReport {
        final_status: final_analysis.status,
        logs,
    })
}

pub fn analyze_target_life_trace_candidates_at(
    problem: &Problem,
    config: LifeSearchConfig,
    ply: usize,
) -> Result<Vec<TraceCandidate>, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let trace = analyze_target_life_with_config_trace(problem, config)?;
    let mut cur = problem.clone();
    let mut ko_ban: Option<Point> = None;
    let mut retake_cost: i32 = 0;

    for (i, step) in trace.principal_variation.iter().enumerate() {
        if i >= ply {
            break;
        }
        match step.chosen_move {
            TraceMove::Pass => {
                cur = Problem {
                    board: cur.board.clone(),
                    to_play: cur.to_play.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = None;
                retake_cost = step.retake_cost_after;
            }
            TraceMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, cur.to_play, p, ko_ban) {
                        Some(t) => t,
                        None => break,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    break;
                }
                cur = Problem {
                    board: nb,
                    to_play: cur.to_play.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = next_ko_ban;
                retake_cost = step.retake_cost_after;
            }
        }
    }

    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();
    let moves = enumerate_moves_for_problem(&cur, &config, ko_ban);
    let mut out = Vec::new();
    for mv in moves {
        let side = cur.to_play;
        let is_ko_retake = matches!(mv, rules::PlayoutMove::Play(p) if ko_ban == Some(p));
        let child_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };
        let sub = match mv {
            rules::PlayoutMove::Pass => {
                let mut child = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                analyze_target_life_rec(
                    &mut child,
                    defender,
                    &config,
                    None,
                    retake_cost,
                    &mut done_cache,
                    &mut in_progress,
                )?
            }
            rules::PlayoutMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, side, p, ko_ban) {
                        Some(t) => t,
                        None => continue,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    let b = analyze_static_unconditional_life(&cur)?;
                    let h = analyze_static_heuristic(&cur)?;
                    dead_variant(&compose_from_benson_heuristic(&b, &h))
                } else {
                    let mut child = Problem {
                        board: nb,
                        to_play: side.opponent(),
                        target: cur.target,
                        max_region_points: cur.max_region_points,
                    };
                    analyze_target_life_rec(
                        &mut child,
                        defender,
                        &config,
                        next_ko_ban,
                        child_retake_cost,
                        &mut done_cache,
                        &mut in_progress,
                    )?
                }
            }
        };
        out.push(TraceCandidate {
            mv: to_trace_move(mv),
            status: sub.status,
            is_ko_retake,
            retake_cost_before: retake_cost,
            retake_cost_after: child_retake_cost,
        });
    }
    Ok(out)
}

pub fn analyze_target_life_candidates_after_forced_path(
    problem: &Problem,
    config: LifeSearchConfig,
    path: &[TraceMove],
) -> Result<Vec<TraceCandidate>, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let mut cur = problem.clone();
    let mut ko_ban: Option<Point> = None;
    let mut retake_cost: i32 = 0;

    for mv in path {
        let side = cur.to_play;
        let is_ko_retake = matches!(mv, TraceMove::Play(p) if ko_ban == Some(*p));
        let next_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };
        match mv {
            TraceMove::Pass => {
                cur = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = None;
                retake_cost = next_retake_cost;
            }
            TraceMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, side, *p, ko_ban) {
                        Some(t) => t,
                        None => break,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    break;
                }
                cur = Problem {
                    board: nb,
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = next_ko_ban;
                retake_cost = next_retake_cost;
            }
        }
    }

    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();
    let moves = enumerate_moves_for_problem(&cur, &config, ko_ban);
    let mut out = Vec::new();
    for mv in moves {
        let side = cur.to_play;
        let is_ko_retake = matches!(mv, rules::PlayoutMove::Play(p) if ko_ban == Some(p));
        let child_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };
        let sub = match mv {
            rules::PlayoutMove::Pass => {
                let mut child = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                analyze_target_life_rec(
                    &mut child,
                    defender,
                    &config,
                    None,
                    retake_cost,
                    &mut done_cache,
                    &mut in_progress,
                )?
            }
            rules::PlayoutMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, side, p, ko_ban) {
                        Some(t) => t,
                        None => continue,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    let b = analyze_static_unconditional_life(&cur)?;
                    let h = analyze_static_heuristic(&cur)?;
                    dead_variant(&compose_from_benson_heuristic(&b, &h))
                } else {
                    let mut child = Problem {
                        board: nb,
                        to_play: side.opponent(),
                        target: cur.target,
                        max_region_points: cur.max_region_points,
                    };
                    analyze_target_life_rec(
                        &mut child,
                        defender,
                        &config,
                        next_ko_ban,
                        child_retake_cost,
                        &mut done_cache,
                        &mut in_progress,
                    )?
                }
            }
        };
        out.push(TraceCandidate {
            mv: to_trace_move(mv),
            status: sub.status,
            is_ko_retake,
            retake_cost_before: retake_cost,
            retake_cost_after: child_retake_cost,
        });
    }
    Ok(out)
}

pub fn analyze_target_life_decision_after_forced_path(
    problem: &Problem,
    config: LifeSearchConfig,
    path: &[TraceMove],
) -> Result<TraceDecisionDebug, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let mut cur = problem.clone();
    let mut ko_ban: Option<Point> = None;
    let mut retake_cost: i32 = 0;

    for mv in path {
        let side = cur.to_play;
        let is_ko_retake = matches!(mv, TraceMove::Play(p) if ko_ban == Some(*p));
        let next_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };
        match mv {
            TraceMove::Pass => {
                cur = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = None;
                retake_cost = next_retake_cost;
            }
            TraceMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, side, *p, ko_ban) {
                        Some(t) => t,
                        None => break,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    break;
                }
                cur = Problem {
                    board: nb,
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = next_ko_ban;
                retake_cost = next_retake_cost;
            }
        }
    }

    let side = cur.to_play;
    let policy = if side != defender {
        TracePolicy::MinForDefender
    } else {
        TracePolicy::MaxForDefender
    };
    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();
    let moves = enumerate_moves_for_problem(&cur, &config, ko_ban);
    let mut best: Option<LifeAnalysis> = None;
    let mut chosen: Option<TraceMove> = None;
    let mut rows = Vec::new();

    for mv in moves {
        let is_ko_retake = matches!(mv, rules::PlayoutMove::Play(p) if ko_ban == Some(p));
        let child_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };
        let sub = match mv {
            rules::PlayoutMove::Pass => {
                let mut child = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                analyze_target_life_rec(
                    &mut child,
                    defender,
                    &config,
                    None,
                    retake_cost,
                    &mut done_cache,
                    &mut in_progress,
                )?
            }
            rules::PlayoutMove::Play(p) => {
                let (nb, next_ko_ban) =
                    match rules::try_play_stone(&cur.board, side, p, ko_ban) {
                        Some(t) => t,
                        None => continue,
                    };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    let b = analyze_static_unconditional_life(&cur)?;
                    let h = analyze_static_heuristic(&cur)?;
                    dead_variant(&compose_from_benson_heuristic(&b, &h))
                } else {
                    let mut child = Problem {
                        board: nb,
                        to_play: side.opponent(),
                        target: cur.target,
                        max_region_points: cur.max_region_points,
                    };
                    analyze_target_life_rec(
                        &mut child,
                        defender,
                        &config,
                        next_ko_ban,
                        child_retake_cost,
                        &mut done_cache,
                        &mut in_progress,
                    )?
                }
            }
        };

        let before = best.as_ref().map(|b| b.status);
        let picked = if side != defender {
            pick_min_for_defender(best.clone(), sub.clone())
        } else {
            pick_max_for_defender(best.clone(), sub.clone())
        };
        let became_best = best.as_ref() != Some(&picked);
        if became_best {
            best = Some(picked.clone());
            chosen = Some(to_trace_move(mv));
        }
        let early_break = if side != defender {
            best.as_ref().is_some_and(|b| b.status == LifeStatus::Dead)
        } else {
            best.as_ref().is_some_and(|b| b.status == LifeStatus::Alive)
        };
        rows.push(TraceCandidateDebug {
            mv: to_trace_move(mv),
            status: sub.status,
            is_ko_retake,
            retake_cost_before: retake_cost,
            retake_cost_after: child_retake_cost,
            best_before: before,
            best_after: best.as_ref().map(|b| b.status).unwrap_or(sub.status),
            became_best,
            early_break,
        });
        if early_break {
            break;
        }
    }

    Ok(TraceDecisionDebug {
        to_play: side,
        policy,
        candidates: rows,
        chosen,
    })
}

/// Benson-alive → `Alive`. それ以外は設定に従う **交替ミニマックス**（守りは [`LifeStatus`] を
/// **Alive > Unsettled > Dead** で最大、攻めは最小）。合法手は **パス＋石**（石のみで target 取り → 即 [`Dead`]）。
///
/// 葉（`moves_left == 0`）はその局面の静的合成（Benson ＋ヒューリスティックの [`compose_from_benson_heuristic`]）のみ。
///
/// # 単純コウ
///
/// [`rules::try_play_stone`] に従い、**ちょうど 1 石だけを取った着手**のあとは、**取られた交点**を次手番の `ko_ban` とする。**パス**で子へは `ko_ban = None`（クリア）。
pub fn analyze_target_life_with_config(
    problem: &Problem,
    config: LifeSearchConfig,
) -> Result<LifeAnalysis, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;

    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();

    let mut problem_mut = problem.clone();
    analyze_target_life_rec(
        &mut problem_mut,
        defender,
        &config,
        None,
        0,
        &mut done_cache,
        &mut in_progress,
    )
}

pub fn analyze_target_life_with_config_trace(
    problem: &Problem,
    config: LifeSearchConfig,
) -> Result<LifeTraceAnalysis, ValidationError> {
    let defender = problem
        .board
        .cell(problem.target)
        .and_then(|c| c)
        .map(|s| s.color)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let mut done_cache: HashMap<LifeStateKey, LifeTtDone> = HashMap::new();
    let mut in_progress: HashMap<LifeStateKey, i32> = HashMap::new();
    let mut problem_mut = problem.clone();
    let analysis = analyze_target_life_rec(
        &mut problem_mut,
        defender,
        &config,
        None,
        0,
        &mut done_cache,
        &mut in_progress,
    )?;

    let mut pv = Vec::new();
    let mut cur = problem.clone();
    let mut ko_ban: Option<Point> = None;
    let mut retake_cost: i32 = 0;
    let mut guard: HashSet<(u64, Color, Option<Point>, Point, i32)> = HashSet::new();

    loop {
        let gk = (
            cur.board.fingerprint(),
            cur.to_play,
            ko_ban,
            cur.target,
            retake_cost,
        );
        if !guard.insert(gk) {
            return Ok(LifeTraceAnalysis {
                analysis,
                principal_variation: pv,
                end_reason: TraceEndReason::RepetitionGuard,
            });
        }

        let sk = LifeStateKey::new(&cur, ko_ban);
        let Some(done) = done_cache.get(&sk) else {
            return Ok(LifeTraceAnalysis {
                analysis,
                principal_variation: pv,
                end_reason: TraceEndReason::NoLegalMove,
            });
        };
        let Some(mv) = done.best_move else {
            let b = analyze_static_unconditional_life(&cur)?;
            let end_reason = if b.unconditional_alive {
                TraceEndReason::BensonAlive
            } else {
                TraceEndReason::NoLegalMove
            };
            return Ok(LifeTraceAnalysis {
                analysis,
                principal_variation: pv,
                end_reason,
            });
        };

        let side = cur.to_play;
        let is_ko_retake = matches!(mv, rules::PlayoutMove::Play(p) if ko_ban == Some(p));
        let next_retake_cost = if is_ko_retake {
            if side == defender {
                retake_cost + 1
            } else {
                retake_cost - 1
            }
        } else {
            retake_cost
        };

        pv.push(TraceStep {
            to_play: side,
            chosen_move: to_trace_move(mv),
            chosen_status: done.analysis.status,
            is_ko_retake,
            retake_cost_before: retake_cost,
            retake_cost_after: next_retake_cost,
        });

        match mv {
            rules::PlayoutMove::Pass => {
                cur = Problem {
                    board: cur.board.clone(),
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = None;
                retake_cost = next_retake_cost;
            }
            rules::PlayoutMove::Play(p) => {
                let Some((nb, next_ko_ban)) = rules::try_play_stone(&cur.board, side, p, ko_ban) else {
                    return Ok(LifeTraceAnalysis {
                        analysis,
                        principal_variation: pv,
                        end_reason: TraceEndReason::NoLegalMove,
                    });
                };
                if rules::is_target_captured(&nb, cur.target, defender) {
                    return Ok(LifeTraceAnalysis {
                        analysis,
                        principal_variation: pv,
                        end_reason: TraceEndReason::TargetCaptured,
                    });
                }
                cur = Problem {
                    board: nb,
                    to_play: side.opponent(),
                    target: cur.target,
                    max_region_points: cur.max_region_points,
                };
                ko_ban = next_ko_ban;
                retake_cost = next_retake_cost;
            }
        }
    }
}

fn to_trace_move(mv: rules::PlayoutMove) -> TraceMove {
    match mv {
        rules::PlayoutMove::Pass => TraceMove::Pass,
        rules::PlayoutMove::Play(p) => TraceMove::Play(p),
    }
}

/// 局面キー（探索状態の骨格）。
/// 局面キー。置換表は **これのみ**（`retake_cost` は含めない）でヒットさせ、探索速度を優先する。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct LifeStateKey {
    board_fp: u64,
    to_play: Color,
    ko_ban: Option<Point>,
    target: Point,
    max_region_points: usize,
}

impl LifeStateKey {
    fn new(problem: &Problem, ko_ban: Option<Point>) -> Self {
        Self {
            board_fp: problem.board.fingerprint(),
            to_play: problem.to_play,
            ko_ban,
            target: problem.target,
            max_region_points: problem.max_region_points,
        }
    }
}

fn analyze_target_life_rec(
    problem: &mut Problem,
    defender: Color,
    config: &LifeSearchConfig,
    ko_ban: Option<Point>,
    retake_cost: i32,
    done_cache: &mut HashMap<LifeStateKey, LifeTtDone>,
    in_progress: &mut HashMap<LifeStateKey, i32>,
) -> Result<LifeAnalysis, ValidationError> {
    let state_key = LifeStateKey::new(problem, ko_ban);
    if let Some(c) = in_progress.get(&state_key) {
        return collision_status(problem, defender, retake_cost.cmp(c));
    }
    if let Some(done) = done_cache.get(&state_key) {
        return Ok(done.analysis.clone());
    }
    in_progress.insert(state_key, retake_cost);

    let inner = (|| -> Result<(LifeAnalysis, Option<rules::PlayoutMove>), ValidationError> {
        let b = analyze_static_unconditional_life(problem)?;
        let h = analyze_static_heuristic(problem)?;
        let root = compose_from_benson_heuristic(&b, &h);

        if b.unconditional_alive {
            return Ok((root, None));
        }

        let moves = enumerate_moves_for_problem(problem, config, ko_ban);
        let side = problem.to_play;

        if side != defender {
            // Attacker: minimize defender outcome.
            let mut best: Option<LifeAnalysis> = None;
            let mut best_move: Option<rules::PlayoutMove> = None;
            for mv in moves {
                let sub = match mv {
                    rules::PlayoutMove::Pass => {
                        let saved_tp = problem.to_play;
                        problem.to_play = side.opponent();
                        let r = analyze_target_life_rec(
                            problem,
                            defender,
                            config,
                            None,
                            retake_cost,
                            done_cache,
                            in_progress,
                        )?;
                        problem.to_play = saved_tp;
                        r
                    }
                    rules::PlayoutMove::Play(p) => {
                        let is_ko_retake = ko_ban == Some(p);
                        let child_retake_cost = if is_ko_retake {
                            if side == defender {
                                retake_cost + 1
                            } else {
                                retake_cost - 1
                            }
                        } else {
                            retake_cost
                        };
                        let Some((delta, next_ko_ban)) =
                            rules::apply_play(&mut problem.board, side, p, ko_ban)
                        else {
                            continue;
                        };
                        let saved_tp = problem.to_play;
                        problem.to_play = side.opponent();
                        if rules::is_target_captured(&problem.board, problem.target, defender) {
                            rules::undo_play(&mut problem.board, &delta);
                            problem.to_play = saved_tp;
                            cap_for_attacker_ko_retake(dead_variant(&root), is_ko_retake)
                        } else {
                            let inner_r = analyze_target_life_rec(
                                problem,
                                defender,
                                config,
                                next_ko_ban,
                                child_retake_cost,
                                done_cache,
                                in_progress,
                            );
                            rules::undo_play(&mut problem.board, &delta);
                            problem.to_play = saved_tp;
                            cap_for_attacker_ko_retake(inner_r?, is_ko_retake)
                        }
                    }
                };
                let picked = pick_min_for_defender(best.clone(), sub.clone());
                if best.as_ref() != Some(&picked) {
                    best = Some(picked);
                    best_move = Some(mv);
                }
                // 攻めにとって最良は守りの Dead。これ以上悪化はないので兄弟手を読まない。
                if best.as_ref().expect("pick_min").status == LifeStatus::Dead {
                    break;
                }
            }
            let mut out = best.unwrap_or(root);
            if out.status == LifeStatus::Ko {
                let saved_tp = problem.to_play;
                problem.to_play = side.opponent();
                let defender_can_keep_ko_or_alive =
                    defender_non_pass_can_keep_ko_or_alive_after_attacker_pass(
                        problem,
                        defender,
                        config,
                        retake_cost,
                        done_cache,
                        in_progress,
                    )?;
                problem.to_play = saved_tp;
                if !defender_can_keep_ko_or_alive {
                    out = dead_variant(&out);
                }
            }
            return Ok((out, best_move));
        }

        // Defender: maximize defender outcome.
        let mut best: Option<LifeAnalysis> = None;
        let mut best_move: Option<rules::PlayoutMove> = None;
        let mut any_survivor = false;

        for mv in moves {
            let child_retake_cost = match mv {
                rules::PlayoutMove::Play(p) if ko_ban == Some(p) => retake_cost + 1,
                _ => retake_cost,
            };
            let sub = match mv {
                rules::PlayoutMove::Pass => {
                    if rules::is_target_captured(&problem.board, problem.target, defender) {
                        continue;
                    }
                    any_survivor = true;
                    let saved_tp = problem.to_play;
                    problem.to_play = side.opponent();
                    let r = analyze_target_life_rec(
                        problem,
                        defender,
                        config,
                        None,
                        child_retake_cost,
                        done_cache,
                        in_progress,
                    );
                    problem.to_play = saved_tp;
                    cap_for_defender_ko_retake(r?, false)
                }
                rules::PlayoutMove::Play(p) => {
                    let Some((delta, next_ko_ban)) =
                        rules::apply_play(&mut problem.board, side, p, ko_ban)
                    else {
                        continue;
                    };
                    let saved_tp = problem.to_play;
                    problem.to_play = side.opponent();
                    if rules::is_target_captured(&problem.board, problem.target, defender) {
                        rules::undo_play(&mut problem.board, &delta);
                        problem.to_play = saved_tp;
                        continue;
                    }
                    any_survivor = true;
                    let r = analyze_target_life_rec(
                        problem,
                        defender,
                        config,
                        next_ko_ban,
                        child_retake_cost,
                        done_cache,
                        in_progress,
                    );
                    rules::undo_play(&mut problem.board, &delta);
                    problem.to_play = saved_tp;
                    cap_for_defender_ko_retake(r?, ko_ban == Some(p))
                }
            };
            let picked = pick_max_for_defender(best.clone(), sub.clone());
            if best.as_ref() != Some(&picked) {
                best = Some(picked);
                best_move = Some(mv);
            }
            // 守りにとって最良は Alive。これ以上良くならないので兄弟手を読まない。
            if best.as_ref().expect("pick_max").status == LifeStatus::Alive {
                break;
            }
        }

        if !any_survivor {
            return Ok((dead_variant(&root), None));
        }

        Ok((
            best.expect("defender: pass is always a non-capture branch"),
            best_move,
        ))
    })();

    match inner {
        Ok((out, best_move)) => {
            in_progress.remove(&state_key);
            done_cache.insert(
                state_key,
                LifeTtDone {
                    analysis: out.clone(),
                    best_move,
                },
            );
            Ok(out)
        }
        Err(e) => {
            in_progress.remove(&state_key);
            Err(e)
        }
    }
}

fn defender_non_pass_can_keep_ko_or_alive_after_attacker_pass(
    pass_child: &mut Problem,
    defender: Color,
    config: &LifeSearchConfig,
    retake_cost: i32,
    done_cache: &mut HashMap<LifeStateKey, LifeTtDone>,
    in_progress: &mut HashMap<LifeStateKey, i32>,
) -> Result<bool, ValidationError> {
    let defender_moves = enumerate_moves_for_problem(pass_child, config, None);
    for mv in defender_moves {
        let p = match mv {
            rules::PlayoutMove::Pass => continue,
            rules::PlayoutMove::Play(p) => p,
        };
        let Some((delta, next_ko_ban)) =
            rules::apply_play(&mut pass_child.board, pass_child.to_play, p, None)
        else {
            continue;
        };
        if rules::is_target_captured(&pass_child.board, pass_child.target, defender) {
            rules::undo_play(&mut pass_child.board, &delta);
            continue;
        }
        let saved_tp = pass_child.to_play;
        pass_child.to_play = pass_child.to_play.opponent();
        let sub = analyze_target_life_rec(
            pass_child,
            defender,
            config,
            next_ko_ban,
            retake_cost,
            done_cache,
            in_progress,
        );
        rules::undo_play(&mut pass_child.board, &delta);
        pass_child.to_play = saved_tp;
        let sub = cap_for_defender_ko_retake(sub?, false);
        if matches!(sub.status, LifeStatus::Ko | LifeStatus::Alive) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Clone, Debug)]
struct LifeTtDone {
    analysis: LifeAnalysis,
    best_move: Option<rules::PlayoutMove>,
}

fn collision_status(
    problem: &Problem,
    _defender: Color,
    ord: Ordering,
) -> Result<LifeAnalysis, ValidationError> {
    let b = analyze_static_unconditional_life(problem)?;
    let h = analyze_static_heuristic(problem)?;
    let mut r = compose_from_benson_heuristic(&b, &h);
    r.status = match ord {
        Ordering::Equal => LifeStatus::Ko,
        Ordering::Greater => LifeStatus::Dead,
        Ordering::Less => LifeStatus::Alive,
    };
    r.unconditional_alive = false;
    Ok(r)
}

fn enumerate_moves_for_problem(
    problem: &Problem,
    config: &LifeSearchConfig,
    ko_ban: Option<Point>,
) -> Vec<rules::PlayoutMove> {
    if config.restrict_moves_to_derived_region {
        if let Ok(region) = derive_region(problem) {
            return rules::enumerate_moves_in_derived_region(
                &problem.board,
                problem.to_play,
                ko_ban,
                &region.points,
            );
        }
    }
    rules::enumerate_moves(&problem.board, problem.to_play, ko_ban)
}

fn defender_value(s: LifeStatus) -> u8 {
    match s {
        LifeStatus::Dead => 0,
        LifeStatus::Unsettled => 1,
        LifeStatus::Ko => 2,
        LifeStatus::Alive => 3,
    }
}

fn pick_max_for_defender(prev: Option<LifeAnalysis>, sub: LifeAnalysis) -> LifeAnalysis {
    match prev {
        None => sub,
        Some(p) => {
            let vp = defender_value(p.status);
            let vs = defender_value(sub.status);
            if vs > vp {
                sub
            } else if vs < vp {
                p
            } else {
                tie_break_max(p, sub)
            }
        }
    }
}

fn pick_min_for_defender(prev: Option<LifeAnalysis>, sub: LifeAnalysis) -> LifeAnalysis {
    match prev {
        None => sub,
        Some(p) => {
            let vp = defender_value(p.status);
            let vs = defender_value(sub.status);
            if vs < vp {
                sub
            } else if vs > vp {
                p
            } else {
                tie_break_min(p, sub)
            }
        }
    }
}

/// 同値なら守りに有利な方（Alive は vital / heuristic で上乗せ）。
fn tie_break_max(p: LifeAnalysis, sub: LifeAnalysis) -> LifeAnalysis {
    match sub.status {
        LifeStatus::Alive if p.status == LifeStatus::Alive => pick_better_alive(Some(p), sub),
        _ if sub.heuristic_eyes > p.heuristic_eyes => sub,
        _ if sub.heuristic_eyes < p.heuristic_eyes => p,
        _ => p,
    }
}

/// 同値なら守りに不利な方を攻めが選ぶ。
fn tie_break_min(p: LifeAnalysis, sub: LifeAnalysis) -> LifeAnalysis {
    match (p.status, sub.status) {
        (LifeStatus::Alive, LifeStatus::Alive) => worse_alive_for_defender(p, sub),
        _ => match sub.heuristic_eyes.cmp(&p.heuristic_eyes) {
            Ordering::Less => sub,
            Ordering::Greater => p,
            Ordering::Equal => sub,
        },
    }
}

/// どちらも Alive のとき、守りにとって弱い方（vital 少 → heuristic 少）。
fn worse_alive_for_defender(p: LifeAnalysis, sub: LifeAnalysis) -> LifeAnalysis {
    match p.benson_vital_regions.cmp(&sub.benson_vital_regions) {
        Ordering::Less => p,
        Ordering::Greater => sub,
        Ordering::Equal => {
            if p.heuristic_eyes <= sub.heuristic_eyes {
                p
            } else {
                sub
            }
        }
    }
}

fn compose_from_benson_heuristic(b: &BensonAnalysis, h: &StaticHeuristicAnalysis) -> LifeAnalysis {
    let (status, eyes) = if b.unconditional_alive {
        (LifeStatus::Alive, b.vital_region_count)
    } else {
        (h.status, h.apparent_eye_regions)
    };
    LifeAnalysis {
        status,
        unconditional_alive: b.unconditional_alive,
        chain_size: b.chain_size,
        liberties: b.liberties,
        eyes,
        benson_vital_regions: b.vital_region_count,
        heuristic_eyes: h.apparent_eye_regions,
    }
}

fn dead_variant(root: &LifeAnalysis) -> LifeAnalysis {
    LifeAnalysis {
        status: LifeStatus::Dead,
        unconditional_alive: false,
        chain_size: root.chain_size,
        liberties: root.liberties,
        eyes: root.heuristic_eyes,
        benson_vital_regions: 0,
        heuristic_eyes: root.heuristic_eyes,
    }
}

fn cap_for_attacker_ko_retake(
    mut r: LifeAnalysis,
    is_ko_retake: bool,
) -> LifeAnalysis {
    if is_ko_retake && (r.status == LifeStatus::Dead || r.status == LifeStatus::Ko) {
        r.status = LifeStatus::Ko;
    }
    r
}

fn cap_for_defender_ko_retake(
    mut r: LifeAnalysis,
    is_ko_retake: bool,
) -> LifeAnalysis {
    if is_ko_retake && (r.status == LifeStatus::Alive || r.status == LifeStatus::Ko) {
        r.status = LifeStatus::Ko;
    }
    r
}

fn pick_better_alive(a: Option<LifeAnalysis>, b: LifeAnalysis) -> LifeAnalysis {
    match a {
        None => b,
        Some(prev) => {
            if b.benson_vital_regions > prev.benson_vital_regions
                || (b.benson_vital_regions == prev.benson_vital_regions
                    && b.heuristic_eyes > prev.heuristic_eyes)
            {
                b
            } else {
                prev
            }
        }
    }
}

fn target_chain(problem: &Problem) -> Result<(Color, HashSet<Point>), ValidationError> {
    let board = &problem.board;
    let target = problem.target;
    let target_stone = board
        .cell(target)
        .and_then(|c| c)
        .ok_or(ValidationError::TargetOnEmpty)?;
    let color = target_stone.color;
    let chain = collect_chain(board, target, color);
    Ok((color, chain))
}

fn collect_chain(board: &Board, start: Point, color: Color) -> HashSet<Point> {
    let mut chain = HashSet::new();
    let mut q = VecDeque::new();
    chain.insert(start);
    q.push_back(start);

    while let Some(p) = q.pop_front() {
        for n in p.neighbors() {
            if !board.in_bounds(n) || chain.contains(&n) {
                continue;
            }
            if board.cell(n).and_then(|c| c).map(|s| s.color) == Some(color) {
                chain.insert(n);
                q.push_back(n);
            }
        }
    }

    chain
}

fn collect_all_chains(board: &Board, color: Color) -> Vec<HashSet<Point>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for y in 0..board.size {
        for x in 0..board.size {
            let p = Point::new(x, y);
            if seen.contains(&p) {
                continue;
            }
            if board.cell(p).and_then(|c| c).map(|s| s.color) != Some(color) {
                continue;
            }
            let c = collect_chain(board, p, color);
            for q in &c {
                seen.insert(*q);
            }
            out.push(c);
        }
    }
    out
}

pub(super) fn analyze_by_benson(
    board: &Board,
    target: Point,
    color: Color,
    target_liberties: &HashSet<Point>,
) -> (bool, usize) {
    if !has_two_vital_region_candidates(board, color, target_liberties) {
        return (false, 0);
    }
    let all_chains = collect_all_chains(board, color);
    let all_regions = collect_enclosed_regions(board, color);
    let chain_id_by_point = build_chain_id_by_point(&all_chains);
    let mut alive_chain_ids: HashSet<usize> = (0..all_chains.len()).collect();
    let mut region_ids: HashSet<usize> = (0..all_regions.len()).collect();

    let mut changed = true;
    while changed {
        changed = false;

        let mut next_regions = HashSet::new();
        for &rid in &region_ids {
            if region_is_surrounded_by_alive_chains(
                board,
                &all_regions[rid],
                &alive_chain_ids,
                &chain_id_by_point,
            ) {
                next_regions.insert(rid);
            }
        }
        if next_regions.len() != region_ids.len() {
            region_ids = next_regions;
            changed = true;
        }

        let mut next_alive = HashSet::new();
        for &cid in &alive_chain_ids {
            let vital = region_ids
                .iter()
                .filter(|&&rid| region_is_vital_for_chain(&all_regions[rid], &all_chains[cid]))
                .count();
            if vital >= 2 {
                next_alive.insert(cid);
            }
        }
        if next_alive.len() != alive_chain_ids.len() {
            alive_chain_ids = next_alive;
            changed = true;
        }
    }

    let Some(target_cid) = all_chains.iter().position(|c| c.contains(&target)) else {
        return (false, 0);
    };
    if !alive_chain_ids.contains(&target_cid) {
        return (false, 0);
    }
    let eye_count = region_ids
        .iter()
        .filter(|&&rid| region_is_vital_for_chain(&all_regions[rid], &all_chains[target_cid]))
        .count();
    (true, eye_count)
}

fn has_two_vital_region_candidates(
    board: &Board,
    color: Color,
    liberties: &HashSet<Point>,
) -> bool {
    if liberties.len() < 2 {
        return false;
    }
    let mut seen = HashSet::new();
    let mut pending = Vec::new();
    let mut candidates = 0;
    // A vital empty region consists entirely of liberties of this chain.
    // A component of liberties that opens onto other empties cannot be vital.
    for &start in liberties {
        if !seen.insert(start) {
            continue;
        }
        let mut enclosed = true;
        pending.push(start);
        while let Some(point) = pending.pop() {
            for neighbor in point.neighbors() {
                match board.cell(neighbor) {
                    Some(None) if liberties.contains(&neighbor) => {
                        if seen.insert(neighbor) {
                            pending.push(neighbor);
                        }
                    }
                    Some(None) => enclosed = false,
                    Some(Some(stone)) if stone.color != color => enclosed = false,
                    _ => {}
                }
            }
        }
        if enclosed {
            candidates += 1;
            if candidates == 2 {
                return true;
            }
        }
    }
    false
}

fn build_chain_id_by_point(chains: &[HashSet<Point>]) -> HashMap<Point, usize> {
    let mut out = HashMap::new();
    for (cid, chain) in chains.iter().enumerate() {
        for &p in chain {
            out.insert(p, cid);
        }
    }
    out
}

fn region_is_surrounded_by_alive_chains(
    board: &Board,
    region: &HashSet<Point>,
    alive_chain_ids: &HashSet<usize>,
    chain_id_by_point: &HashMap<Point, usize>,
) -> bool {
    let mut touches_alive = false;
    for &p in region {
        for n in p.neighbors() {
            if !board.in_bounds(n) || region.contains(&n) {
                continue;
            }
            match board.cell(n).and_then(|c| c) {
                None => {}
                Some(_) => {
                    let Some(cid) = chain_id_by_point.get(&n) else {
                        return false;
                    };
                    if !alive_chain_ids.contains(cid) {
                        return false;
                    }
                    touches_alive = true;
                }
            }
        }
    }
    touches_alive
}

fn collect_liberties(board: &Board, chain: &HashSet<Point>) -> HashSet<Point> {
    let mut libs = HashSet::new();
    for &p in chain {
        for n in p.neighbors() {
            if !board.in_bounds(n) {
                continue;
            }
            if board.cell(n) == Some(None) {
                libs.insert(n);
            }
        }
    }
    libs
}

fn count_true_eye_regions(board: &Board, chain: &HashSet<Point>, color: Color) -> usize {
    let liberties = collect_liberties(board, chain);
    let mut seen = HashSet::new();
    let mut eyes = 0usize;

    for &lib in &liberties {
        if seen.contains(&lib) {
            continue;
        }
        let region = collect_empty_region(board, lib, &mut seen);
        if is_true_eye_region(board, chain, color, &region) {
            eyes += 1;
        }
    }

    eyes
}

fn collect_enclosed_regions(board: &Board, color: Color) -> Vec<HashSet<Point>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for y in 0..board.size {
        for x in 0..board.size {
            let p = Point::new(x, y);
            if seen.contains(&p) || board.cell(p) != Some(None) {
                continue;
            }
            let region: HashSet<Point> = collect_empty_region(board, p, &mut seen);
            if is_enclosed_by_color(board, &region, color) {
                out.push(region);
            }
        }
    }
    out
}

/// True if the empty region is surrounded only by **in-bounds** empties, same-color stones, or **盤外**
/// (盤外は壁としてよい — 隅・辺の眼も Benson の囲み候補に入る)。
fn is_enclosed_by_color(board: &Board, region: &HashSet<Point>, color: Color) -> bool {
    for &p in region {
        for n in p.neighbors() {
            if !board.in_bounds(n) {
                continue;
            }
            match board.cell(n).and_then(|c| c) {
                None => {}
                Some(s) if s.color == color => {}
                Some(_) => return false,
            }
        }
    }
    true
}

fn region_is_vital_for_chain(region: &HashSet<Point>, chain: &HashSet<Point>) -> bool {
    region
        .iter()
        .all(|point| point.neighbors().into_iter().any(|neighbor| chain.contains(&neighbor)))
}

fn collect_empty_region(board: &Board, start: Point, seen: &mut HashSet<Point>) -> HashSet<Point> {
    let mut region = HashSet::new();
    let mut q = VecDeque::new();

    seen.insert(start);
    region.insert(start);
    q.push_back(start);

    while let Some(p) = q.pop_front() {
        for n in p.neighbors() {
            if !board.in_bounds(n) || seen.contains(&n) {
                continue;
            }
            if board.cell(n) == Some(None) {
                seen.insert(n);
                region.insert(n);
                q.push_back(n);
            }
        }
    }

    region
}

fn is_true_eye_region(
    board: &Board,
    chain: &HashSet<Point>,
    color: Color,
    region: &HashSet<Point>,
) -> bool {
    let mut touches_chain = false;
    for &p in region {
        for n in p.neighbors() {
            if !board.in_bounds(n) {
                continue;
            }
            match board.cell(n).and_then(|c| c) {
                None => {}
                Some(s) if s.color == color => {
                    if chain.contains(&n) {
                        touches_chain = true;
                    }
                }
                Some(_) => return false,
            }
        }
    }
    touches_chain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Board, Stone};

    fn b() -> Stone {
        Stone {
            color: Color::Black,
            fixed: false,
        }
    }

    fn w() -> Stone {
        Stone {
            color: Color::White,
            fixed: false,
        }
    }

    #[test]
    fn alive_with_two_eyes() {
        let mut board = Board::new(5);
        for p in [
            Point::new(0, 0),
            Point::new(1, 0),
            Point::new(2, 0),
            Point::new(0, 1),
            Point::new(2, 1),
            Point::new(0, 2),
            Point::new(1, 2),
            Point::new(2, 2),
        ] {
            board.set(p, Some(b()));
        }
        for p in [Point::new(1, 1), Point::new(4, 4)] {
            board.set(p, None);
        }
        board.set(Point::new(3, 3), Some(b()));
        board.set(Point::new(4, 3), Some(b()));
        board.set(Point::new(3, 4), Some(b()));

        board.set(Point::new(1, 3), Some(b()));
        board.set(Point::new(0, 3), Some(b()));
        board.set(Point::new(2, 3), Some(b()));
        board.set(Point::new(1, 4), Some(b()));
        board.set(Point::new(1, 3), None);

        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(0, 0),
            max_region_points: 100,
        };

        let ben = analyze_static_unconditional_life(&problem).unwrap();
        assert!(ben.unconditional_alive);
        assert!(ben.vital_region_count >= 2);

        let a = analyze_target_life(&problem).unwrap();
        assert_eq!(a.status, LifeStatus::Alive);
        assert!(a.unconditional_alive);
        assert!(a.eyes >= 2);
        assert_eq!(a.benson_vital_regions, ben.vital_region_count);
    }

    #[test]
    fn depth_config_does_not_limit_search_anymore() {
        let mut board = Board::new(3);
        board.set(Point::new(1, 1), Some(b()));
        board.set(Point::new(1, 0), Some(w()));
        board.set(Point::new(2, 1), Some(w()));
        board.set(Point::new(1, 2), Some(w()));
        let problem = Problem {
            board,
            to_play: Color::White,
            target: Point::new(1, 1),
            max_region_points: 100,
        };
        let a = analyze_target_life_with_config(
            &problem,
            super::LifeSearchConfig::default(),
        )
        .unwrap();
        assert_eq!(a.status, LifeStatus::Dead);
    }

    #[test]
    fn attacker_captures_target_in_one_move_is_dead() {
        let mut board = Board::new(3);
        board.set(Point::new(1, 1), Some(b()));
        board.set(Point::new(1, 0), Some(w()));
        board.set(Point::new(2, 1), Some(w()));
        board.set(Point::new(1, 2), Some(w()));
        // Black only liberty at (0,1); White captures by playing there.
        let problem = Problem {
            board,
            to_play: Color::White,
            target: Point::new(1, 1),
            max_region_points: 100,
        };
        let a = analyze_target_life(&problem).unwrap();
        assert_eq!(a.status, LifeStatus::Dead);
    }

    #[test]
    fn no_eye_heuristic_eventually_dead_with_unbounded_search() {
        let mut board = Board::new(3);
        board.set(Point::new(1, 1), Some(b()));
        board.set(Point::new(1, 0), Some(w()));
        board.set(Point::new(0, 1), Some(w()));
        board.set(Point::new(2, 1), Some(w()));
        board.set(Point::new(1, 2), Some(w()));

        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(1, 1),
            max_region_points: 100,
        };

        let h = analyze_static_heuristic(&problem).unwrap();
        assert_eq!(h.status, LifeStatus::Unsettled);
        assert_eq!(h.apparent_eye_regions, 0);

        // 深さ制限を使わないため、この形は最終的に Dead まで読む。
        let a = analyze_target_life_with_config(
            &problem,
            LifeSearchConfig::default(),
        )
        .unwrap();
        assert_eq!(a.status, LifeStatus::Dead);
        assert!(!a.unconditional_alive);
        assert_eq!(a.eyes, 0);
        assert_eq!(a.heuristic_eyes, 0);
    }

    #[test]
    fn unsettled_with_one_eye() {
        let mut board = Board::new(5);
        for p in [
            Point::new(1, 1),
            Point::new(2, 1),
            Point::new(3, 1),
            Point::new(1, 2),
            Point::new(3, 2),
            Point::new(1, 3),
            Point::new(2, 3),
            Point::new(3, 3),
        ] {
            board.set(p, Some(b()));
        }
        for p in [
            Point::new(0, 1),
            Point::new(0, 2),
            Point::new(0, 3),
            Point::new(1, 0),
            Point::new(2, 0),
            Point::new(3, 0),
            Point::new(4, 1),
            Point::new(4, 2),
            Point::new(4, 3),
            Point::new(1, 4),
            Point::new(2, 4),
            Point::new(3, 4),
        ] {
            board.set(p, Some(w()));
        }

        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(1, 1),
            max_region_points: 100,
        };

        assert!(
            !analyze_static_unconditional_life(&problem)
                .unwrap()
                .unconditional_alive
        );
        let h = analyze_static_heuristic(&problem).unwrap();
        assert_eq!(h.apparent_eye_regions, 1);
        assert_eq!(h.status, LifeStatus::Unsettled);

        let a = analyze_target_life_with_config(
            &problem,
            LifeSearchConfig::default(),
        )
        .unwrap();
        assert_eq!(a.status, LifeStatus::Dead);
        assert!(!a.unconditional_alive);
    }

    /// 盤外を壁とみなす Benson では、辺沿いの空きも「囲まれた領域」になり得る。
    #[test]
    fn edge_counts_as_wall_for_benson_enclosure() {
        let mut board = Board::new(5);
        for p in [
            Point::new(1, 0),
            Point::new(0, 1),
            Point::new(1, 1),
            Point::new(2, 1),
            Point::new(0, 2),
            Point::new(2, 2),
            Point::new(0, 3),
            Point::new(1, 3),
            Point::new(2, 3),
        ] {
            board.set(p, Some(b()));
        }
        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(0, 1),
            max_region_points: 100,
        };
        let a = analyze_target_life(&problem).unwrap();
        assert!(a.unconditional_alive);
        assert_eq!(a.status, LifeStatus::Alive);
    }

    #[test]
    fn open_exterior_is_not_a_second_vital_region() {
        let target = Point::new(1, 1);
        let mut board = Board::new(3);
        for (x, y) in [(0, 1), (1, 0), (1, 1)] {
            board.set(Point::new(x, y), Some(b()));
        }
        let problem = Problem {
            board,
            to_play: Color::White,
            target,
            max_region_points: 9,
        };
        assert!(
            !analyze_static_unconditional_life(&problem)
                .unwrap()
                .unconditional_alive
        );

        let mut board = problem.board;
        // With Black passing, White can fill the outside liberties while
        // keeping the opposite corner empty, then capture at the eye.
        for (x, y) in [(2, 0), (2, 1), (0, 2), (1, 2), (0, 0)] {
            rules::apply_play_without_ko(&mut board, Color::White, Point::new(x, y)).unwrap();
        }
        assert_eq!(board.cell(target), Some(None));
    }

    #[test]
    fn false_eye_rejected_by_opponent_touch() {
        let mut board = Board::new(5);
        for p in [
            Point::new(1, 1),
            Point::new(2, 1),
            Point::new(3, 1),
            Point::new(1, 2),
            Point::new(3, 2),
            Point::new(1, 3),
            Point::new(2, 3),
            Point::new(3, 3),
        ] {
            board.set(p, Some(b()));
        }
        board.set(Point::new(4, 2), Some(w()));
        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(1, 1),
            max_region_points: 100,
        };
        let a = analyze_target_life_with_config(
            &problem,
            LifeSearchConfig::default(),
        )
        .unwrap();
        assert!(!a.unconditional_alive);
        assert_eq!(a.heuristic_eyes, 0);
        assert_eq!(a.status, LifeStatus::Alive);
    }

    #[test]
    fn composite_matches_layered_fields() {
        let mut board = Board::new(3);
        board.set(Point::new(1, 1), Some(b()));
        board.set(Point::new(1, 0), Some(w()));
        board.set(Point::new(0, 1), Some(w()));
        board.set(Point::new(2, 1), Some(w()));
        board.set(Point::new(1, 2), Some(w()));
        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(1, 1),
            max_region_points: 100,
        };
        let b = analyze_static_unconditional_life(&problem).unwrap();
        let h = analyze_static_heuristic(&problem).unwrap();
        let c = analyze_target_life(&problem).unwrap();
        assert_eq!(c.benson_vital_regions, b.vital_region_count);
        assert_eq!(c.heuristic_eyes, h.apparent_eye_regions);
        assert_eq!(c.unconditional_alive, b.unconditional_alive);
    }
}
