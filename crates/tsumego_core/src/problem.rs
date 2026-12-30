use crate::types::{Board, Color, Point};

/// Initial stones, side to play and ordered representatives of defending chains.
#[derive(Clone)]
pub struct Problem {
    pub board: Board,
    pub to_play: Color,
    pub targets: Vec<Point>,
}
