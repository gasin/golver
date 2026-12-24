//! Count consecutive unique decisions in the solution or after a wrong move.
//! After a mistake, a reply counts only if every other reply gives back
//! at least the original value to the player who made the mistake.
use super::{
    engine, Game, MoveRanker, OutputMode, SearchMode, Value, DEFAULT_CNN_MIN_CANDIDATES, MAX_WORK,
};
use crate::Point;

pub struct ForcedStep {
    pub play: Option<Point>,
    pub legal: usize,
    /// Each optimal move and how many forced decisions it yields, including
    /// this decision if it is the side being scored.
    pub alternatives: Vec<(Option<Point>, usize)>,
}

pub struct ForcedLine {
    pub value: Value,
    pub score: usize,
    pub steps: Vec<ForcedStep>,
    /// Empty at a terminal. Otherwise the starting player has a choice here.
    pub stop_moves: Vec<Option<Point>>,
    pub work: u64,
    pub refutations: Vec<Refutation>,
}

pub struct Refutation {
    pub mistake: Point,
    pub value: Value,
    pub replies: Vec<(Option<Point>, Value)>,
    pub score: usize,
    pub steps: Vec<ForcedStep>,
    /// All replies still punishing the mistake at the first non-unique turn.
    pub stop_moves: Vec<Option<Point>>,
}

struct Path {
    score: usize,
    passes: usize,
    reverse: Vec<ForcedStep>,
    stop_moves: Vec<Option<Point>>,
}

impl Path {
    // Keep playing if a further decision is available. A terminal has no
    // width and ranks after every nonterminal choice at the same score.
    fn priority(&self, compare_width: bool) -> (std::cmp::Reverse<usize>, usize, usize) {
        let width = if compare_width && !self.stop_moves.is_empty() {
            self.stop_moves.len()
        } else {
            usize::MAX
        };
        (std::cmp::Reverse(self.score), width, self.passes)
    }
}

fn walk(
    prefix: &mut Vec<engine::Move>,
    target: Value,
    moves: Vec<(engine::Move, Value)>,
    original: Option<Value>,
    read: &mut impl FnMut(&[engine::Move]) -> Result<(Value, Vec<(engine::Move, Value)>), &'static str>,
    point: &impl Fn(engine::Move) -> Option<Point>,
) -> Result<Path, &'static str> {
    let counted = prefix.len() % 2 == usize::from(original.is_some());
    let legal = moves.len();
    // The loss can point either way in Dead < Ko < Alive. A second
    // punishment (e.g. ko instead of death) also breaks uniqueness.
    let mut candidates: Vec<_> = moves
        .into_iter()
        .filter_map(|(m, v)| {
            let eligible = match original {
                Some(root) if counted => v.cmp(&root) == target.cmp(&root),
                _ => v == target,
            };
            eligible.then_some(m)
        })
        .collect();
    candidates.sort_by_key(|m| match m {
        engine::Move::Play(q) => *q,
        engine::Move::Pass => usize::MAX,
    });
    if legal != 0 && candidates.is_empty() {
        return Err("no move preserves the reported value");
    }
    if legal == 0 || (counted && candidates.len() != 1) {
        return Ok(Path {
            score: 0,
            passes: 0,
            reverse: Vec::new(),
            stop_moves: candidates.into_iter().map(point).collect(),
        });
    }
    // The optional refutation scorer counts punishments, not player decisions.
    let priority = |path: &Path| path.priority(original.is_none());
    let mut best: Option<(engine::Move, Path)> = None;
    let mut alternatives = Vec::new();
    for m in candidates {
        prefix.push(m);
        let (v, next) = read(prefix)?;
        if v != target {
            return Err("continuation value changed");
        }
        let mut path = walk(prefix, target, next, original, read, point)?;
        prefix.pop();
        path.score += usize::from(counted);
        path.passes += usize::from(m == engine::Move::Pass);
        alternatives.push((point(m), path.score));
        if best
            .as_ref()
            .is_none_or(|(_, b)| priority(&path) < priority(b))
        {
            best = Some((m, path));
        }
    }
    let (selected, mut path) = best.unwrap();
    path.reverse.push(ForcedStep {
        play: point(selected),
        legal,
        alternatives,
    });
    Ok(path)
}

/// An exact unique non-pass opening and the wrong moves requiring a
/// different reply. The optional value is absent for an illegal reply.
pub struct PuzzleOpening {
    pub answer: Point,
    pub value: Value,
    pub mistakes: Vec<(Point, Option<Value>)>,
}

impl Game {
    /// A tie, a terminal or a best pass returns None. Budget exhaustion
    /// is an error. An empty mistakes list indicates an obvious solution.
    pub fn puzzle_opening(
        &self,
        work: u64,
        verification: u64,
    ) -> Result<Option<PuzzleOpening>, &'static str> {
        if !(1..=MAX_WORK).contains(&work) || !(1..=MAX_WORK).contains(&verification) {
            return Err("invalid work limit");
        }
        let search = |limit, mode| {
            self.configured_search(
                limit,
                mode,
                Some(MoveRanker::bundled()),
                DEFAULT_CNN_MIN_CANDIDATES,
                0,
                SearchMode::OnDemand,
            )
        };
        let Some((q, value)) = search(work, OutputMode::InitialValues)?
            .unique_placement(self.root)
            .map_err(|e| {
                if e == "work limit reached" {
                    "screen budget"
                } else {
                    e
                }
            })?
        else {
            return Ok(None);
        };
        let answer = engine::Move::Play(q);
        let mut preview = self.new_search(verification);
        let (_, moves, _) = preview.continuation(self.root, &[], None)?;
        let mut mistakes = vec![];
        let mut used = 0;
        for m in moves {
            if m == answer {
                continue;
            }
            let Some(mistake) = self.movement(m) else {
                continue;
            };
            let (_, replies, _) = preview.continuation(self.root, &[m], None)?;
            let left = verification
                .checked_sub(used + preview.metrics().evaluations())
                .ok_or("work limit reached")?;
            if replies.is_empty() {
                continue;
            }
            if !replies.contains(&answer) {
                mistakes.push((mistake, None));
                continue;
            }
            // Uniqueness already establishes a loss on this move. Test just
            // the reply at the answer, preserving the actual two-ply history.
            if left == 0 {
                return Err("work limit reached");
            }
            let mut probe = search(left, OutputMode::Value)?;
            let (_, _, result) =
                probe.continuation(self.root, &[m, answer], Some(OutputMode::Value))?;
            let alt = result.expect("value requested")?.value;
            used += probe.metrics().evaluations();
            let punished = match self.root.turn {
                engine::Side::Defense => alt < value,
                engine::Side::Attack => alt > value,
            };
            if !punished {
                mistakes.push((mistake, Some(alt)));
            }
        }
        mistakes.sort_by_key(|(p, _)| (p.y, p.x));
        Ok(Some(PuzzleOpening {
            answer: self.point(q),
            value,
            mistakes,
        }))
    }

    /// A shared work limit covers all prefixes. A partial maximum is not a score.
    pub fn forced_line(&self, work: u64) -> Result<Option<ForcedLine>, &'static str> {
        self.score_puzzle(work, false)
    }

    /// Also examine all wrong board plays when the first move is unique.
    pub fn score_puzzle(
        &self,
        work: u64,
        refutations: bool,
    ) -> Result<Option<ForcedLine>, &'static str> {
        if !(1..=MAX_WORK).contains(&work) {
            return Err("invalid work limit");
        }
        let run = || {
            let mut left = work;
            let mut read = |prefix: &[engine::Move]| {
                let mut search = self.configured_search(
                    left,
                    OutputMode::InitialValues,
                    Some(MoveRanker::bundled()),
                    DEFAULT_CNN_MIN_CANDIDATES,
                    0,
                    SearchMode::OnDemand,
                )?;
                let (_, legal, output) =
                    search.continuation(self.root, prefix, Some(OutputMode::InitialValues))?;
                left = left
                    .checked_sub(search.metrics().evaluations())
                    .ok_or("work limit reached")?;
                let solution = output.unwrap()?;
                let moves = solution.initial.ok_or("work limit reached")?;
                if moves.len() != legal.len()
                    || !legal.iter().all(|m| moves.iter().any(|(x, _)| x == m))
                {
                    return Err("incomplete legal moves");
                }
                Ok((solution.value, moves))
            };
            let (value, moves) = read(&[])?;
            let point = |m| self.movement(m);
            let mut path = walk(
                &mut Vec::new(),
                value,
                moves.clone(),
                None,
                &mut read,
                &point,
            )?;
            path.reverse.reverse();
            let mut lines = Vec::new();
            if refutations && path.score > 0 {
                for (m, loss) in moves {
                    let Some(mistake) = point(m) else { continue };
                    if loss == value {
                        continue;
                    }
                    let mut prefix = vec![m];
                    let (actual, replies) = read(&prefix)?;
                    if actual != loss {
                        return Err("continuation value changed");
                    }
                    let mut branch = walk(
                        &mut prefix,
                        loss,
                        replies.clone(),
                        Some(value),
                        &mut read,
                        &point,
                    )?;
                    branch.reverse.reverse();
                    lines.push(Refutation {
                        mistake,
                        value: loss,
                        replies: replies.into_iter().map(|(m, v)| (point(m), v)).collect(),
                        score: branch.score,
                        steps: branch.reverse,
                        stop_moves: branch.stop_moves,
                    });
                }
                lines.sort_by_key(|r| (r.mistake.y, r.mistake.x));
            }
            Ok(ForcedLine {
                value,
                score: path.score,
                steps: path.reverse,
                stop_moves: path.stop_moves,
                work: work - left,
                refutations: lines,
            })
        };
        #[cfg(not(target_arch = "wasm32"))]
        let result = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(32 * 1024 * 1024)
                .spawn_scoped(scope, run)
                .map_err(|_| "could not start forced search")?
                .join()
                .map_err(|_| "forced search panicked")?
        });
        #[cfg(target_arch = "wasm32")]
        let result = run();
        match result {
            Ok(line) => Ok(Some(line)),
            Err("work limit reached") => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::Move::{Pass, Play};
    use Value::{Alive, Dead};

    #[test]
    fn opponent_maximizes_only_among_equal_values() {
        let mut read = |prefix: &[engine::Move]| {
            Ok((
                Alive,
                match prefix {
                    [Play(0)] => vec![(Play(1), Alive), (Play(2), Alive), (Play(3), Dead)],
                    [Play(0), Play(1)] => vec![(Play(4), Alive), (Pass, Alive)],
                    [Play(0), Play(2)] => vec![(Play(4), Dead), (Pass, Alive)],
                    [Play(0), Play(2), Pass] => vec![],
                    _ => panic!("unexpected branch"),
                },
            ))
        };
        let point = |m| match m {
            Play(x) => Some(Point::new(x as u8, 0)),
            Pass => None,
        };
        let path = walk(
            &mut vec![],
            Alive,
            vec![(Play(0), Alive), (Pass, Dead)],
            None,
            &mut read,
            &point,
        )
        .unwrap();
        assert_eq!(path.score, 2);
        assert_eq!(path.reverse[1].play, point(Play(2)));
        assert_eq!(
            path.reverse[1].alternatives,
            [(point(Play(1)), 0), (point(Play(2)), 1)]
        );
        assert_eq!(path.reverse[0].play, None);
    }

    #[test]
    fn equal_runs_prefer_a_narrower_player_choice_before_pass_count() {
        let point = |m| match m {
            Play(x) => Some(Point::new(x as u8, 0)),
            Pass => None,
        };
        let mut read = |prefix: &[engine::Move]| {
            let replies = match prefix {
                [Play(0), Play(1)] => vec![(Play(4), Alive), (Play(5), Alive), (Pass, Alive)],
                [Play(0), Play(2)] => vec![],
                [Play(0), Pass] => vec![(Play(4), Alive), (Pass, Alive)],
                _ => panic!("must stop at the first player choice"),
            };
            Ok((Alive, replies))
        };
        let path = walk(
            &mut vec![Play(0)],
            Alive,
            vec![(Play(1), Alive), (Play(2), Alive), (Pass, Alive)],
            None,
            &mut read,
            &point,
        )
        .unwrap();
        assert_eq!(path.score, 0);
        assert_eq!(path.reverse[0].play, None);
        assert_eq!(path.stop_moves, [point(Play(4)), None]);
    }

    #[test]
    fn a_weaker_punishment_still_breaks_uniqueness() {
        let ko = super::super::tests::small_ko()
            .forced_line(1000)
            .unwrap()
            .unwrap()
            .value;
        for (original, loss) in [(Alive, Dead), (Dead, Alive)] {
            let path = walk(
                &mut vec![Play(0)],
                loss,
                vec![(Play(1), loss), (Play(2), ko), (Pass, original)],
                Some(original),
                &mut |_| panic!("two replies already refute"),
                &|_| None,
            )
            .unwrap();
            assert_eq!(path.score, 0);
            assert_eq!(path.stop_moves.len(), 2);
        }
    }

    #[test]
    fn unresolved_reply_is_not_a_shorter_reply() {
        let mut read = |prefix: &[engine::Move]| match prefix.last() {
            Some(Play(1)) => Ok((Dead, vec![])),
            _ => Err("work limit reached"),
        };
        let result = walk(
            &mut vec![Play(0)],
            Dead,
            vec![(Play(1), Dead), (Pass, Dead)],
            None,
            &mut read,
            &|_| None,
        );
        assert!(matches!(result, Err("work limit reached")));
    }
}
