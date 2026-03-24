//! Tsumego core: board, problem, region derivation, validation, and solver (static life/death).
//!
//! # Modules
//!
//! - [`validate`]: [`validate::validate_v1`] — region derivation from problem constraints only.
//! - [`solver`]: life/death analysis ([`solver::LifeDeathAnalysis`], [`solver::static_life`]).

pub mod solver;
pub mod validate;

pub mod display;
pub mod play_state;
pub mod problem;
pub mod region;
pub mod types;
pub mod validation_error;

pub use display::{format_board, format_problem};
pub use play_state::{play_state_from_problem, PlayState};
pub use problem::Problem;
pub use region::{derive_region, Region, ValidatedV1};
pub use types::{Board, Color, Point, Stone};
pub use validation_error::ValidationError;

// Ergonomic re-exports (full paths: `tsumego_core::validate::`, `tsumego_core::solver::`).
pub use solver::{
    analyze_static_heuristic, analyze_static_unconditional_life, analyze_target_life,
    analyze_target_life_cache_snapshot, analyze_target_life_candidates_after_forced_path,
    analyze_target_life_decision_after_forced_path, analyze_target_life_exhaustive_debug, analyze_target_life_trace,
    analyze_target_life_trace_candidates_at, analyze_target_life_with_config,
    analyze_target_life_with_config_trace, BensonAnalysis, CacheEntryDebug, ExhaustiveDebugReport,
    LifeAnalysis, LifeDeathAnalysis, LifeSearchConfig, LifeStatus, LifeTraceAnalysis,
    StaticHeuristicAnalysis, StaticSolver, TraceCandidate, TraceCandidateDebug, TraceDecisionDebug,
    TraceEndReason, TraceMove, TracePolicy, TraceStep,
};
pub use validate::validate_v1;
