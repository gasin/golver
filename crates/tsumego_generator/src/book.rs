//! Render only retained puzzles. Every variation starts at the original root.
use super::{coord, solve, Check, Game, Json, OutputMode, Play, Puzzle, Value};
use serde_json::json;
use std::collections::BTreeMap;
use tsumego_core::{Board, Point};

fn frame(board: &Board) -> String {
    (0..16)
        .map(|i| {
            board
                .cell(Point::new(i % 4, i / 4))
                .flatten()
                .map_or('.', |s| {
                    if s.color == tsumego_core::Color::Black {
                        'B'
                    } else {
                        'W'
                    }
                })
        })
        .collect()
}

// Store moves and resulting frames relative to the last decision.
fn variation(
    game: &Game,
    prefix: &[Play],
    from: usize,
    expected: Value,
    budget: u64,
) -> Check<Json> {
    let s = solve(game, prefix, OutputMode::ValueLine, budget)?;
    if s.value != expected {
        return Err("variation value changed");
    }
    let mut moves = vec![];
    let mut frames = vec![];
    for i in from..prefix.len() {
        moves.push(coord(prefix[i]));
        frames.push(frame(
            &game.continue_after(&prefix[..=i], budget, None)?.board,
        ));
    }
    for step in s.line.ok_or("missing variation")?.steps {
        moves.push(coord(step.point));
        frames.push(frame(&step.board));
    }
    Ok(json!({"value":expected.to_string(),"moves":moves,"frames":frames}))
}

pub fn record(p: &Puzzle, budget: u64) -> Check<Json> {
    let setup = p.shape.setup();
    let game = setup.game()?;
    let mut frames = vec![];
    let mut options = BTreeMap::new();
    let moves = &p.solution;
    let goal = p.line.value;
    for i in 0..=moves.len() {
        let state = game.continue_after(&moves[..i], budget, None)?;
        frames.push(frame(&state.board));
        if state.legal_moves.is_empty() != (i == moves.len()) {
            return Err("unexpected line ending");
        }
        if i >= p.line.steps.len() || i % 2 != 0 {
            continue;
        }
        let s = solve(&game, &moves[..i], OutputMode::InitialValues, budget)?;
        if s.value != goal
            || !s
                .initial
                .iter()
                .filter(|(_, v)| *v == goal)
                .map(|&(m, _)| m)
                .eq([moves[i]])
        {
            return Err("expected a unique solution move");
        }
        let mut wrong = BTreeMap::new();
        for (m, v) in s.initial {
            if m == moves[i] {
                continue;
            }
            let mut prefix = moves[..i].to_vec();
            prefix.push(m);
            let mut branch = variation(&game, &prefix, i, v, budget)?;
            if i == 0 && m.is_some_and(|q| p.mistakes.contains(&q)) {
                let r = p
                    .line
                    .refutations
                    .iter()
                    .find(|r| Some(r.mistake) == m)
                    .unwrap();
                if let Some(&(_, alt)) = r.replies.iter().find(|(reply, _)| *reply == moves[0]) {
                    prefix.push(moves[0]);
                    branch["same"] = variation(&game, &prefix, 0, alt, budget)?;
                }
            }
            wrong.insert(coord(m), branch);
        }
        options.insert(i, wrong);
    }
    let steps = p
        .line
        .steps
        .iter()
        .map(|s| {
            let choices: BTreeMap<_, _> =
                s.alternatives.iter().map(|&(m, n)| (coord(m), n)).collect();
            json!({"move":coord(s.play),"legal":s.legal,"choices":choices})
        })
        .collect::<Vec<_>>();
    let coords = |mask| {
        super::shape::points(mask)
            .map(Point::to_sgf)
            .collect::<Vec<_>>()
    };
    let wall: Vec<_> = (0..=4)
        .flat_map(|x| (0..=4).map(move |y| Point::new(x, y)))
        .filter(|p| p.x == 4 || p.y == 4)
        .map(Point::to_sgf)
        .collect();
    Ok(json!({
        "sgf":setup.to_sgf(), "target":p.shape.target.to_sgf(),"turn":p.shape.turn.as_str(),
        "black":coords(p.shape.black),"white":wall,"area":coords(u16::MAX),
        "score":p.line.score,"value":goal.to_string(),"steps":steps,
        "stop":p.line.stop_moves.iter().copied().map(coord).collect::<Vec<_>>(),
        "solution":moves.iter().copied().map(coord).collect::<Vec<_>>(),
        "different_reply_mistakes":p.mistakes.iter().map(|q|q.to_sgf()).collect::<Vec<_>>(),
        "frames":frames,"options":options
    }))
}

pub fn html(records: &[Json]) -> String {
    // SGF and all strings are generated locally. Keep the inline JSON inert.
    let data = json!(records).to_string().replace('<', "\\u003c");
    include_str!("book.html").replace("/* PUZZLES */", &data)
}
