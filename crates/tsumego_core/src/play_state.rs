//! Playable position for rules and search (P0 domain boundary).
//!
//! # `Problem` vs `PlayState`
//!
//! - [`crate::Problem`]: **入力契約**（SGF 由来）。`target`, `max_region_points` など検証・UI 用メタを含む。
//! - [`PlayState`]: **着手・コウ・取り**などルール層／探索が見る盤面のスナップショット。SGF やファイル名を知らない。
//!
//! # 固定石（`Stone.fixed`）
//!
//! 盤上の表現は [`crate::Board`] をそのまま共有する。`fixed == true` の石は、将来の合法手・取りルール実装において
//! **取れない／動かせない**ものとして扱う（詳細は着手実装時に ADR で固定する）。
//!
//! 変換は [`TryFrom<&Problem>`] または [`play_state_from_problem`] の **このモジュールだけ**を経由させる。

use std::convert::TryFrom;

use crate::problem::Problem;
use crate::types::{Board, Color, Point};
use crate::ValidationError;

/// 対局ルール・探索が参照する盤面状態（詰碁メタデータなし）。
///
/// `ko` は将来の着手実装用。現状は常に `None` で構築される。
#[derive(Clone, Debug)]
pub struct PlayState {
    pub board: Board,
    pub to_play: Color,
    pub ko: Option<Point>,
}

impl PlayState {
    /// `Problem` から変換（[`TryFrom`] と同じ検証）。
    pub fn try_from_problem(problem: &Problem) -> Result<Self, ValidationError> {
        problem.try_into()
    }
}

impl TryFrom<&Problem> for PlayState {
    type Error = ValidationError;

    fn try_from(problem: &Problem) -> Result<Self, Self::Error> {
        let target = problem.target;
        match problem.board.cell(target) {
            None => Err(ValidationError::InvalidCoordinate(format!(
                "target ({},{}) out of bounds",
                target.x, target.y
            ))),
            Some(None) => Err(ValidationError::TargetOnEmpty),
            Some(Some(_)) => Ok(PlayState {
                board: problem.board.clone(),
                to_play: problem.to_play,
                ko: None,
            }),
        }
    }
}

/// [`PlayState::try_from_problem`] の関数形エイリアス。
pub fn play_state_from_problem(problem: &Problem) -> Result<PlayState, ValidationError> {
    PlayState::try_from_problem(problem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Stone;

    #[test]
    fn from_problem_ok() {
        let mut board = Board::new(5);
        board.set(
            Point::new(2, 2),
            Some(Stone {
                color: Color::Black,
                fixed: false,
            }),
        );
        let problem = Problem {
            board,
            to_play: Color::White,
            target: Point::new(2, 2),
            max_region_points: 10,
        };
        let ps = PlayState::try_from_problem(&problem).unwrap();
        assert_eq!(ps.to_play, Color::White);
        assert!(ps.ko.is_none());
        assert_eq!(
            ps.board
                .cell(Point::new(2, 2))
                .and_then(|c| c)
                .unwrap()
                .color,
            Color::Black
        );
    }

    #[test]
    fn from_problem_target_empty_fails() {
        let board = Board::new(5);
        let problem = Problem {
            board,
            to_play: Color::Black,
            target: Point::new(0, 0),
            max_region_points: 10,
        };
        assert!(matches!(
            PlayState::try_from_problem(&problem),
            Err(ValidationError::TargetOnEmpty)
        ));
    }
}
