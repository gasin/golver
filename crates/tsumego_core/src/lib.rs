//! Go board types and the tsumego-spec solver.

/// Application release, independent of the rules used for evaluation.
pub const GOLVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod display;
pub mod problem;
pub mod solver;
pub mod types;
pub mod validation_error;

pub use display::{format_board, format_problem};
pub use problem::Problem;
pub use types::{Board, Color, Point, Stone};
pub use validation_error::ValidationError;
