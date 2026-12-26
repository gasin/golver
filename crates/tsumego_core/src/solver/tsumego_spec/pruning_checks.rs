//! Compare the public continuation path with a less pruned search.
//! Both paths still share the DFPN, legality and repetition implementations.
use super::*;
use engine::Bypass;

const REFERENCE: Bypass = Bypass {
    moves: true,
    regions: true,
    enclosure: true,
    bent_four: true,
    shared_eye: true,
    pocket: true,
};

fn points(s: &str) -> Vec<Point> {
    assert_eq!(s.len() % 2, 0);
    s.as_bytes()
        .chunks_exact(2)
        .map(|p| Point::new(p[0] - b'a', p[1] - b'a'))
        .collect()
}

fn fixture(row: &str) -> Game {
    fixture_on(9, row)
}

fn fixture_on(size: u8, row: &str) -> Game {
    // Case ID, turn, black, white, target representatives, move area.
    let fields: Vec<_> = row.split_whitespace().collect();
    let turn = match fields[1] {
        "B" => Color::Black,
        "W" => Color::White,
        _ => panic!("{row}"),
    };
    let mut board = Board::new(size);
    for (field, color) in [(fields[2], Color::Black), (fields[3], Color::White)] {
        for p in points(field) {
            board.set(
                p,
                Some(Stone {
                    color,
                    fixed: false,
                }),
            );
        }
    }
    Game::new(&board, turn, &points(fields[4]), &points(fields[5])).unwrap()
}

fn values(game: &mut Game, prefix: &[Option<Point>], bypass: Bypass) -> Option<Solution> {
    game.grid.bypass = bypass;
    let state = game
        .continue_after(prefix, 5_000_000, Some(OutputMode::InitialValues))
        .unwrap();
    let mut result = state
        .report
        .unwrap()
        .solution
        .filter(|s| s.initial_complete)?;
    result.initial.sort_by_key(|(p, _)| p.map(|q| (q.y, q.x)));
    let mut legal = state.legal_moves;
    legal.sort_by_key(|p| p.map(|q| (q.y, q.x)));
    assert!(result.initial.iter().map(|(p, _)| *p).eq(legal));
    Some(result)
}

const FOUR_CHAINS: &str =
    "661 W badaeaebaceccded fafbfcfdaebecedeeefe badaaccd aaabacadbabbbcbdcacbcccddadbdcddeaebeced";

#[test]
#[ignore = "requires GOLVER_MULTI_CASES, see docs/VERIFICATION.md"]
fn compare_multi_corpus() {
    let input = std::fs::read_to_string(std::env::var("GOLVER_MULTI_CASES").unwrap()).unwrap();
    let (mut complete, mut incomplete, mut mismatches, mut moves, mut ko, mut roots) =
        (0, 0, 0, 0, 0, 0);
    for row in input.lines() {
        let mut game = fixture(row);
        let Some(a) = values(&mut game, &[], Bypass::default()) else {
            incomplete += 1;
            eprintln!("incomplete default {row}");
            continue;
        };
        let Some(b) = values(&mut game, &[], REFERENCE) else {
            incomplete += 1;
            eprintln!("incomplete reference {row}");
            continue;
        };
        complete += 1;
        moves += b.initial.len();
        ko += b
            .initial
            .iter()
            .filter(|(_, v)| matches!(v, Value::Ko(_)))
            .count();
        roots += usize::from(matches!(b.value, Value::Ko(_)));
        if a.value != b.value || a.initial != b.initial {
            mismatches += 1;
            eprintln!(
                "difference {row} {:?} {:?} {:?} {:?}",
                a.value, b.value, a.initial, b.initial
            );
        }
    }
    eprintln!("{complete} complete, {incomplete} incomplete, {mismatches} mismatches, {moves} moves, {ko} ko moves, {roots} ko roots");
    assert!(complete > 0);
    assert_eq!((incomplete, mismatches), (0, 0));
}

#[test]
fn killing_each_chain_separately_does_not_prove_a_joint_kill() {
    let mut game = fixture(FOUR_CHAINS);
    let bc = Some(Point::new(1, 2));
    let bd = Some(Point::new(1, 3));
    for goal in ["ba", "da", "ac", "cd"] {
        let mut single = fixture(&FOUR_CHAINS.replace("badaaccd", goal));
        assert_eq!(
            values(&mut single, &[bc], REFERENCE).unwrap().value,
            Value::Dead
        );
    }
    for prefix in [&[][..], &[bc], &[bc, bd]] {
        let reference = values(&mut game, prefix, REFERENCE).unwrap();
        assert_eq!(reference.value.to_string(), "Ko(0,-1/2,0,-1/4)");
        let normal = Bypass::default();
        for mode in [
            normal,
            Bypass {
                moves: true,
                ..normal
            },
            Bypass {
                regions: true,
                ..normal
            },
            Bypass {
                enclosure: true,
                ..normal
            },
            Bypass {
                bent_four: true,
                ..normal
            },
            Bypass {
                shared_eye: true,
                ..normal
            },
            Bypass {
                pocket: true,
                ..normal
            },
        ] {
            let actual = values(&mut game, prefix, mode).unwrap();
            assert_eq!(actual.value, reference.value);
            assert_eq!(actual.initial, reference.initial);
        }
    }
}

#[test]
fn capture_then_paid_recapture_does_not_restore_a_target() {
    let mut game =
        fixture("ko W abacba bbcaaebecedeeaebecedee abba aaabacadbabbbcbdcacbcccddadbdcdd");
    let at = |s: &str| Some(points(s)[0]);
    let prefix = [at("aa"), at("ba")];
    let after = game.continue_after(&prefix, 100_000, None).unwrap();
    assert_eq!(after.targets, points("ab"));
    assert_eq!(
        after.board.cell(points("ba")[0]).flatten().unwrap().color,
        Color::Black
    );
    for n in 0..=2 {
        let a = values(&mut game, &prefix[..n], Bypass::default()).unwrap();
        let b = values(&mut game, &prefix[..n], REFERENCE).unwrap();
        assert_eq!(a.value, b.value);
        assert_eq!(a.initial, b.initial);
    }
}

#[test]
fn after_partial_capture_enclosure_can_hide_legal_replies() {
    let mut game = fixture("closed W abacba bbcaaebecedadbdcddde abba aaabacadbabbbcbdcacbcccd");
    let capture = [Some(Point::new(0, 0))];
    let a = values(&mut game, &capture, Bypass::default()).unwrap();
    let b = values(&mut game, &capture, REFERENCE).unwrap();
    let open = values(
        &mut game,
        &capture,
        Bypass {
            enclosure: true,
            ..Bypass::default()
        },
    )
    .unwrap();
    assert_eq!(open.initial, b.initial);
    assert_eq!(a.value, b.value);
    assert_eq!(a.value, Value::Dead);
    assert!(a.initial.is_empty());
    assert!(b.initial.iter().any(|(m, _)| *m == Some(Point::new(1, 0))));
}

#[test]
fn joining_two_targets_keeps_both_representatives() {
    let mut game =
        fixture("merge B abacba aebecedeeaebecedee abba aaabacadbabbbcbdcacbcccddadbdcdd");
    let join = [Some(Point::new(1, 1))];
    let after = game.continue_after(&join, 100_000, None).unwrap();
    assert_eq!(after.targets, points("baab"));
    let a = values(&mut game, &join, Bypass::default()).unwrap();
    let b = values(&mut game, &join, REFERENCE).unwrap();
    assert_eq!(a.value, b.value);
    assert_eq!(a.initial, b.initial);
}

#[test]
fn proof_cost_training_skips_closed_roots_and_unfinished_proofs() {
    let encode = |samples: OrderExamples| {
        let mut bytes = Vec::new();
        samples.write(&mut bytes).unwrap();
        bytes
    };
    let empty = encode(OrderExamples::default());
    // Two separate eyes at aa and ca.
    let closed = fixture_on(5, "eyes B badaabbbcbdb ee ba aabacadaabbbcbdb");
    assert_eq!(encode(closed.collect_proof_costs(4096).unwrap()), empty);
    let open = fixture_on(
        5,
        "triangle W cabbcbacbc dadbccdcadbdcd ca aaabacbabbbccacb",
    );
    assert_eq!(encode(open.collect_proof_costs(1).unwrap()), empty);
    assert!(encode(open.collect_proof_costs(4096).unwrap()).len() > empty.len());
}

#[test]
fn trapped_atari_does_not_preempt_a_winning_revisit() {
    let mut game = fixture_on(
        5,
        "revisit B bbacbd aaabbccbdbebecedddcd aa aabacadaeaabbbcbdbebacbcccdcecadbdcdddedaebecedeee",
    );
    // White is in atari after cc. Playing bc captures cc and dc, restoring
    // the initial position before Black can take the target.
    let dc = Point::new(3, 2);
    let cc = Point::new(2, 2);
    let bc = Point::new(1, 2);
    let prefix = [Some(dc), None, Some(cc)];
    for bypass in [REFERENCE, Bypass::default()] {
        let result = values(&mut game, &prefix, bypass).unwrap();
        assert_eq!(result.value, Value::Alive);
        assert!(result.initial.contains(&(Some(bc), Value::Alive)));
        let cycle = game
            .continue_after(&[Some(dc), None, Some(cc), Some(bc)], 100_000, None)
            .unwrap();
        assert_eq!(cycle.report.unwrap().solution.unwrap().value, Value::Alive);
        assert_eq!(
            cycle.revisits,
            [Revisit {
                first_seen_at: 0,
                after: 4,
                reason: RevisitReason::PassBalance(1)
            }]
        );
        for mode in [OutputMode::Value, OutputMode::ValueLine] {
            let state = game.continue_after(&prefix, 100_000, Some(mode)).unwrap();
            assert_eq!(state.report.unwrap().solution.unwrap().value, Value::Alive);
        }
    }
}

#[test]
fn trapped_atari_without_the_earlier_visit_keeps_the_move_list_open() {
    // Same stones and turn as after dc, pass, cc above, but no prior visit.
    let mut game = fixture_on(
        5,
        "fresh W bbacbddccc aaabcbdbebecedddcd aa aabacadaeaabbbcbdbebacbcccdcecadbdcdddedaebecedeee",
    );
    let bc = Point::new(1, 2);
    let report = game.solve(100_000, OutputMode::Value).unwrap();
    assert_eq!(report.solution.unwrap().value, Value::Dead);
    assert_eq!(report.generated_moves, 0);
    let solution = game
        .solve(100_000, OutputMode::ValueLine)
        .unwrap()
        .solution
        .unwrap();
    assert_eq!(solution.value, Value::Dead);
    assert!(!solution.line.unwrap().steps.is_empty());
    let moves = values(&mut game, &[], Bypass::default()).unwrap();
    assert!(moves.initial.contains(&(Some(bc), Value::Dead)));
    assert!(moves.initial.contains(&(None, Value::Dead)));
    let reference = values(&mut game, &[], REFERENCE).unwrap();
    assert_eq!(moves.initial, reference.initial);
}
