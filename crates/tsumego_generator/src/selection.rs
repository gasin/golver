//! Screen one joint-target problem at a time, then deduplicate the full pool.
use super::{shape::Shape, Args, Check, Play};
use std::cmp::Reverse;
use std::collections::BTreeMap;
use tsumego_core::solver::tsumego_spec::{ForcedLine, Game, OutputMode, Solution, Value};
use tsumego_core::Point;

pub(super) struct Puzzle {
    pub(super) shape: Shape,
    pub(super) key: [u32; 4],
    pub(super) line: ForcedLine,
    pub(super) mistakes: Vec<(Point, Option<Value>)>,
    pub(super) solution: Vec<Play>,
}

pub(super) fn solve(game: &Game, moves: &[Play], mode: OutputMode, budget: u64) -> Check<Solution> {
    let state = game.continue_after(moves, budget, Some(mode))?;
    let solution = state
        .report
        .and_then(|r| r.solution)
        .ok_or("incomplete continuation")?;
    if mode == OutputMode::InitialValues && !solution.initial_complete {
        return Err("incomplete initial values");
    }
    Ok(solution)
}

// Follow every value-preserving branch, including ties, with the original history.
pub(super) fn short_finish(
    game: &Game,
    path: &mut Vec<Play>,
    value: Value,
    budget: u64,
) -> Check<bool> {
    if path.len() == 3 {
        return Ok(game
            .continue_after(path, budget, None)?
            .legal_moves
            .is_empty());
    }
    let s = solve(game, path, OutputMode::InitialValues, budget)?;
    if s.value != value {
        return Err("continuation value changed");
    }
    if s.initial.is_empty() {
        return Ok(true);
    }
    if !s.initial.iter().any(|&(_, v)| v == value) {
        return Err("missing optimal move");
    }
    for (m, v) in s.initial {
        if v != value {
            continue;
        }
        path.push(m);
        let found = short_finish(game, path, value, budget)?;
        path.pop();
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn same_opening(s: &Solution, answer: Point, value: Value) -> bool {
    s.value == value
        && s.initial
            .iter()
            .filter(|(_, v)| *v == value)
            .map(|&(m, _)| m)
            .eq([Some(answer)])
}

fn replaceable(shape: Shape, answer: Point, value: Value, budget: u64) -> Check<bool> {
    let mut pending = Ok(false);
    for edited in shape.replacements() {
        let game = edited.joint_setup().game()?;
        match solve(&game, &[], OutputMode::InitialValues, budget) {
            Ok(s) => {
                if same_opening(&s, answer, value) {
                    return Ok(true);
                }
            }
            Err(e) => pending = Err(e),
        }
    }
    pending
}

// Only the starting player's decisions count: plies 1, 3 and 5.
pub(super) const MIN_FORCED_DECISIONS: usize = 3;

pub(super) enum Decision {
    Reject(&'static str),
    Keep(Box<Puzzle>),
}

pub(super) fn assess(shape: Shape, args: &Args) -> Check<Decision> {
    let game = shape.joint_setup().game()?;
    let budget = args.verify_budget;
    let Some(opening) = game.puzzle_opening(args.budget, budget).map_err(|e| {
        if e == "work limit reached" {
            "refutation budget"
        } else {
            e
        }
    })?
    else {
        return Ok(Decision::Reject("no_unique_placement"));
    };
    let (answer, value, mistakes) = (opening.answer, opening.value, opening.mistakes);
    if mistakes.is_empty() {
        return Ok(Decision::Reject("obvious"));
    }
    if short_finish(&game, &mut vec![Some(answer)], value, budget)? {
        return Ok(Decision::Reject("short"));
    }
    if answer.x < 4 {
        if let Some(crop) = shape.cropped() {
            let small = solve(
                &crop.joint_setup().game()?,
                &[],
                OutputMode::InitialValues,
                budget,
            )?;
            if same_opening(&small, answer, value) {
                return Ok(Decision::Reject("same_as_4x4"));
            }
        }
    }
    if replaceable(shape, answer, value, budget)? {
        return Ok(Decision::Reject("replaceable"));
    }
    if !matches_original_opening(shape, answer, value, budget)? {
        return Ok(Decision::Reject("joint_opening_changed"));
    }
    let line = game.forced_line(args.budget)?.ok_or("screen budget")?;
    if line.value != value || line.steps.first().and_then(|s| s.play) != Some(answer) {
        return Err("opening changed on verification");
    }
    if line.score < MIN_FORCED_DECISIONS {
        return Ok(Decision::Reject("early_choice"));
    }
    let key = shape.after_first(&game.continue_after(&[Some(answer)], budget, None)?.board);
    let mut solution: Vec<_> = line.steps.iter().map(|s| s.play).collect();
    if !line.stop_moves.is_empty() {
        let rest = solve(&game, &solution, OutputMode::ValueLine, budget)?;
        if rest.value != line.value {
            return Err("tail value changed");
        }
        solution.extend(
            rest.line
                .ok_or("incomplete tail")?
                .steps
                .iter()
                .map(|s| s.point),
        );
    }
    Ok(Decision::Keep(Box::new(Puzzle {
        shape,
        key,
        line,
        mistakes,
        solution,
    })))
}

// The joint game determines the answer and every continuation. Require
// the original single-chain problem to have the same unique opening.
pub(super) fn matches_original_opening(
    shape: Shape,
    answer: Point,
    value: Value,
    budget: u64,
) -> Check<bool> {
    if !shape.has_multiple_chains() {
        return Ok(true);
    }
    let original = solve(
        &shape.single_setup().game()?,
        &[],
        OutputMode::InitialValues,
        budget,
    )?;
    Ok(same_opening(&original, answer, value))
}

pub(super) fn contains(long: &Puzzle, short: &Puzzle) -> bool {
    if long.line.value != short.line.value {
        return false;
    }
    long.solution
        .windows(short.solution.len())
        .enumerate()
        .any(|(k, w)| {
            (long.shape.turn == short.shape.turn) == (k % 2 == 0)
                && (w == short.solution
                    || w.iter()
                        .map(|m| m.map(|p| Point::new(p.y, p.x)))
                        .eq(short.solution.iter().copied()))
        })
}

pub(super) fn select(mut pool: Vec<Puzzle>, counts: &mut BTreeMap<String, usize>) -> Vec<Puzzle> {
    pool.sort_by_key(|p| {
        (
            Reverse(p.solution.len()),
            Reverse(p.line.score),
            p.shape.black.count_ones(),
            p.shape.black,
            p.shape.turn.as_str(),
        )
    });
    let mut openings = Vec::new();
    let mut kept = Vec::new();
    for p in pool {
        let opening = (p.shape.turn, p.key, p.line.value);
        if openings.contains(&opening) {
            *counts.entry("converging".into()).or_default() += 1;
            continue;
        }
        openings.push(opening);
        if kept.iter().any(|q| contains(q, &p)) {
            *counts.entry("included".into()).or_default() += 1;
            continue;
        }
        kept.push(p);
    }
    kept
}
