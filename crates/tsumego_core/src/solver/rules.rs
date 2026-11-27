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

pub(super) fn collect_chain(board: &Board, start: Point, color: Color) -> HashSet<Point> {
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

pub(super) fn collect_liberties(board: &Board, chain: &HashSet<Point>) -> HashSet<Point> {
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
    if !board.in_bounds(p) || board.cell(p) != Some(None) {
        return None;
    }
    let placed = Stone {
        color: to_play,
        fixed: false,
    };
    board.set(p, Some(placed));
    let captures = remove_captured_opponent_groups(board, to_play.opponent());
    let chain = collect_chain(board, p, to_play);
    if collect_liberties(board, &chain).is_empty() {
        undo_play(
            board,
            &PlayDelta {
                at: p,
                placed,
                captures,
            },
        );
        return None;
    }
    Some(PlayDelta {
        at: p,
        placed,
        captures,
    })
}

/// [`apply_play`] の逆操作。
pub fn undo_play(board: &mut Board, delta: &PlayDelta) {
    board.set(delta.at, None);
    for &(p, st) in &delta.captures {
        board.set(p, Some(st));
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
