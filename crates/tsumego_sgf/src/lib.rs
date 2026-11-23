//! SGF problem setup: SZ, AB, AW, PL, TR, MA, and the optional XQ move domain.

mod encode;
mod error;
mod fixture_cases;
mod parse;

use std::path::Path;

pub use encode::{problem_to_sgf, problem_with_move_points_to_sgf};
pub use error::{LoadProblemError, SgfError};
pub use fixture_cases::{load_sgf_fixture_cases, SgfFixtureCase};

use tsumego_core::{Board, Color, Point, Problem, Stone, ValidationError};

/// Load problem from SGF file. Reads root node only; validates TR/MA/PL.
pub fn load_problem(path: &Path, max_region_points: usize) -> Result<Problem, LoadProblemError> {
    load_problem_with_move_points(path, max_region_points).map(|(problem, _)| problem)
}

/// Read a problem and its optional explicit XQ move domain.
pub fn load_problem_with_move_points(
    path: &Path,
    max_region_points: usize,
) -> Result<(Problem, Option<Vec<Point>>), LoadProblemError> {
    let s = std::fs::read_to_string(path).map_err(|e| SgfError::Io(e.to_string()))?;
    parse_sgf_with_move_points(&s, max_region_points)
}

/// Parse SGF string into Problem (root node only).
pub fn parse_sgf_to_problem(
    s: &str,
    max_region_points: usize,
) -> Result<Problem, LoadProblemError> {
    parse_sgf_with_move_points(s, max_region_points).map(|(problem, _)| problem)
}

/// Parse the problem setup and its optional XQ move domain.
pub fn parse_sgf_with_move_points(
    s: &str,
    max_region_points: usize,
) -> Result<(Problem, Option<Vec<Point>>), LoadProblemError> {
    let root = parse::parse_sgf(s)?;
    let size = root
        .size
        .ok_or_else(|| SgfError::Parse("SZ missing".into()))?;
    if size == 0 || size > 19 {
        return Err(SgfError::Parse(format!("invalid SZ: {}", size)).into());
    }
    let mut board = Board::new(size);

    for pt in root.black_stones.iter().chain(root.white_stones.iter()) {
        if !board.in_bounds(*pt) {
            return Err(ValidationError::InvalidCoordinate(format!(
                "stone ({},{}) out of bounds",
                pt.x, pt.y
            ))
            .into());
        }
        let fixed = root.fixed.contains(pt);
        let color = if root.black_stones.contains(pt) {
            Color::Black
        } else {
            Color::White
        };
        board.set(*pt, Some(Stone { color, fixed }));
    }
    for pt in &root.fixed {
        if board.cell(*pt).and_then(|c| c).is_none() {
            return Err(ValidationError::FixedMarkWithoutStone.into());
        }
    }

    let to_play = root.player.ok_or(ValidationError::PlayerMissing)?;
    let target = match &root.target[..] {
        [t] => *t,
        [] => return Err(ValidationError::TargetMissing.into()),
        _ => return Err(ValidationError::TargetMultiple.into()),
    };
    if board.cell(target).and_then(|c| c).is_none() {
        return Err(ValidationError::TargetOnEmpty.into());
    }

    if let Some(points) = &root.move_points {
        for &point in points {
            if !board.in_bounds(point) {
                return Err(
                    ValidationError::InvalidCoordinate(format!("XQ move point {point:?}")).into(),
                );
            }
        }
    }

    Ok((
        Problem {
            board,
            to_play,
            target,
            max_region_points,
        },
        root.move_points,
    ))
}
