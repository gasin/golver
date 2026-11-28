//! Minimal move rules for 1-ply life search: play, capture, suicide, simple ko ban.
//!
//! Fixed stones are never removed by capture.

use std::collections::HashSet;

use smallvec::{smallvec, SmallVec};

use crate::types::{Board, Color, Point, Stone};

/// A move to consider in 1-ply search (includes pass).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayoutMove {
    Pass,
    Play(Point),
}

/// Stable order: empty intersections row-major, then **Pass last**.
pub fn enumerate_moves(board: &Board, to_play: Color, ko_ban: Option<Point>) -> Vec<PlayoutMove> {
    let mut out = Vec::new();
    for y in 0..board.size {
        for x in 0..board.size {
            let p = Point::new(x, y);
            if board.cell(p) == Some(None) {
                if try_play_stone(board, to_play, p, ko_ban).is_some() {
                    out.push(PlayoutMove::Play(p));
                }
            }
        }
    }
    out.push(PlayoutMove::Pass);
    out
}

/// Like [`enumerate_moves`], but only empty intersections that appear in `region_points` (e.g. from
/// [`crate::derive_region`]). `Play` points are sorted row-major for stable search; **Pass** is last.
pub fn enumerate_moves_in_derived_region(
    board: &Board,
    to_play: Color,
    ko_ban: Option<Point>,
    region_points: &[Point],
) -> Vec<PlayoutMove> {
    let mut plays: Vec<Point> = Vec::new();
    for &p in region_points {
        if board.cell(p) == Some(None) && try_play_stone(board, to_play, p, ko_ban).is_some() {
            plays.push(p);
        }
    }
    plays.sort_by_key(|pt| (pt.y, pt.x));
    plays.dedup();
    let mut out = Vec::with_capacity(1 + plays.len());
    for p in plays {
        out.push(PlayoutMove::Play(p));
    }
    out.push(PlayoutMove::Pass);
    out
}

/// Play one stone; remove capturable opponent chains; reject suicide.
///
/// - 戻り値の `Option<Point>` は **次の手番**用の `ko_ban`: この着手で**ちょうど 1 石だけ**相手を取り、
///   かつ相手がその交点へ取り返し可能なときに、**取り除いた交点**（取られた石があったマス）を返す。
///   それ以外は `None`。
pub fn try_play_stone(
    board: &Board,
    to_play: Color,
    p: Point,
    ko_ban: Option<Point>,
) -> Option<(Board, Option<Point>)> {
    let mut b = board.clone();
    let (_, ko) = apply_play(&mut b, to_play, p, ko_ban)?;
    Some((b, ko))
}

fn can_play_ignoring_ko(board: &Board, to_play: Color, p: Point) -> bool {
    if !board.in_bounds(p) || board.cell(p) != Some(None) {
        return false;
    }
    let mut b = board.clone();
    b.set(
        p,
        Some(Stone {
            color: to_play,
            fixed: false,
        }),
    );
    let _ = remove_captured_opponent_groups(&mut b, to_play.opponent());
    let chain = collect_chain(&b, p, to_play);
    !collect_liberties(&b, &chain).is_empty()
}

pub(super) struct BoardMarks<'a> {
    board: &'a Board,
    // Six words cover an ordinary 19×19 board. Larger boards spill as needed.
    words: SmallVec<[u64; 6]>,
}

impl<'a> BoardMarks<'a> {
    pub(super) fn new(board: &'a Board) -> Self {
        Self {
            board,
            words: SmallVec::from_elem(0, usize::from(board.size).pow(2).div_ceil(64)),
        }
    }

    pub(super) fn insert(&mut self, point: Point) -> bool {
        let Some(index) = self.board.index(point) else {
            return false;
        };
        let word = &mut self.words[index / 64];
        let bit = 1 << (index % 64);
        let fresh = *word & bit == 0;
        *word |= bit;
        fresh
    }

    /// Collects and marks a whole chain on the first visit to any of its stones.
    pub(super) fn take_chain(
        &mut self,
        start: Point,
        color: Color,
    ) -> Option<SmallVec<[Point; 16]>> {
        if !self.insert(start) {
            return None;
        }
        self.walk_chain(start, color, |_| false)
    }

    fn walk_chain(
        &mut self,
        start: Point,
        color: Color,
        stop_at: impl Fn(Point) -> bool,
    ) -> Option<SmallVec<[Point; 16]>> {
        let board = self.board;
        let mut chain: SmallVec<[Point; 16]> = smallvec![start];
        let mut next = 0;
        while let Some(&p) = chain.get(next) {
            if stop_at(p) {
                return None;
            }
            for n in p.neighbors() {
                if board.cell(n).flatten().is_some_and(|s| s.color == color) && self.insert(n) {
                    chain.push(n);
                }
            }
            next += 1;
        }
        Some(chain)
    }
}

pub(super) fn collect_chain(board: &Board, start: Point, color: Color) -> HashSet<Point> {
    scan_chain(board, start, color, |_| false)
        .unwrap()
        .into_iter()
        .collect()
}

// A caller that only needs to find a liberty or fixed stone can stop early.
fn scan_chain(
    board: &Board,
    start: Point,
    color: Color,
    stop_at: impl Fn(Point) -> bool,
) -> Option<SmallVec<[Point; 16]>> {
    let mut seen = BoardMarks::new(board);
    seen.insert(start);
    seen.walk_chain(start, color, stop_at)
}

pub(super) fn collect_liberties(board: &Board, chain: &HashSet<Point>) -> HashSet<Point> {
    let mut libs = HashSet::new();
    for &p in chain {
        for n in p.neighbors() {
            if board.cell(n) == Some(None) {
                libs.insert(n);
            }
        }
    }
    libs
}

/// 1 手の着手を元に戻すのに必要な情報（盤は [`apply_play`] / [`undo_play`] で差分更新する）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayDelta {
    pub at: Point,
    pub placed: Stone,
    /// 取り除いた石（着手前の状態）
    pub captures: Vec<(Point, Stone)>,
}

/// 合法なら盤を更新し、取り消し用の [`PlayDelta`] と次手番用の `ko_ban` を返す。不合法なら盤は不変。
pub fn apply_play(
    board: &mut Board,
    to_play: Color,
    p: Point,
    _ko_ban: Option<Point>,
) -> Option<(PlayDelta, Option<Point>)> {
    let delta = apply_play_without_ko(board, to_play, p)?;
    let next_ko_ban = match delta.captures.as_slice() {
        [(cp, _)] if can_play_ignoring_ko(board, to_play.opponent(), *cp) => Some(*cp),
        _ => None,
    };
    Some((delta, next_ko_ban))
}

pub(super) fn apply_play_without_ko(
    board: &mut Board,
    to_play: Color,
    p: Point,
) -> Option<PlayDelta> {
    let placed = put_stone(board, to_play, p)?;
    let delta = PlayDelta {
        at: p,
        placed,
        captures: remove_captured_opponent_groups(board, to_play.opponent()),
    };
    if !played_chain_has_liberty(board, to_play, p) {
        undo_play(board, &delta);
        return None;
    }
    Some(delta)
}

/// The input board must have a liberty in every chain without fixed stones.
pub(super) fn apply_play_on_valid_board(
    board: &mut Board,
    to_play: Color,
    p: Point,
    on_capture: impl FnMut(Point),
) -> bool {
    if put_stone(board, to_play, p).is_none() {
        return false;
    }
    remove_adjacent_captures(board, to_play.opponent(), p, on_capture);
    if played_chain_has_liberty(board, to_play, p) {
        return true;
    }
    // A capture would have granted a liberty adjacent to the played stone.
    board.set(p, None);
    false
}

fn put_stone(board: &mut Board, color: Color, point: Point) -> Option<Stone> {
    let cell = board.cell_mut(point)?;
    if cell.is_some() {
        return None;
    }
    let placed = Stone {
        color,
        fixed: false,
    };
    *cell = Some(placed);
    Some(placed)
}

/// [`apply_play`] の逆操作。
pub fn undo_play(board: &mut Board, delta: &PlayDelta) {
    board.set(delta.at, None);
    for &(p, st) in &delta.captures {
        board.set(p, Some(st));
    }
}

fn has_adjacent_liberty(board: &Board, point: Point) -> bool {
    point
        .neighbors()
        .into_iter()
        .any(|p| board.cell(p) == Some(None))
}

fn played_chain_has_liberty(board: &Board, color: Color, point: Point) -> bool {
    has_adjacent_liberty(board, point)
        || scan_chain(board, point, color, |p| has_adjacent_liberty(board, p)).is_none()
}

fn remove_adjacent_captures(
    board: &mut Board,
    opponent: Color,
    played: Point,
    mut on_capture: impl FnMut(Point),
) {
    for neighbor in played.neighbors() {
        let Some(stone) = board.cell(neighbor).flatten() else {
            continue;
        };
        if stone.color != opponent || stone.fixed || has_adjacent_liberty(board, neighbor) {
            continue;
        }
        let Some(chain) = scan_chain(board, neighbor, opponent, |p| {
            board.cell(p).flatten().is_some_and(|stone| stone.fixed)
                || has_adjacent_liberty(board, p)
        }) else {
            continue;
        };
        // Distinct chains of the same color cannot touch, so removing this chain
        // does not give a liberty to any other opponent chain.
        for point in chain {
            board.set(point, None);
            on_capture(point);
        }
    }
}

/// Remove opponent groups with zero liberties; skip any group containing a fixed stone.
/// 取り除いた各交点と着手前の石を返す（単純コウ用に「ちょうど 1 石」の判定に使う）。
fn remove_captured_opponent_groups(board: &mut Board, opponent: Color) -> Vec<(Point, Stone)> {
    let size = board.size;
    let mut seen = HashSet::new();
    let mut to_clear: Vec<Point> = Vec::new();

    for y in 0..size {
        for x in 0..size {
            let p = Point::new(x, y);
            if seen.contains(&p) {
                continue;
            }
            if board.cell(p).and_then(|c| c).map(|s| s.color) != Some(opponent) {
                continue;
            }
            let chain = collect_chain(board, p, opponent);
            for q in &chain {
                seen.insert(*q);
            }
            if chain.iter().any(|pt| {
                board
                    .cell(*pt)
                    .and_then(|c| c)
                    .map(|s| s.fixed)
                    .unwrap_or(false)
            }) {
                continue;
            }
            if collect_liberties(board, &chain).is_empty() {
                to_clear.extend(chain);
            }
        }
    }

    let mut recorded = Vec::with_capacity(to_clear.len());
    for &p in &to_clear {
        if let Some(st) = board.cell(p).and_then(|c| c) {
            recorded.push((p, st));
        }
    }
    for &p in &to_clear {
        board.set(p, None);
    }
    recorded
}

/// True if `target` is empty or occupied by a stone of a color other than `defender`.
pub fn is_target_captured(board: &Board, target: Point, defender: Color) -> bool {
    match board.cell(target).and_then(|c| c) {
        Some(s) if s.color == defender => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_larger_than_inline_storage_covers_the_board_edge() {
        let mut board = Board::new(20);
        let expected: HashSet<_> = (18..20)
            .flat_map(|y| (0..20).map(move |x| Point::new(x, y)))
            .collect();
        for &point in &expected {
            board.set(
                point,
                Some(Stone {
                    color: Color::Black,
                    fixed: false,
                }),
            );
        }
        assert_eq!(
            collect_chain(&board, Point::new(19, 19), Color::Black),
            expected
        );
    }

    #[test]
    fn adjacent_capture_matches_full_board_capture_on_valid_three_by_three_boards() {
        let points: Vec<_> = (0..3)
            .flat_map(|y| (0..3).map(move |x| Point::new(x, y)))
            .collect();
        for fixed_corners in [false, true] {
            for layout in 0..3_u32.pow(points.len() as u32) {
                let mut board = Board::new(3);
                let mut cells = layout;
                for &point in &points {
                    let color = match cells % 3 {
                        1 => Some(Color::Black),
                        2 => Some(Color::White),
                        _ => None,
                    };
                    cells /= 3;
                    let fixed = fixed_corners && point.x != 1 && point.y != 1;
                    board.set(point, color.map(|color| Stone { color, fixed }));
                }
                if points.iter().any(|&point| {
                    board.cell(point).flatten().is_some_and(|stone| {
                        !collect_chain(&board, point, stone.color).iter().any(|&p| {
                            board.cell(p).flatten().unwrap().fixed
                                || has_adjacent_liberty(&board, p)
                        })
                    })
                }) {
                    continue;
                }
                for &point in &points {
                    for color in [Color::Black, Color::White] {
                        let mut full = board.clone();
                        let mut adjacent = board.clone();
                        let expected = apply_play_without_ko(&mut full, color, point);
                        let mut captured = HashSet::new();
                        let actual = apply_play_on_valid_board(&mut adjacent, color, point, |p| {
                            assert!(captured.insert(p));
                        });
                        assert_eq!(
                            actual,
                            expected.is_some(),
                            "{board:?}, {color:?}, {point:?}"
                        );
                        assert_eq!(adjacent, full, "{board:?}, {color:?}, {point:?}");
                        let expected_captures = expected
                            .iter()
                            .flat_map(|delta| delta.captures.iter().map(|&(point, _)| point))
                            .collect();
                        assert_eq!(captured, expected_captures);
                    }
                }
            }
        }
    }
}
