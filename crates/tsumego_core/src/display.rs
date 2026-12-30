//! Text visualization of board / problem for SGF inspection.

use crate::problem::Problem;
use crate::types::{Color, Point};
use crate::Board;

/// One-character cell representation: `.` empty, `X`/`O` stone, `x`/`o` fixed stone.
fn cell_char(board: &Board, p: Point, targets: &[Point]) -> char {
    let is_target = targets.contains(&p);
    match board.cell(p).and_then(|c| c) {
        None => '.',
        Some(s) => {
            let (normal, fixed) = match s.color {
                Color::Black => ('X', 'x'),
                Color::White => ('O', 'o'),
            };
            if is_target {
                normal
            } else if s.fixed {
                fixed
            } else {
                normal
            }
        }
    }
}

/// Formats the board as text with coordinates. Target stone is shown as X/O;
/// fixed stones as x/o. Column labels a–s, row labels 1–19.
pub fn format_board(board: &Board, target: Option<Point>) -> String {
    format_targets(board, target.as_slice())
}

fn format_targets(board: &Board, targets: &[Point]) -> String {
    let n = board.size as usize;
    let row_width = if n >= 10 { 2 } else { 1 };
    let mut out = String::new();
    out.push(' ');
    for _ in 0..row_width {
        out.push(' ');
    }
    for x in 0..board.size {
        out.push(' ');
        out.push((b'a' + x) as char);
    }
    out.push('\n');
    for y in 0..board.size {
        let row = (y + 1) as usize;
        out.push_str(&format!("{:>width$}", row, width = row_width));
        for x in 0..board.size {
            let p = Point::new(x, y);
            out.push(' ');
            out.push(cell_char(board, p, targets));
        }
        out.push('\n');
    }
    out
}

/// Formats a full problem: board + legend (TR=, MA=, PL=).
pub fn format_problem(problem: &Problem) -> String {
    let mut out = format_targets(&problem.board, &problem.targets);
    out.push_str(&format!(
        "TR={}  PL={}\n",
        problem
            .targets
            .iter()
            .copied()
            .map(Point::to_sgf)
            .collect::<Vec<_>>()
            .join(","),
        problem.to_play.as_str()
    ));
    let fixed: Vec<String> = (0..problem.board.size)
        .flat_map(|y| (0..problem.board.size).map(move |x| Point::new(x, y)))
        .filter(|p| {
            problem
                .board
                .cell(*p)
                .and_then(|c| c)
                .map(|s| s.fixed)
                .unwrap_or(false)
        })
        .map(|p| p.to_sgf())
        .collect();
    if !fixed.is_empty() {
        out.push_str(&format!("MA={}\n", fixed.join(",")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stone;

    #[test]
    fn format_small_board() {
        let mut b = Board::new(5);
        b.set(
            Point::new(1, 1),
            Some(Stone {
                color: Color::Black,
                fixed: false,
            }),
        );
        b.set(
            Point::new(2, 1),
            Some(Stone {
                color: Color::White,
                fixed: true,
            }),
        );
        let s = format_board(&b, Some(Point::new(1, 1)));
        assert!(s.contains("a b c d e"));
        assert!(s.contains("X")); // target black
        assert!(s.contains("o")); // fixed white
    }
}
