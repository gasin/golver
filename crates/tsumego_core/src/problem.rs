use crate::types::{Board, Color, Point};

/// Loaded problem from SGF (board with stones and fixed flags, target, to_play).
#[derive(Clone)]
pub struct Problem {
    pub board: Board,
    pub to_play: Color,
    pub target: Point,
}
