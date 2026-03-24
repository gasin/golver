//! `Problem` → minimal root-only SGF (matches [`crate::parse_sgf_to_problem`] scope).

use tsumego_core::{Color, Point, Problem};

/// Serialize a loaded problem to a single-line root SGF.
pub fn problem_to_sgf(problem: &Problem) -> String {
    let sz = problem.board.size;
    let mut black: Vec<Point> = Vec::new();
    let mut white: Vec<Point> = Vec::new();
    let mut ma: Vec<Point> = Vec::new();

    for y in 0..sz {
        for x in 0..sz {
            let p = Point::new(x, y);
            if let Some(Some(st)) = problem.board.cell(p) {
                if st.fixed {
                    ma.push(p);
                }
                match st.color {
                    Color::Black => black.push(p),
                    Color::White => white.push(p),
                }
            }
        }
    }

    black.sort_by(|a, b| (a.y, a.x).cmp(&(b.y, b.x)));
    white.sort_by(|a, b| (a.y, a.x).cmp(&(b.y, b.x)));
    ma.sort_by(|a, b| (a.y, a.x).cmp(&(b.y, b.x)));

    let mut out = String::new();
    out.push_str("(;SZ[");
    out.push_str(&sz.to_string());
    out.push_str("]PL[");
    out.push_str(problem.to_play.as_str());
    out.push(']');
    if !black.is_empty() {
        out.push_str("AB");
        for p in &black {
            out.push('[');
            out.push_str(&p.to_sgf());
            out.push(']');
        }
    }
    if !white.is_empty() {
        out.push_str("AW");
        for p in &white {
            out.push('[');
            out.push_str(&p.to_sgf());
            out.push(']');
        }
    }
    out.push_str("TR[");
    out.push_str(&problem.target.to_sgf());
    out.push(']');
    if !ma.is_empty() {
        out.push_str("MA");
        for p in &ma {
            out.push('[');
            out.push_str(&p.to_sgf());
            out.push(']');
        }
    }
    out.push(')');
    out
}
