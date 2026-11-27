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

    /// 4-neighbors (up, down, left, right). Does not check board bounds.
    pub fn neighbors(self) -> [Point; 4] {
        [
            Point::new(self.x.wrapping_sub(1), self.y),
            Point::new(self.x + 1, self.y),
            Point::new(self.x, self.y.wrapping_sub(1)),
            Point::new(self.x, self.y + 1),
        ]
    }

    /// SGF-style coordinate string (e.g. (3,3) -> "dd"). Column then row, a–s.
    pub fn to_sgf(self) -> String {
        let c = (b'a' + self.x) as char;
        let r = (b'a' + self.y) as char;
        format!("{}{}", c, r)
    }
}

/// A stone on the board; may be fixed (uncapturable).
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

    /// True if the point is empty or out of bounds.
    pub fn is_empty_or_out(&self, p: Point) -> bool {
        match self.cell(p) {
            None => true,
            Some(None) => true,
            Some(Some(_)) => false,
        }
    }

    /// True if the point has a non-fixed stone (movable/capturable).
    pub fn is_playable_stone(&self, p: Point) -> bool {
        match self.cell(p) {
            Some(Some(s)) => !s.fixed,
            _ => false,
        }
    }

    /// True if the point is fixed stone or out of bounds (wall for region BFS).
    pub fn is_wall(&self, p: Point) -> bool {
        match self.cell(p) {
            None => true,
            Some(None) => false,
            Some(Some(s)) => s.fixed,
        }
    }

    /// FNV-1a 風の安定フィンガープリント（置換表用。暗号用途ではない）。
    pub fn fingerprint(&self) -> u64 {
        const OFFSET: u64 = 1469598103934665603;
        const PRIME: u64 = 1099511628211;
        let mut h = OFFSET;
        h = h.wrapping_mul(PRIME).wrapping_add(self.size as u64);
        for cell in &self.cells {
            let tag = match cell {
                None => 1u64,
                Some(s) => {
                    let c = match s.color {
                        Color::Black => 2u64,
                        Color::White => 3u64,
                    };
                    let f = if s.fixed { 4u64 } else { 0u64 };
                    c + f
                }
            };
            h = h.wrapping_mul(PRIME).wrapping_add(tag);
        }
        h
    }
}
