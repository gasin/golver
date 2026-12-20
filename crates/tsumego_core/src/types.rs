//! Board primitives: Color, Point, Stone, Board.

/// Black or White.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Color {
    Black,
    White,
}

impl Color {
    pub fn opponent(self) -> Color {
        match self {
            Color::Black => Color::White,
            Color::White => Color::Black,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Color::Black => "B",
            Color::White => "W",
        }
    }
}

/// 0-based board coordinate. SGF uses column then row (e.g. "dd" = (3,3) on 19x19).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Point {
    pub x: u8,
    pub y: u8,
}

impl Point {
    pub fn new(x: u8, y: u8) -> Self {
        Self { x, y }
    }

    /// SGF-style coordinate string (e.g. (3,3) -> "dd"). Column then row, a–s.
    pub fn to_sgf(self) -> String {
        let c = (b'a' + self.x) as char;
        let r = (b'a' + self.y) as char;
        format!("{}{}", c, r)
    }
}

/// The fixed flag preserves SGF MA marks. Search derives walls from the explicit area.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Stone {
    pub color: Color,
    pub fixed: bool,
}

/// Rectangular board. Index: row-major, cell = board.cell(y, x) or index y * size + x.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Board {
    pub size: u8,
    cells: Vec<Option<Stone>>,
}

impl Board {
    pub fn new(size: u8) -> Self {
        let n = (size as usize) * (size as usize);
        Self {
            size,
            cells: vec![None; n],
        }
    }

    pub fn index(&self, p: Point) -> Option<usize> {
        if p.x < self.size && p.y < self.size {
            Some(p.y as usize * self.size as usize + p.x as usize)
        } else {
            None
        }
    }

    pub fn in_bounds(&self, p: Point) -> bool {
        p.x < self.size && p.y < self.size
    }

    pub fn cell(&self, p: Point) -> Option<Option<Stone>> {
        self.index(p).map(|i| self.cells[i])
    }

    pub fn cell_mut(&mut self, p: Point) -> Option<&mut Option<Stone>> {
        let i = self.index(p)?;
        Some(&mut self.cells[i])
    }

    pub fn set(&mut self, p: Point, stone: Option<Stone>) -> bool {
        if let Some(c) = self.cell_mut(p) {
            *c = stone;
            true
        } else {
            false
        }
    }
}
