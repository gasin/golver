//! Bits in SGF coordinate order (aa, ab, ..., dd or ed). The two outside
//! edges of the corner are always backed by the white wall.
use tsumego_core::{Board, Color, Point, Problem, Stone};
use tsumego_sgf::Setup;

pub fn bit(p: Point) -> u32 {
    1 << (4 * p.x + p.y)
}

fn point(mask: u32) -> Point {
    debug_assert_ne!(mask, 0);
    let i = mask.trailing_zeros() as u8;
    Point::new(i / 4, i % 4)
}

pub fn points(mut mask: u32) -> impl Iterator<Item = Point> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let p = point(mask);
        mask &= mask - 1;
        Some(p)
    })
}

fn neighbors(mask: u32) -> u32 {
    (mask << 4) | (mask >> 4) | ((mask & 0x77777) << 1) | ((mask & 0xeeeee) >> 1)
}

fn chain(mask: u32, seed: u32) -> u32 {
    let mut group = seed & mask;
    loop {
        let next = group | (neighbors(group) & mask);
        if next == group {
            return group;
        }
        group = next;
    }
}

fn groups(mut mask: u32) -> impl Iterator<Item = u32> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let group = chain(mask, bit(point(mask)));
        mask &= !group;
        Some(group)
    })
}

fn reflect(mask: u32) -> u32 {
    points(mask).map(|p| bit(Point::new(p.y, p.x))).sum()
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub width: u8,
    pub black: u32,
    white: u32,
    pub target: Point,
    pub turn: Color,
}

pub fn enumerate(width: u8, min: u32, max: u32) -> Vec<Shape> {
    let mut cases = Vec::new();
    for black in 1u32..(1 << (width * 4)) {
        if !(min..=max).contains(&black.count_ones()) {
            continue;
        }
        if let Some(shape) = Shape::from_mask(width, black, Color::Black) {
            cases.push(shape);
            cases.push(Shape {
                turn: Color::White,
                ..shape
            });
        }
    }
    cases
}

impl Shape {
    pub fn from_mask(width: u8, black: u32, turn: Color) -> Option<Self> {
        if !(4..=5).contains(&width)
            || !(1..=8).contains(&black.count_ones())
            || black >= (1 << (4 * width))
        {
            return None;
        }
        // A diagonal reflection preserves the room only in a square.
        if width == 4 {
            let diff = black ^ reflect(black);
            if diff != 0 && black & bit(point(diff)) == 0 {
                return None;
            }
        }
        let largest = groups(black)
            .min_by_key(|&g| (std::cmp::Reverse(g.count_ones()), g.trailing_zeros()))?;
        Some(Self {
            width,
            black,
            white: 0,
            target: point(largest),
            turn,
        })
    }

    pub fn area(self) -> u32 {
        (1 << (4 * self.width)) - 1
    }

    fn rim(self) -> u32 {
        (0x88888 & self.area()) | (15 << (4 * (self.width - 1)))
    }

    // Move the right wall in by one column. Follow the original chain
    // rather than selecting another large chain in the smaller problem.
    pub fn cropped(self) -> Option<Self> {
        if self.width != 5 {
            return None;
        }
        let area = 0xffff;
        let black = self.black & area;
        let remaining = chain(self.black, bit(self.target)) & area;
        if groups(remaining).count() != 1
            || groups(black).any(|g| neighbors(g) & area & !black == 0)
        {
            return None;
        }
        Some(Self {
            width: 4,
            black,
            target: point(remaining),
            ..self
        })
    }

    // Keep the original representative first for stable IDs and audits.
    // The solver tracks all markers from this root throughout the game.
    pub fn joint_setup(self) -> Setup {
        let mut setup = self.single_setup();
        setup.targets.extend(
            groups(self.black)
                .filter(|group| group & bit(self.target) == 0)
                .map(point),
        );
        setup
    }

    pub fn has_multiple_chains(self) -> bool {
        chain(self.black, bit(self.target)) != self.black
    }

    pub fn single_setup(self) -> Setup {
        let mut board = Board::new(9);
        for x in 0..=self.width {
            for y in 0..=4 {
                let p = Point::new(x, y);
                let color = if x == self.width || y == 4 || self.white & bit(p) != 0 {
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
            move_points: Some(points(self.area()).collect()),
        }
    }

    pub fn replacements(self) -> impl Iterator<Item = Self> {
        // Only the right and bottom edges touch the wall. Recolor one stone at a time.
        points(self.black & self.rim()).filter_map(move |p| {
            let black = self.black ^ bit(p);
            let white = bit(p);
            if groups(black).any(|g| neighbors(g) & self.area() & !(black | white) == 0) {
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
    pub fn after_first(self, board: &Board) -> [u32; 4] {
        let (mut black, mut white) = (0, 0);
        for p in points(self.area()) {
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
            && white & self.rim() == 0
            && neighbors(white) & !black == captured
        {
            captured
        } else {
            0
        };
        // A stone Black just played need not be connected to any initial chain.
        let layout = [black, white, chain(black, self.black), ban];
        if self.width == 4 {
            layout.min(layout.map(reflect))
        } else {
            layout
        }
    }
}
