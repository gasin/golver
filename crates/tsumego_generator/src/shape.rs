//! Bits in SGF coordinate order (aa, ab, ..., dd). The two outside
//! edges of this square are always backed by the white wall.
use tsumego_core::{Board, Color, Point, Problem, Stone};
use tsumego_sgf::Setup;

pub fn bit(p: Point) -> u16 {
    1 << (4 * p.x + p.y)
}

fn point(mask: u16) -> Point {
    debug_assert_ne!(mask, 0);
    let i = mask.trailing_zeros() as u8;
    Point::new(i / 4, i % 4)
}

pub fn points(mut mask: u16) -> impl Iterator<Item = Point> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let p = point(mask);
        mask &= mask - 1;
        Some(p)
    })
}

fn neighbors(mask: u16) -> u16 {
    (mask << 4) | (mask >> 4) | ((mask & 0x7777) << 1) | ((mask & 0xeeee) >> 1)
}

fn chain(mask: u16, seed: u16) -> u16 {
    let mut group = seed & mask;
    loop {
        let next = group | (neighbors(group) & mask);
        if next == group {
            return group;
        }
        group = next;
    }
}

fn groups(mut mask: u16) -> impl Iterator<Item = u16> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let group = chain(mask, bit(point(mask)));
        mask &= !group;
        Some(group)
    })
}

fn reflect(mask: u16) -> u16 {
    points(mask).map(|p| bit(Point::new(p.y, p.x))).sum()
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub black: u16,
    white: u16,
    pub target: Point,
    pub turn: Color,
}

pub fn enumerate(min: u32, max: u32) -> Vec<Shape> {
    let mut cases = Vec::new();
    for black in 1..=u16::MAX {
        if !(min..=max).contains(&black.count_ones()) {
            continue;
        }
        // Prefer the orientation with the lexicographically first stone list.
        let diff = black ^ reflect(black);
        if diff != 0 && black & bit(point(diff)) == 0 {
            continue;
        }
        let largest = groups(black)
            .min_by_key(|&g| (std::cmp::Reverse(g.count_ones()), g.trailing_zeros()))
            .unwrap();
        for turn in [Color::Black, Color::White] {
            cases.push(Shape {
                black,
                white: 0,
                target: point(largest),
                turn,
            });
        }
    }
    cases
}

impl Shape {
    pub fn setup(self) -> Setup {
        let mut board = Board::new(9);
        for x in 0..=4 {
            for y in 0..=4 {
                let p = Point::new(x, y);
                let color = if x == 4 || y == 4 || self.white & bit(p) != 0 {
                    Color::White
                } else if self.black & bit(p) != 0 {
                    Color::Black
                } else {
                    continue;
                };
                board.set(
                    p,
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        Setup {
            problem: Problem {
                board,
                to_play: self.turn,
                target: self.target,
            },
            targets: vec![self.target],
            move_points: Some(points(u16::MAX).collect()),
        }
    }

    pub fn replacements(self) -> impl Iterator<Item = Self> {
        // Only x=3 or y=3 touches a white wall. Recolor one stone at a time.
        points(self.black & 0xf888).filter_map(move |p| {
            let black = self.black ^ bit(p);
            let white = bit(p);
            if groups(black).any(|g| neighbors(g) & !(black | white) == 0) {
                return None;
            }
            let target = if p == self.target {
                let rest = chain(self.black, bit(p)) ^ bit(p);
                if groups(rest).count() != 1 {
                    return None;
                }
                point(rest)
            } else {
                self.target
            };
            Some(Self {
                black,
                white,
                target,
                ..self
            })
        })
    }

    // The area and wall are constant. Compute the remaining parts of
    // the key from the solver's actual board, including captures.
    pub fn after_first(self, board: &Board) -> [u16; 4] {
        let (mut black, mut white) = (0, 0);
        for p in points(u16::MAX) {
            if let Some(stone) = board.cell(p).unwrap() {
                match stone.color {
                    Color::Black => black |= bit(p),
                    Color::White => white |= bit(p),
                }
            }
        }
        let captured = self.black & !black;
        // Only White can capture on move one. A stone touching the wall
        // is not a singleton and cannot impose a simple ko ban.
        let ban = if captured.count_ones() == 1
            && white & 0xf888 == 0
            && neighbors(white) & !black == captured
        {
            captured
        } else {
            0
        };
        let layout = [black, white, chain(black, bit(self.target)), ban];
        layout.min(layout.map(reflect))
    }
}
