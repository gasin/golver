//! Root-node serialization for the full SGF setup.

use crate::Setup;
use tsumego_core::{Color, Point};

impl Setup {
    /// Preserve target order and distinguish a missing area from an empty one.
    pub fn to_sgf(&self) -> String {
        let problem = &self.problem;
        let targets = &problem.targets;
        let move_points = self.move_points.as_deref();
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

        let mut out = format!("(;SZ[{sz}]PL[{}]", problem.to_play.as_str());
        for (name, points) in [("AB", &black), ("AW", &white), ("TR", targets), ("MA", &ma)] {
            if !points.is_empty() {
                write_points(&mut out, name, points);
            }
        }
        if let Some(points) = move_points {
            write_points(&mut out, "XQ", points);
        }
        out.push(')');
        out
    }
}

fn write_points(out: &mut String, name: &str, points: &[Point]) {
    out.push_str(name);
    if points.is_empty() {
        out.push_str("[]");
    }
    for point in points {
        out.push('[');
        out.push_str(&point.to_sgf());
        out.push(']');
    }
}
