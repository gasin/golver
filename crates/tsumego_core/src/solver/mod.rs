//! Life/death analysis and (future) move search.
//!
//! **Not** part of [`crate::validate::validate_v1`]: that only derives the problem region.
//!
//! # Interface
//!
//! - [`LifeDeathAnalysis`]: trait for target-string life classification (today [`StaticSolver`] only).
//! - [`static_life`]: lower-level functions for Benson vs heuristic separately.
//! - [`rules`]: move/capture/suicide for 1-ply search (internal).

pub mod game_model;
pub mod local_game;
pub mod move_ranker;
pub mod rules;
pub mod static_life;
mod spec_engine;
pub mod tsumego_spec;
mod terminal_proofs;

pub use static_life::{
    analyze_static_heuristic, analyze_static_unconditional_life, analyze_target_life,
    analyze_target_life_cache_snapshot, analyze_target_life_candidates_after_forced_path, analyze_target_life_trace,
    analyze_target_life_decision_after_forced_path,
    analyze_target_life_exhaustive_debug,
    analyze_target_life_trace_candidates_at, analyze_target_life_with_config,
    analyze_target_life_with_config_trace, BensonAnalysis, CacheEntryDebug, LifeAnalysis, LifeSearchConfig,
    ExhaustiveDebugReport, LifeStatus, LifeTraceAnalysis, StaticHeuristicAnalysis, TraceCandidate, TraceCandidateDebug,
    TraceDecisionDebug, TraceEndReason, TraceMove, TracePolicy, TraceStep,
};

use crate::{Problem, ValidationError};

/// Benson unconditional life → [`LifeStatus::Alive`]; else alternating search (configured by [`LifeSearchConfig`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct StaticSolver;

impl StaticSolver {
    pub const fn new() -> Self {
        Self
    }

    /// Composite target life (same as [`static_life::analyze_target_life`], default search config).
    pub fn analyze_life(self, problem: &Problem) -> Result<LifeAnalysis, ValidationError> {
        static_life::analyze_target_life(problem)
    }

    pub fn analyze_life_with_config(
        self,
        problem: &Problem,
        config: LifeSearchConfig,
    ) -> Result<LifeAnalysis, ValidationError> {
        static_life::analyze_target_life_with_config(problem, config)
    }
}

/// Contract for life/death classification of the target chain **without** full-board search (yet).
pub trait LifeDeathAnalysis {
    fn analyze_life(&self, problem: &Problem) -> Result<LifeAnalysis, ValidationError>;
}

impl LifeDeathAnalysis for StaticSolver {
    fn analyze_life(&self, problem: &Problem) -> Result<LifeAnalysis, ValidationError> {
        static_life::analyze_target_life_with_config(problem, LifeSearchConfig::default())
    }
}
