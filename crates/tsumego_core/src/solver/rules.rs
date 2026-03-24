//! Minimal move rules for 1-ply life search: play, capture, suicide, simple ko ban.
//!
//! Fixed stones are never removed by capture.

use std::collections::{HashSet, VecDeque};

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
    _ko_ban: Option<Point>,
) -> Option<(Board, Option<Point>)> {
    if !board.in_bounds(p) || board.cell(p) != Some(None) {
        return None;
    }
    let mut b = board.clone();
    b.set(
        p,
        Some(Stone {
            color: to_play,
            fixed: false,
        }),
    );
    let captured = remove_captured_opponent_groups(&mut b, to_play.opponent());
    let chain = collect_chain(&b, p, to_play);
    if collect_liberties(&b, &chain).is_empty() {
        return None;
    }
    let next_ko_ban = match captured.as_slice() {
        [captured_p] if can_play_ignoring_ko(&b, to_play.opponent(), *captured_p) => Some(*captured_p),
        _ => None,
    };
    Some((b, next_ko_ban))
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
    remove_captured_opponent_groups(&mut b, to_play.opponent());
    let chain = collect_chain(&b, p, to_play);
    !collect_liberties(&b, &chain).is_empty()
}

fn collect_chain(board: &Board, start: Point, color: Color) -> HashSet<Point> {
    let mut chain = HashSet::new();
    let mut q = VecDeque::new();
    chain.insert(start);
    q.push_back(start);
    while let Some(p) = q.pop_front() {
        for n in p.neighbors() {
            if !board.in_bounds(n) || chain.contains(&n) {
                continue;
            }
            if board.cell(n).and_then(|c| c).map(|s| s.color) == Some(color) {
                chain.insert(n);
                q.push_back(n);
            }
        }
    }
    chain
}

fn collect_liberties(board: &Board, chain: &HashSet<Point>) -> HashSet<Point> {
    let mut libs = HashSet::new();
    for &p in chain {
        for n in p.neighbors() {
            if !board.in_bounds(n) {
                continue;
            }
            if board.cell(n) == Some(None) {
                libs.insert(n);
            }
        }
    }
    libs
}

/// Remove opponent groups with zero liberties; skip any group containing a fixed stone.
/// 取り除いた各交点を返す（単純コウ用に「ちょうど 1 石」の判定に使う）。
fn remove_captured_opponent_groups(board: &mut Board, opponent: Color) -> Vec<Point> {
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

    for &p in &to_clear {
        board.set(p, None);
    }
    to_clear
}

/// True if `target` is empty or occupied by a stone of a color other than `defender`.
pub fn is_target_captured(board: &Board, target: Point, defender: Color) -> bool {
    match board.cell(target).and_then(|c| c) {
        Some(s) if s.color == defender => false,
        _ => true,
    }
}
