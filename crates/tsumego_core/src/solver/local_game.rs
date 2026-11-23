//! Connects the history-based game model to a Go board with a single target chain.

use std::collections::HashSet;

use thiserror::Error;

use super::game_model::{self, BoardResult, Game, Position, Resources, Side, SolveError, Value};
use super::rules::{apply_play_without_ko, collect_chain, collect_liberties};
use crate::{Board, Color, Point, Problem, ValidationError};

pub const DEFAULT_MOVE_BUDGET: usize = 1_000;

#[derive(Debug, Error)]
pub enum LocalInputError {
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error("duplicate move point: {0:?}")]
    DuplicateMovePoint(Point),
    #[error("initial chain at {0:?} has no liberties")]
    InitialChainWithoutLiberties(Point),
}

impl LocalInputError {
    pub fn stable_tag(&self) -> &'static str {
        match self {
            Self::Validation(error) => error.stable_tag(),
            Self::DuplicateMovePoint(_) => "DuplicateMovePoint",
            Self::InitialChainWithoutLiberties(_) => "InitialChainWithoutLiberties",
        }
    }
}

pub struct LocalGame<'a> {
    problem: &'a Problem,
    move_points: &'a [Point],
    defender: Color,
}

impl<'a> LocalGame<'a> {
    pub fn new(problem: &'a Problem, move_points: &'a [Point]) -> Result<Self, LocalInputError> {
        let board = &problem.board;
        let defender = board
            .cell(problem.target)
            .ok_or_else(|| {
                ValidationError::InvalidCoordinate(format!("target {:?}", problem.target))
            })?
            .ok_or(ValidationError::TargetOnEmpty)?
            .color;
        if move_points.len() > problem.max_region_points {
            return Err(ValidationError::RegionTooLarge.into());
        }
        let mut seen = HashSet::new();
        for &point in move_points {
            if !board.in_bounds(point) {
                return Err(
                    ValidationError::InvalidCoordinate(format!("move point {point:?}")).into(),
                );
            }
            if !seen.insert(point) {
                return Err(LocalInputError::DuplicateMovePoint(point));
            }
        }
        seen.clear();
        for y in 0..board.size {
            for x in 0..board.size {
                let point = Point::new(x, y);
                if seen.contains(&point) {
                    continue;
                }
                let Some(Some(stone)) = board.cell(point) else {
                    continue;
                };
                let chain = collect_chain(board, point, stone.color);
                if !has_fixed_stone(board, &chain) && collect_liberties(board, &chain).is_empty() {
                    return Err(LocalInputError::InitialChainWithoutLiberties(point));
                }
                seen.extend(chain);
            }
        }
        Ok(Self {
            problem,
            move_points,
            defender,
        })
    }

    pub fn solve(
        &self,
        initial_resources: Resources,
        move_budget: usize,
    ) -> Result<Value, SolveError> {
        game_model::solve_with_budget(
            self,
            &self.initial_position(),
            initial_resources,
            move_budget,
        )
    }

    pub fn initial_position(&self) -> Position<Board> {
        let turn = if self.problem.to_play == self.defender {
            Side::Defense
        } else {
            Side::Attack
        };
        Position::initial(self.problem.board.clone(), turn, self.point_count())
    }
}

fn has_fixed_stone(board: &Board, chain: &HashSet<Point>) -> bool {
    chain
        .iter()
        .any(|&point| board.cell(point).flatten().is_some_and(|stone| stone.fixed))
}

impl Game for LocalGame<'_> {
    type Board = Board;

    fn point_count(&self) -> usize {
        self.move_points.len()
    }

    fn terminal(&self, board: &Board) -> Option<BoardResult> {
        if super::rules::is_target_captured(board, self.problem.target, self.defender) {
            return Some(BoardResult::Dead);
        }
        let chain = collect_chain(board, self.problem.target, self.defender);
        if has_fixed_stone(board, &chain) {
            return Some(BoardResult::Alive);
        }
        // Each eye is an empty point bordered by this chain and possibly the edge.
        let two_eyes = collect_liberties(board, &chain)
            .into_iter()
            .filter(|eye| {
                eye.neighbors()
                    .into_iter()
                    .all(|point| !board.in_bounds(point) || chain.contains(&point))
            })
            .take(2)
            .count()
            == 2;
        two_eyes.then_some(BoardResult::Alive)
    }

    fn place(&self, board: &Board, side: Side, point: usize) -> Option<Board> {
        let point = *self.move_points.get(point)?;
        let color = match side {
            Side::Attack => self.defender.opponent(),
            Side::Defense => self.defender,
        };
        let mut after = board.clone();
        apply_play_without_ko(&mut after, color, point)?;
        Some(after)
    }
}
