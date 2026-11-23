//! JSON draft ↔ [`tsumego_core::Problem`] for the fixture editor API.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use tsumego_core::{Board, Color, Point, Problem, Stone};
use tsumego_sgf::parse_sgf_with_move_points;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ProblemDraft {
    pub size: u8,
    pub black: Vec<(u8, u8)>,
    pub white: Vec<(u8, u8)>,
    #[serde(default)]
    pub fixed: Vec<(u8, u8)>,
    pub to_play: String,
    pub target: (u8, u8),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_points: Option<Vec<(u8, u8)>>,
    pub max_region_points: usize,
    pub expect_load: String,
    pub expect_validate: String,
    pub expect_life: String,
    #[serde(default)]
    pub note: String,
}

impl ProblemDraft {
    pub fn move_points(&self) -> Option<Vec<Point>> {
        self.move_points
            .as_ref()
            .map(|points| points.iter().map(|&(x, y)| Point::new(x, y)).collect())
    }
}

/// Build a problem from editor JSON. Coordinates are 0-based (same as `Point`).
pub fn draft_to_problem(d: &ProblemDraft) -> Result<Problem, String> {
    if d.size == 0 || d.size > 19 {
        return Err("size must be 1..=19".into());
    }
    let fixed_set: HashSet<(u8, u8)> = d.fixed.iter().copied().collect();
    let mut board = Board::new(d.size);

    for &(x, y) in &d.black {
        let p = Point::new(x, y);
        if !board.in_bounds(p) {
            return Err(format!("black stone out of bounds: ({},{})", x, y));
        }
        if board.cell(p).unwrap().is_some() {
            return Err(format!("duplicate stone at ({},{})", x, y));
        }
        board.set(
            p,
            Some(Stone {
                color: Color::Black,
                fixed: fixed_set.contains(&(x, y)),
            }),
        );
    }

    for &(x, y) in &d.white {
        let p = Point::new(x, y);
        if !board.in_bounds(p) {
            return Err(format!("white stone out of bounds: ({},{})", x, y));
        }
        if board.cell(p).unwrap().is_some() {
            return Err(format!("duplicate stone at ({},{})", x, y));
        }
        board.set(
            p,
            Some(Stone {
                color: Color::White,
                fixed: fixed_set.contains(&(x, y)),
            }),
        );
    }

    for &(x, y) in &d.fixed {
        let p = Point::new(x, y);
        if !board.in_bounds(p) {
            return Err(format!("fixed mark out of bounds: ({},{})", x, y));
        }
        match board.cell(p) {
            Some(Some(_)) => {}
            _ => return Err(format!("fixed mark must be on a stone at ({},{})", x, y)),
        }
    }

    let to_play = match d.to_play.as_str() {
        "B" | "b" => Color::Black,
        "W" | "w" => Color::White,
        _ => return Err("to_play must be \"B\" or \"W\"".into()),
    };

    let target = Point::new(d.target.0, d.target.1);
    if !board.in_bounds(target) {
        return Err("target out of bounds".into());
    }
    if board.cell(target).unwrap().is_none() {
        return Err("target must be on a stone".into());
    }

    Ok(Problem {
        board,
        to_play,
        target,
        max_region_points: d.max_region_points,
    })
}

#[derive(Debug, Deserialize)]
struct CaseFileToml {
    max_region_points: usize,
    expect: CaseExpectToml,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Deserialize)]
struct CaseExpectToml {
    load: String,
    validate: String,
    life: String,
}

/// Read `case.toml` + `problem.sgf` from a case directory into a [`ProblemDraft`].
pub fn load_case_folder(case_dir: &std::path::Path) -> Result<ProblemDraft, String> {
    let toml_str = std::fs::read_to_string(case_dir.join("case.toml"))
        .map_err(|e| format!("read case.toml: {}", e))?;
    let tom: CaseFileToml =
        toml::from_str(&toml_str).map_err(|e| format!("parse case.toml: {}", e))?;
    let sgf_str = std::fs::read_to_string(case_dir.join("problem.sgf"))
        .map_err(|e| format!("read problem.sgf: {}", e))?;
    let (problem, move_points) = parse_sgf_with_move_points(&sgf_str, tom.max_region_points)
        .map_err(|e| format!("parse SGF: {}", e.stable_tag()))?;
    Ok(problem_to_draft(&problem, move_points, &tom))
}

pub fn import_sgf(sgf: &str, max_region_points: usize) -> Result<ProblemDraft, String> {
    let (problem, move_points) =
        parse_sgf_with_move_points(sgf, max_region_points).map_err(|e| e.to_string())?;
    let tom = CaseFileToml {
        max_region_points,
        expect: CaseExpectToml {
            load: "ok".into(),
            validate: "ok".into(),
            life: "-".into(),
        },
        note: String::new(),
    };
    Ok(problem_to_draft(&problem, move_points, &tom))
}

fn problem_to_draft(
    problem: &Problem,
    move_points: Option<Vec<Point>>,
    tom: &CaseFileToml,
) -> ProblemDraft {
    let mut black = Vec::new();
    let mut white = Vec::new();
    let mut fixed = Vec::new();
    let sz = problem.board.size;
    for y in 0..sz {
        for x in 0..sz {
            let p = Point::new(x, y);
            if let Some(Some(st)) = problem.board.cell(p) {
                if st.fixed {
                    fixed.push((x, y));
                }
                match st.color {
                    Color::Black => black.push((x, y)),
                    Color::White => white.push((x, y)),
                }
            }
        }
    }
    ProblemDraft {
        size: problem.board.size,
        black,
        white,
        fixed,
        to_play: problem.to_play.as_str().to_string(),
        target: (problem.target.x, problem.target.y),
        move_points: move_points.map(|points| points.into_iter().map(|p| (p.x, p.y)).collect()),
        max_region_points: tom.max_region_points,
        expect_load: tom.expect.load.clone(),
        expect_validate: tom.expect.validate.clone(),
        expect_life: tom.expect.life.clone(),
        note: tom.note.clone(),
    }
}

/// `case.toml` body (no leading comment; caller may prepend).
pub fn format_case_toml(d: &ProblemDraft) -> String {
    let note_one_line: String = d
        .note
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    let note_esc = note_one_line.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        r#"max_region_points = {}
note = "{}"

[expect]
load = "{}"
validate = "{}"
life = "{}"
"#,
        d.max_region_points, note_esc, d.expect_load, d.expect_validate, d.expect_life
    )
}
