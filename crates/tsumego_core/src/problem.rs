//! Problem: board + side to play + target point + max region size.
//!
//! SGF／バリデーションの **入力契約**。着手ルールや探索用の盤面だけが必要な場合は
//! [`crate::PlayState`] へ [`std::convert::TryFrom`] による変換を使う（[`crate::play_state`]）。

use crate::types::{Board, Color, Point};

/// Loaded problem from SGF (board with stones and fixed flags, target, to_play).
#[derive(Clone)]
pub struct Problem {
    pub board: Board,
    pub to_play: Color,
    pub target: Point,
    pub max_region_points: usize,
}
