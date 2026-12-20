//! SGF problem setup: SZ, AB, AW, PL, TR, MA, and the optional XQ move domain.

mod encode;
mod error;
mod fixture_cases;
mod parse;

use std::path::Path;

pub use error::{LoadProblemError, SgfError};
pub use fixture_cases::{load_sgf_fixture_cases, CaseToml, ExpectToml, SgfFixtureCase};

use tsumego_core::{Board, Color, Point, Problem, Stone, ValidationError};

/// SGF input for the explicit-domain solver. Each TR marks an initial target.
pub struct Setup {
    pub problem: Problem,
    pub targets: Vec<Point>,
    pub move_points: Option<Vec<Point>>,
}

/// Drafts can omit XQ while being edited. All analysis requires an explicit area.
impl Setup {
    pub fn game(&self) -> Result<tsumego_core::solver::tsumego_spec::Game, &'static str> {
        let points = self
            .move_points
            .as_deref()
            .ok_or("Missing XQ: specify the playing area")?;
        tsumego_core::solver::tsumego_spec::Game::new(
            &self.problem.board,
            self.problem.to_play,
            &self.targets,
            points,
        )
    }
}

pub fn load_setup(path: &Path) -> Result<Setup, LoadProblemError> {
    let s = std::fs::read_to_string(path).map_err(|e| SgfError::Io(e.to_string()))?;
    parse_setup(&s)
}

pub fn parse_setup(s: &str) -> Result<Setup, LoadProblemError> {
    let root = parse::parse_sgf(s)?;
    let size = root
        .size
        .ok_or_else(|| SgfError::Parse("SZ missing".into()))?;
    if size == 0 || size > 19 {
        return Err(SgfError::Parse(format!("invalid SZ: {}", size)).into());
    }
    let mut board = Board::new(size);

    if root
        .black_stones
        .iter()
        .any(|point| root.white_stones.contains(point))
    {
        return Err(SgfError::Parse("overlapping black and white stones".into()).into());
    }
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
    let &target = root.target.first().ok_or(ValidationError::TargetMissing)?;
    if root
        .target
        .iter()
        .any(|&target| board.cell(target).flatten().is_none())
    {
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

    Ok(Setup {
        problem: Problem {
            board,
            to_play,
            target,
        },
        targets: root.target,
        move_points: root.move_points,
    })
}
