use smallvec::SmallVec;

use crate::{Board, Color, Point, Stone};

const CELLS_PER_WORD: usize = u64::BITS as usize / 2;

pub(super) struct PackedBoards {
    points: Vec<Point>,
    slots: Vec<usize>,
    words_per_board: usize,
    words: Vec<u64>,
    current_id: usize,
    current: Board,
}

impl PackedBoards {
    pub(super) fn new(initial: &Board, move_points: &[Point]) -> Self {
        let cell_count = usize::from(initial.size).pow(2);
        let mut in_domain = vec![false; cell_count];
        for &point in move_points {
            in_domain[initial.index(point).unwrap()] = true;
        }
        let mut slots = vec![usize::MAX; cell_count];
        let mut points = Vec::new();
        for y in 0..initial.size {
            for x in 0..initial.size {
                let point = Point::new(x, y);
                let index = initial.index(point).unwrap();
                // Only moves can fill empty cells. Initial non-fixed stones can be
                // captured even outside the move domain, so they also need slots.
                let changes = match initial.cell(point).unwrap() {
                    Some(stone) => !stone.fixed,
                    None => in_domain[index],
                };
                if changes {
                    slots[index] = points.len();
                    points.push(point);
                }
            }
        }
        Self {
            words_per_board: points.len().div_ceil(CELLS_PER_WORD),
            points,
            slots,
            words: Vec::new(),
            current_id: 0,
            current: initial.clone(),
        }
    }

    pub(super) fn initial_cells(&self) -> SmallVec<[u64; 2]> {
        let mut words = SmallVec::from_elem(0, self.words_per_board);
        for &point in &self.points {
            let color = self.current.cell(point).flatten().map(|stone| stone.color);
            self.set_color(&mut words, self.current.index(point).unwrap(), color);
        }
        words
    }

    pub(super) fn set_color(&self, words: &mut [u64], cell: usize, color: Option<Color>) {
        let slot = self.slots[cell];
        let shift = 2 * (slot % CELLS_PER_WORD);
        let word = &mut words[slot / CELLS_PER_WORD];
        let value = match color {
            None => 0,
            Some(Color::Black) => 1,
            Some(Color::White) => 2,
        };
        *word = (*word & !(3 << shift)) | (value << shift);
    }

    pub(super) fn cells(&self, id: usize) -> &[u64] {
        let start = id * self.words_per_board;
        &self.words[start..start + self.words_per_board]
    }

    pub(super) fn single_removed_point(&self, before: usize, after: usize) -> Option<Point> {
        const LOW_BITS: u64 = 0x5555_5555_5555_5555;
        let mut found = None;
        for (word, (&before, &after)) in
            self.cells(before).iter().zip(self.cells(after)).enumerate()
        {
            let removed = (before | before >> 1) & !(after | after >> 1) & LOW_BITS;
            if removed != 0 {
                if found.is_some() || !removed.is_power_of_two() {
                    return None;
                }
                found = Some(
                    self.points[word * CELLS_PER_WORD + removed.trailing_zeros() as usize / 2],
                );
            }
        }
        found
    }

    pub(super) fn copy_cells(&self, id: usize) -> SmallVec<[u64; 2]> {
        SmallVec::from_slice(self.cells(id))
    }

    pub(super) fn push(&mut self, cells: &[u64]) {
        debug_assert_eq!(cells.len(), self.words_per_board);
        self.words.extend_from_slice(cells);
    }

    pub(super) fn current(&self) -> &Board {
        &self.current
    }

    pub(super) fn restore(&mut self, id: usize) {
        if id == self.current_id {
            return;
        }
        let previous_start = self.current_id * self.words_per_board;
        let next_start = id * self.words_per_board;
        for word in 0..self.words_per_board {
            let next = self.words[next_start + word];
            // The working board already contains the unchanged cells.
            let mut changed = self.words[previous_start + word] ^ next;
            while changed != 0 {
                let shift = changed.trailing_zeros() & !1;
                let point = self.points[word * CELLS_PER_WORD + shift as usize / 2];
                let stone = match (next >> shift) & 3 {
                    0 => None,
                    1 => Some(Stone {
                        color: Color::Black,
                        fixed: false,
                    }),
                    2 => Some(Stone {
                        color: Color::White,
                        fixed: false,
                    }),
                    _ => unreachable!("invalid packed cell"),
                };
                self.current.set(point, stone);
                changed &= !(3 << shift);
            }
        }
        self.current_id = id;
    }
}
