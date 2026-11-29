use super::*;

// Share state transitions with the solver. Check the search separately by
// folding all legal children without ordering, bounds, or search-result caches.
fn exhaustive_value<G: Game>(
    search: &Search<'_, G>,
    position: &Position<G::Board>,
    resources: Resources,
    mut history: Vec<HistoryEntry<G::Board>>,
    mode: Mode,
) -> SearchLine {
    if let Some(result) = search.game.terminal(&position.board) {
        return SearchLine::leaf(result.into(), TraceEnd::Board);
    }
    let mut marker = None;
    let mut may_settle = false;
    if let Some(first) = history.iter().position(|entry| entry.position == *position) {
        let cycle = &history[first..];
        if cycle.iter().any(|entry| entry.played != Move::Pass) {
            return reference_repetition(search, resources, &history, first, mode);
        }
        if matches!(mode, Mode::PassAdjudication) || search.pass_rule == PassRule::FirstRevisit {
            if cycle.len() != 2 {
                return reference_repetition(search, resources, &history, first, mode);
            }
            let value = match mode {
                Mode::Normal | Mode::Opening(_) => {
                    exhaustive_pass_adjudication(search, &position.board)
                }
                Mode::PassAdjudication => Value::Alive,
            };
            return SearchLine::leaf(value, TraceEnd::PassAdjudication);
        }

        let run_start = history
            .iter()
            .rposition(|e| e.played != Move::Pass)
            .map_or(0, |i| i + 1);
        let active = history[run_start..]
            .iter()
            .enumerate()
            .find_map(|(i, e)| e.starts_infinite_pass.map(|span| (run_start + i, span)));
        match active {
            Some((start, PassSpan::Two)) => may_settle = history.len() - start >= 3,
            Some((start, PassSpan::Four)) if history.len() - start >= 6 => {
                return SearchLine::leaf(
                    exhaustive_pass_adjudication(search, &position.board),
                    TraceEnd::PassAdjudication,
                );
            }
            Some((_, PassSpan::Four)) => {}
            None if cycle.len() == 2 => {
                if cycle.iter().all(|e| !e.position.ko_bans.contains(&true)) {
                    history[first].starts_infinite_pass = Some(PassSpan::Two);
                    marker = Some(first);
                }
            }
            None if cycle.len() == 4 => {
                history[first].starts_infinite_pass = Some(PassSpan::Four);
                marker = Some(first + 2);
            }
            None => return reference_repetition(search, resources, &history, first, mode),
        }
    }

    let pass = (!may_settle).then(|| (Move::Pass, position.board.clone()));
    let settlement = may_settle.then(|| {
        let value = if search.pass_rule == PassRule::AttackDuty {
            let (attack, balance, prior) = if position.turn == Side::Attack {
                (position, resources, history.as_slice())
            } else {
                let (last, prefix) = history.split_last().unwrap();
                (&last.position, last.resources, prefix)
            };
            let best = search
                .plays(attack)
                .map(|(m, b)| exhaustive_child(search, attack, balance, m, b, prior, mode).value)
                .min()
                .unwrap_or(Value::Alive);
            if matches!(best, Value::Ko { .. }) {
                best.min(exhaustive_pass_adjudication(search, &position.board))
            } else {
                best
            }
        } else {
            exhaustive_pass_adjudication(search, &position.board)
        };
        SearchLine::leaf(value, TraceEnd::PassAdjudication)
    });
    let mut best = search
        .plays(position)
        .chain(pass)
        .map(|(played, board)| {
            exhaustive_child(search, position, resources, played, board, &history, mode)
        })
        .chain(settlement)
        .min_by(|left, right| {
            let value_order = match position.turn {
                Side::Attack => left.value.cmp(&right.value),
                Side::Defense => right.value.cmp(&left.value),
            };
            value_order
                .then_with(|| match (&left.value, position.turn) {
                    (Value::Alive, Side::Attack) | (Value::Dead, Side::Defense) => {
                        right.moves.len().cmp(&left.moves.len())
                    }
                    _ => left.moves.len().cmp(&right.moves.len()),
                })
                .then_with(|| left.moves.cmp(&right.moves))
        })
        .expect("a pass or settlement is available");
    if let Some(index) = marker {
        best.infinite_passes.insert(0, index);
    }
    best
}

// Construct the raw resource sequences explicitly. The optimized solver
// compares infinite pass streams by their ordering, so equal minimax values
// alone would not verify that the correct physical pair was recorded.
fn reference_repetition<G: Game>(
    search: &Search<'_, G>,
    resources: Resources,
    history: &[HistoryEntry<G::Board>],
    first: usize,
    mode: Mode<'_>,
) -> SearchLine {
    let entry = history[first].resources;
    let value = match resources.cmp(&entry) {
        Ordering::Greater => Value::Alive,
        Ordering::Less => Value::Dead,
        Ordering::Equal => {
            let mut order = TieBreak::default();
            let mut ply = 0;
            while ply < history.len() {
                let e = &history[ply];
                if let Some(span) = e.starts_infinite_pass {
                    order
                        .passes
                        .push(PassConsumption::Infinite(e.position.turn));
                    ply += match span {
                        PassSpan::Two => 2,
                        PassSpan::Four => 4,
                    };
                    continue;
                }
                match e.played {
                    Move::Pass => order.passes.push(PassConsumption::Once(e.position.turn)),
                    Move::Play(p) if e.position.ko_bans[p] => {
                        order.ko_threats.push(e.position.turn)
                    }
                    Move::Play(_) => {}
                }
                ply += 1;
            }
            Value::Ko {
                entry_resources: if search.pass_rule == PassRule::AttackDuty
                    && matches!(mode, Mode::PassAdjudication)
                {
                    entry
                } else {
                    search.initial_resources.add(entry).unwrap()
                },
                tie_break: order,
            }
        }
    };
    SearchLine::leaf(
        value,
        TraceEnd::Repetition {
            first_seen_at: first,
        },
    )
}

fn exhaustive_child<G: Game>(
    search: &Search<'_, G>,
    position: &Position<G::Board>,
    resources: Resources,
    played: Move,
    board: G::Board,
    history: &[HistoryEntry<G::Board>],
    mode: Mode,
) -> SearchLine {
    let mut line = match search.advance(position, resources, played, board).unwrap() {
        Advance::Done(result) => SearchLine::leaf(result.into(), TraceEnd::Board),
        Advance::Next(next, updated) => {
            let mut history = history.to_vec();
            history.push(HistoryEntry {
                position: position.clone(),
                resources,
                played,
                starts_infinite_pass: None,
            });
            exhaustive_value(search, &next, updated, history, mode)
        }
    };
    if matches!(mode, Mode::Normal) {
        line.moves.push_front(played);
    }
    line
}

fn exhaustive_pass_adjudication<G: Game>(search: &Search<'_, G>, board: &G::Board) -> Value {
    let root = Position {
        board: board.clone(),
        turn: Side::Attack,
        ko_bans: search.ko_bans(board, board, Side::Attack),
    };
    let mut has_winning_attack = false;
    for (played, board) in search.plays(&root) {
        let line = exhaustive_child(
            search,
            &root,
            Resources::default(),
            played,
            board,
            &[],
            Mode::PassAdjudication,
        );
        has_winning_attack |= line.value < Value::NEUTRAL_KO;
    }
    if has_winning_attack {
        Value::Dead
    } else {
        Value::Alive
    }
}

struct TwoBoardGame {
    placements: [Option<usize>; 4],
    terminals: [Option<BoardResult>; 2],
}

struct JoiningPathsGame;

impl Game for JoiningPathsGame {
    type Board = usize;

    fn point_count(&self) -> usize {
        3
    }

    fn terminal(&self, board: &usize) -> Option<BoardResult> {
        match board {
            6 => Some(BoardResult::Alive),
            7 => Some(BoardResult::Dead),
            _ => None,
        }
    }

    fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
        match (*board, side, point) {
            (0 | 2, Side::Attack, 0) => Some(3),
            (0, Side::Defense, 1) => Some(2),
            (3, Side::Defense, 2) => Some(4),
            (4, Side::Attack, 0) => Some(5),
            (5, Side::Defense, 0) => Some(4),
            // Passing out of this ko gives the other side a board terminal.
            (4, Side::Defense, 1) => Some(6),
            (5, Side::Attack, 1) => Some(7),
            _ => None,
        }
    }

    fn history_boundary(&self, before: &usize, after: &usize) -> Option<usize> {
        (*before == 3 && *after == 4).then_some(*after)
    }
}

#[test]
fn merged_history_restores_resources_and_consumption_before_using_a_bound() {
    use Move::{Pass, Play};
    let game = JoiningPathsGame;
    let root = Position {
        board: 0,
        turn: Side::Attack,
        ko_bans: vec![true, false, false],
    };
    let initial = Resources {
        passes: 2,
        ko_threats: -1,
    };
    let first = [Play(0), Play(2), Play(0), Play(0), Play(0)];
    let second = [Pass, Play(1), Play(0), Play(2), Play(0), Play(0), Play(0)];
    let first_value = Value::Ko {
        entry_resources: Resources {
            passes: 2,
            ko_threats: 0,
        },
        tie_break: TieBreak {
            passes: vec![],
            ko_threats: vec![Side::Attack, Side::Defense, Side::Attack],
        },
    };
    let second_value = Value::Ko {
        entry_resources: Resources {
            passes: 1,
            ko_threats: -1,
        },
        tie_break: TieBreak {
            passes: vec![PassConsumption::Once(Side::Attack)],
            ko_threats: vec![Side::Defense, Side::Attack],
        },
    };
    let mut search = Search::new(&game, initial, None, false, PassRule::Infinite);
    search.strategy = Strategy::Compare(Comparison::AtLeast(Value::Dead));
    assert_eq!(
        search
            .continuation(&root, &first, Bounds::default())
            .unwrap()
            .value,
        first_value
    );
    assert_eq!(search.stats.get().rebased_cache_hits, 0);
    assert_eq!(
        search
            .continuation(&root, &second, Bounds::default())
            .unwrap()
            .value,
        second_value
    );
    assert_eq!(search.stats.get().rebased_cache_hits, 1);

    search.strategy = Strategy::Compare(Comparison::AtLeast(first_value));
    let line = search
        .continuation(&root, &second, Bounds::default())
        .unwrap();
    assert_eq!(line.value, second_value);
    assert_eq!(line.end, TraceEnd::Repetition { first_seen_at: 5 });
    assert_eq!(search.stats.get().rebased_cache_hits, 1);
}

// At the same irreversible position, both the accumulated resources and
// the ordering of the prefix can differ across histories and adjudications.
#[test]
fn adjudication_restores_growth_bounds_before_comparing_against_neutral() {
    use Move::{Pass, Play};
    let game = JoiningPathsGame;
    let root = Position {
        board: 0,
        turn: Side::Attack,
        ko_bans: vec![true, false, false],
    };
    let direct = [Play(0), Play(2)];
    let after_pass = [Pass, Play(1), Play(0), Play(2)];
    let mut prefix_changed_answer = false;
    for initial_passes in [-1, 0, 1] {
        let initial = Resources {
            passes: initial_passes,
            ko_threats: 0,
        };
        let search = Search::new(&game, initial, None, false, PassRule::Infinite);
        let mut answers = Vec::new();
        for path in [&direct[..], &after_pass[..], &after_pass[..], &direct[..]] {
            let mut position = root.clone();
            let mut resources = Resources::default();
            let mut history = History::default();
            let mut reference_history = Vec::new();
            for &played in path {
                let board = search.board_after(&position, played).unwrap();
                let Advance::Next(next, updated) =
                    search.advance(&position, resources, played, board).unwrap()
                else {
                    panic!()
                };
                reference_history.push(HistoryEntry {
                    position: position.clone(),
                    resources,
                    played,
                    starts_infinite_pass: None,
                });
                search.record_move(&mut history, &position, resources, played, &next, updated);
                position = next;
                resources = updated;
            }
            let mode = Mode::PassAdjudication;
            assert_eq!(position.board, 4);
            assert_eq!(history.boundary().unwrap().ply, path.len());
            let expected = exhaustive_value(&search, &position, resources, reference_history, mode);
            let actual = search
                .value(&position, resources, &mut history, mode, Bounds::default())
                .unwrap();
            answers.push(expected.value >= Value::NEUTRAL_KO);
            assert_eq!(
                actual.value >= Value::NEUTRAL_KO,
                expected.value >= Value::NEUTRAL_KO
            );
        }
        assert!(search.stats.get().rebased_cache_hits >= 2);
        prefix_changed_answer |= answers[0] != answers[1];
    }
    assert!(prefix_changed_answer);
}

impl Game for TwoBoardGame {
    type Board = usize;

    fn point_count(&self) -> usize {
        1
    }

    fn terminal(&self, board: &usize) -> Option<BoardResult> {
        self.terminals[*board]
    }

    fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
        assert_eq!(point, 0);
        self.placements[2 * board + usize::from(side == Side::Defense)]
    }

    fn cached_winning_play(&self, board: &usize, side: Side) -> Option<(usize, usize)> {
        let next = self.place(board, side, 0)?;
        let terminal = if side == Side::Attack {
            BoardResult::Dead
        } else {
            BoardResult::Alive
        };
        (self.terminal(&next) == Some(terminal)).then_some((0, next))
    }

    fn proof_board_id(&self, board: &usize) -> Option<usize> {
        Some(*board)
    }

    fn move_order_key(&self, board: &usize) -> Option<u64> {
        Some(*board as u64)
    }
}

#[test]
fn cached_winning_play_uses_one_move_of_the_budget() {
    let game = TwoBoardGame {
        placements: [Some(1), None, None, None],
        terminals: [None, Some(BoardResult::Dead)],
    };
    let root = Position::initial(0, Side::Attack, 1);
    let resources = Resources::default();
    let (result, stats) = solve_with_stats(&game, &root, resources, 0);
    assert_eq!(result, Err(SolveError::BudgetExceeded));
    assert_eq!(stats.total_moves(), 0);
    let (result, stats) = solve_with_stats(&game, &root, resources, 1);
    assert_eq!(result, Ok(Value::Dead));
    assert_eq!(stats.total_moves(), 1);
}

#[test]
fn specified_moves_stop_at_board_terminal() {
    let game = TwoBoardGame {
        placements: [Some(1), None, None, None],
        terminals: [None, Some(BoardResult::Dead)],
    };
    let root = Position::initial(0, Side::Attack, 1);
    let terminal = Position::initial(1, Side::Defense, 1);
    let resources = Resources::default();
    assert_eq!(
        solve_after(&game, &root, resources, &[Move::Play(0)]),
        Ok(Value::Dead)
    );
    for (root, path) in [
        (&terminal, &[Move::Pass][..]),
        (&root, &[Move::Play(0), Move::Pass][..]),
    ] {
        assert_eq!(
            solve_after(&game, root, resources, path),
            Err(SolveError::MoveAfterLeaf(Move::Pass))
        );
    }
}

#[test]
fn specified_moves_stop_at_repetition() {
    let game = TwoBoardGame {
        placements: [Some(1), None, None, Some(0)],
        terminals: [None; 2],
    };
    let root = Position {
        board: 0,
        turn: Side::Attack,
        ko_bans: vec![true],
    };
    let resources = Resources::default();
    let path = [Move::Play(0), Move::Play(0), Move::Pass];
    assert!(matches!(
        solve_after(&game, &root, resources, &path[..2]),
        Ok(Value::Ko { .. })
    ));
    assert_eq!(
        solve_after(&game, &root, resources, &path),
        Err(SolveError::MoveAfterLeaf(Move::Pass))
    );
}

#[test]
fn settlement_follows_three_clean_passes_after_any_ko_clearing_pass() {
    let game = TwoBoardGame {
        placements: [None; 4],
        terminals: [None; 2],
    };
    for banned in [false, true] {
        let root = Position {
            board: 0,
            turn: Side::Attack,
            ko_bans: vec![banned],
        };
        let report = solve_with_report(&game, &root, Resources::default(), 100);
        let line = report.result.unwrap();
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.end, TraceEnd::PassAdjudication);
        let clearing_plies = usize::from(banned);
        let legal_passes = vec![Move::Pass; clearing_plies + 3];
        assert_eq!(line.moves, legal_passes);
        assert_eq!(line.infinite_passes, [clearing_plies]);
        assert_eq!(
            solve_after(&game, &root, Resources::default(), &legal_passes),
            Ok(Value::Alive)
        );
        let mut extra_pass = legal_passes;
        extra_pass.push(Move::Pass);
        assert_eq!(
            solve_after(&game, &root, Resources::default(), &extra_pass),
            Err(SolveError::IllegalMove(Move::Pass))
        );
    }
}

#[test]
fn a_persistent_ko_ban_keeps_the_four_pass_interval() {
    // A board-preserving placement in this abstract graph leaves the ban
    // present after either side passes. There is never a clean pair.
    let game = TwoBoardGame {
        placements: [Some(0), Some(0), None, None],
        terminals: [None; 2],
    };
    let root = Position {
        board: 0,
        turn: Side::Attack,
        ko_bans: vec![true],
    };
    let balance = Resources::default();
    let with_legacy_rule =
        |path: &[Move]| solve_with_rule(&game, &root, balance, path, None, PassRule::Infinite);
    assert_eq!(with_legacy_rule(&[Move::Pass; 6]), Ok(Value::Alive));
    assert_eq!(
        with_legacy_rule(&[Move::Pass; 7]),
        Err(SolveError::MoveAfterLeaf(Move::Pass))
    );
}

#[test]
fn optimized_search_matches_exhaustive_search_under_each_pass_rule() {
    let mut checked = 0;
    for graph in 0..3usize.pow(4) {
        let placements = std::array::from_fn(|i| match graph / 3usize.pow(i as u32) % 3 {
            0 => None,
            next => Some(next - 1),
        });
        for other_terminal in [None, Some(BoardResult::Alive), Some(BoardResult::Dead)] {
            let game = TwoBoardGame {
                placements,
                terminals: [None, other_terminal],
            };
            for turn in [Side::Attack, Side::Defense] {
                for banned in [false, true] {
                    let root = Position {
                        board: 0,
                        turn,
                        ko_bans: vec![banned],
                    };
                    let initial = Resources {
                        passes: -1,
                        ko_threats: 1,
                    };
                    for rule in [
                        PassRule::FirstRevisit,
                        PassRule::Infinite,
                        PassRule::AttackDuty,
                    ] {
                        if rule == PassRule::AttackDuty
                            && placements
                                .iter()
                                .enumerate()
                                .any(|(i, after)| *after == Some(i / 2))
                        {
                            continue;
                        }
                        let search = Search::new(&game, initial, Some(50_000), true, rule);
                        let expected = exhaustive_value(
                            &search,
                            &root,
                            Resources::default(),
                            Vec::new(),
                            Mode::Normal,
                        );
                        let context = format!(
                            "graph={graph} {other_terminal:?} {turn:?} ko_ban={banned} {rule:?}"
                        );
                        let check_line = |actual: SearchLine, method| {
                            assert_eq!(actual, expected, "{method}: {context}");
                            if let (
                                Value::Ko { tie_break: got, .. },
                                Value::Ko {
                                    tie_break: want, ..
                                },
                            ) = (&actual.value, &expected.value)
                            {
                                assert_eq!(got.passes, want.passes, "{method}: {context}");
                                assert_eq!(got.ko_threats, want.ko_threats, "{method}: {context}");
                            }
                        };
                        let direct = search.continuation(&root, &[], Bounds::default()).unwrap();
                        check_line(direct.line, "direct");
                        let compared =
                            solve_with_report_for_rule(&game, &root, initial, 50_000, rule)
                                .result
                                .unwrap();
                        check_line(compared, "comparison and refinement");
                        let value_only =
                            solve_with_rule(&game, &root, initial, &[], Some(50_000), rule)
                                .unwrap();
                        assert_eq!(value_only, expected.value, "value only: {context}");
                        if rule == PassRule::AttackDuty {
                            let mut guarded = Search::new(&game, initial, Some(50_000), true, rule);
                            guarded.guarded = Some(RefCell::new(HistoryProofs::new(true, true)));
                            check_line(
                                guarded.evaluate(&root, &[]).unwrap().line,
                                "with guarded Alive exclusion",
                            );
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    assert_eq!(checked, 2 * 972 + 192);
}

#[test]
fn extreme_trace_rejects_a_shorter_line_that_requires_an_opponent_mistake() {
    struct GameWithTrap;

    impl Game for GameWithTrap {
        type Board = u8;

        fn point_count(&self) -> usize {
            2
        }

        fn terminal(&self, board: &u8) -> Option<BoardResult> {
            match board {
                4 => Some(BoardResult::Alive),
                5 => Some(BoardResult::Dead),
                _ => None,
            }
        }

        fn place(&self, board: &u8, side: Side, point: usize) -> Option<u8> {
            use Side::{Attack, Defense};
            match (*board, side, point) {
                (0, Defense, 0) => Some(1),
                (0, Defense, 1) => Some(2),
                (0 | 1, Attack, 1) => Some(5),
                (1, Attack, 0) | (3, _, 0) => Some(4),
                (2, _, 0) => Some(3),
                _ => None,
            }
        }
    }

    let root = Position::initial(0, Side::Defense, 2);
    let mut search = Search::new(
        &GameWithTrap,
        Resources::default(),
        None,
        true,
        PassRule::Infinite,
    );
    let expected = exhaustive_value(
        &search,
        &root,
        Resources::default(),
        Vec::new(),
        Mode::Normal,
    );
    assert_eq!(expected.value, Value::Alive);
    assert_eq!(
        expected.moves,
        [
            Move::Play(1),
            Move::Pass,
            Move::Pass,
            Move::Play(0),
            Move::Play(0)
        ]
    );
    assert_eq!(search.evaluate_by_comparison(&root).unwrap().line, expected);
}

// Each row lists moves for the first player and their opponent. The two
// boards after the last row are terminal wins for the first and second player.
struct TraceChoiceGame {
    first: Side,
    placements: &'static [(&'static [usize], &'static [usize])],
}

impl Game for TraceChoiceGame {
    type Board = usize;

    fn point_count(&self) -> usize {
        3
    }

    fn terminal(&self, board: &usize) -> Option<BoardResult> {
        let winner = match board.checked_sub(self.placements.len())? {
            0 => self.first,
            1 => self.first.opponent(),
            _ => unreachable!(),
        };
        Some(match winner {
            Side::Attack => BoardResult::Dead,
            Side::Defense => BoardResult::Alive,
        })
    }

    fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
        let &(first, second) = self.placements.get(*board)?;
        let choices = if self.first == side { first } else { second };
        choices.get(point).copied()
    }
}

#[test]
fn a_ko_clearing_pass_stays_finite_before_the_marked_pair() {
    use Move::{Pass, Play};
    use PassConsumption::{Infinite, Once};

    for first_passer in [Side::Attack, Side::Defense] {
        let game = TraceChoiceGame {
            first: first_passer,
            // Entering board 1 bans its immediate recapture back to board 0.
            // After passing, point 0 exits into the ko between boards 2 and 3.
            placements: &[(&[1], &[1]), (&[2, 0], &[2, 0]), (&[3], &[3]), (&[2], &[2])],
        };
        let other = first_passer.opponent();
        let root = Position::initial(0, other, game.point_count());
        for (passes, order, balance, threats) in [
            (
                3,
                vec![Once(first_passer), Infinite(other)],
                first_passer.defender_sign(),
                [other, first_passer],
            ),
            (
                4,
                vec![Once(first_passer), Infinite(other), Once(other)],
                0,
                [first_passer, other],
            ),
        ] {
            let mut path = vec![Play(0)];
            path.extend(vec![Pass; passes]);
            path.extend([Play(0); 4]);
            let Value::Ko {
                entry_resources,
                tie_break,
            } = solve_after(&game, &root, Resources::default(), &path).unwrap()
            else {
                panic!("the board exit must lead to a balanced ko");
            };
            assert_eq!(
                entry_resources,
                Resources {
                    passes: balance,
                    ko_threats: 0
                }
            );
            assert_eq!(tie_break.passes, order);
            assert_eq!(tie_break.ko_threats, threats);
        }
        assert_eq!(
            solve_after(
                &game,
                &root,
                Resources::default(),
                &[Play(0), Pass, Pass, Pass, Pass, Pass]
            ),
            Err(SolveError::IllegalMove(Pass))
        );
    }
}

#[test]
fn winner_chooses_the_fastest_forced_result_and_loser_delays_it() {
    use Move::{Pass, Play};
    for first in [Side::Attack, Side::Defense] {
        let game = TraceChoiceGame {
            first,
            placements: &[
                (&[1, 2], &[6]),
                (&[5], &[5, 3]),
                (&[5], &[5]),
                (&[4], &[6]),
                (&[5], &[5]),
            ],
        };
        let resources = Resources::default();
        let root = Position::initial(0, first, game.point_count());
        for rule in [PassRule::FirstRevisit, PassRule::Infinite] {
            let search = Search::new(&game, resources, None, true, rule);
            let child = |point| {
                let next = game.place(&0, first, point).unwrap();
                exhaustive_child(
                    &search,
                    &root,
                    resources,
                    Play(point),
                    next,
                    &[],
                    Mode::Normal,
                )
            };
            // Play(0) allows an immediate concession, but its opponent can
            // prolong that branch to five plies. Play(1) guarantees three.
            assert_eq!(child(0).moves.len(), 5);
            let expected = child(1);
            assert_eq!(expected.value, Value::from(game.terminal(&5).unwrap()));
            assert_eq!(expected.moves.len(), 3);
            assert_eq!(expected.moves[1], Pass);
            assert_eq!(
                solve_with_report_for_rule(&game, &root, resources, 10_000, rule).result,
                Ok(expected)
            );
        }
    }
}

#[test]
fn equal_ko_values_choose_the_shorter_line_then_the_first_move_for_either_turn() {
    use Move::Play;
    for first in [Side::Attack, Side::Defense] {
        let game = TraceChoiceGame {
            first,
            // Move 0 takes a two-ply detour before the same ko on boards 3 and 4.
            // Moves 1 and 2 both enter it immediately.
            placements: &[
                (&[1, 3, 3], &[6]),
                (&[5], &[2]),
                (&[3], &[6]),
                (&[5], &[4]),
                (&[3], &[6]),
            ],
        };
        let resources = Resources::default();
        let root = Position::initial(0, first, game.point_count());
        for rule in [PassRule::FirstRevisit, PassRule::Infinite] {
            let search = Search::new(&game, resources, None, true, rule);
            let child = |point| {
                let next = game.place(&0, first, point).unwrap();
                exhaustive_child(
                    &search,
                    &root,
                    resources,
                    Play(point),
                    next,
                    &[],
                    Mode::Normal,
                )
            };
            let detour = child(0);
            let direct = child(1);
            let duplicate = child(2);
            assert!(matches!(direct.value, Value::Ko { .. }));
            assert_eq!(detour.value, direct.value);
            assert_eq!(duplicate.value, direct.value);
            assert_eq!(detour.moves.len(), direct.moves.len() + 2);
            assert_eq!(duplicate.moves.len(), direct.moves.len());
            assert_eq!(
                solve_with_report_for_rule(&game, &root, resources, 10_000, rule).result,
                Ok(direct)
            );
        }
    }
}

#[test]
fn extreme_trace_skips_the_resource_balance_of_an_irrelevant_ko() {
    struct PassOrKoGame;
    impl Game for PassOrKoGame {
        type Board = usize;

        fn point_count(&self) -> usize {
            2
        }

        fn terminal(&self, _: &usize) -> Option<BoardResult> {
            None
        }

        fn place(&self, board: &usize, turn: Side, point: usize) -> Option<usize> {
            match (*board, turn, point) {
                (0, Side::Attack, 1) => Some(2),
                (0, Side::Defense, 0) => Some(1),
                (1, Side::Attack, 0) | (1, Side::Defense, 0 | 1) | (2, Side::Defense, 1) => Some(0),
                _ => None,
            }
        }
    }

    let game = PassOrKoGame;
    let root = Position {
        board: 0,
        turn: Side::Defense,
        ko_bans: vec![true, false],
    };
    let mut moves = [Move::Pass; 8];
    moves[3] = Move::Play(1);
    for ko_threats in [i64::MIN + 16, i64::MIN] {
        let balance = Resources {
            passes: 0,
            ko_threats,
        };
        let report = solve_with_report_for_rule(&game, &root, balance, 1_000, PassRule::Infinite);
        let line = report.result.unwrap();
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.moves, moves);
        assert_eq!(line.end, TraceEnd::PassAdjudication);
        assert_eq!(line.infinite_passes, [1, 5]);
        assert_eq!(solve_after(&game, &root, balance, &moves), Ok(Value::Alive));
        if ko_threats > i64::MIN {
            let search = Search::new(&game, balance, None, true, PassRule::Infinite);
            let reference = exhaustive_value(
                &search,
                &root,
                Resources::default(),
                Vec::new(),
                Mode::Normal,
            );
            assert_eq!(line, reference);
        }
    }
}
