//! Compare the public continuation path with a less pruned search.
//! Both paths still share the DFPN, legality and repetition implementations.
use super::*;
use engine::Bypass;

const REFERENCE: Bypass = Bypass {
    moves: true,
    #[cfg(feature = "wall-dame")]
    wall_dame: true,
    #[cfg(feature = "wall-dame-areas")]
    wall_dame_areas: true,
    regions: true,
    enclosure: true,
    pocket_links: true,
    bent_four: true,
    shared_eye: true,
    miai: true,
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

#[test]
fn wall_replies_preserve_exact_values_after_replay() {
    use serde_json::{json, Value as Json};

    fn exact(v: Value) -> Json {
        match v {
            Value::Ko(parts) => json!(parts.map(|r| r.to_string())),
            _ => json!(v.status_name()),
        }
    }

    let fixtures: Vec<Json> =
        serde_json::from_str(include_str!("../../../../../fixtures/tsumego-spec.json")).unwrap();
    for id in ["wall-capture", "wall-single", "wall-area", "wall-distant"] {
        let f = fixtures.iter().find(|f| f["id"] == id).unwrap();
        let rows = f["board"].as_array().unwrap();
        let mut board = Board::new(rows.len() as u8);
        for (y, row) in rows.iter().enumerate() {
            for (x, cell) in row.as_str().unwrap().bytes().enumerate() {
                let color = match cell {
                    b'B' => Color::Black,
                    b'W' => Color::White,
                    b'.' => continue,
                    _ => panic!("invalid board in {id}"),
                };
                board.set(
                    Point::new(x as u8, y as u8),
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        let turn = match f["turn"].as_str().unwrap() {
            "B" => Color::Black,
            "W" => Color::White,
            _ => panic!("invalid turn in {id}"),
        };
        let point = |q: &Json| {
            let [p]: [Point; 1] = points(q.as_str().unwrap()).try_into().unwrap();
            p
        };
        let list = |key: &str| {
            f[key]
                .as_array()
                .unwrap()
                .iter()
                .map(point)
                .collect::<Vec<_>>()
        };
        let mut game = Game::new(&board, turn, &list("targets"), &list("move_points")).unwrap();
        let prefix: Vec<_> = f["prefix"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| (!q.is_null()).then(|| point(q)))
            .collect();
        let [x, y]: [Point; 2] = list("wall_reply").try_into().unwrap();
        let mut exchange = prefix.clone();
        exchange.extend([Some(x), Some(y)]);
        if id == "wall-single" {
            // This move now ends the game. Check the cutoff before replaying
            // the hypothetical reply solely to verify its geometry.
            let cut = game
                .continue_after(
                    &exchange[..prefix.len() + 1],
                    100_000,
                    Some(OutputMode::Value),
                )
                .unwrap();
            assert!(cut.legal_moves.is_empty());
            assert_eq!(cut.report.unwrap().solution.unwrap().value, Value::Dead);
            game.grid.bypass.enclosure = true;
        }
        let after = game.continue_after(&exchange, 100_000, None).unwrap();
        game.grid.bypass = Bypass::default();
        assert_eq!(
            after.board.cell(x).unwrap().is_none(),
            id == "wall-capture",
            "{id}"
        );
        assert_eq!(
            x.x.abs_diff(y.x) + x.y.abs_diff(y.y) > 1,
            id == "wall-distant",
            "{id}"
        );

        // Only change the wall rules. Omission from the search must not remove
        // a legal move from InitialValues or alter its history-dependent value.
        let off = Bypass {
            #[cfg(feature = "wall-dame")]
            wall_dame: true,
            ..Bypass::default()
        };
        let modes = [
            ("off", off, true),
            #[cfg(feature = "wall-dame")]
            (
                "D4",
                Bypass {
                    #[cfg(feature = "wall-dame-areas")]
                    wall_dame_areas: true,
                    ..Bypass::default()
                },
                matches!(id, "wall-area" | "wall-distant"),
            ),
            #[cfg(feature = "wall-dame-areas")]
            ("D4+D5", Bypass::default(), false),
        ];
        for (mode, bypass, keep) in modes {
            game.grid.bypass = bypass;
            let candidates = game
                .new_search(100_000, ProofMode::Disabled)
                .candidates_after(game.root, &game.engine_moves(&prefix).unwrap());
            assert_eq!(
                candidates.into_iter().any(|m| game.movement(m) == Some(x)),
                keep,
                "{id} {mode}"
            );
            let result = values(&mut game, &prefix, bypass).expect("complete initial values");
            assert!(
                result.initial.iter().any(|(q, _)| *q == Some(x)),
                "{id} {mode}"
            );
            assert_eq!(exact(result.value), f["value"], "{id} {mode}");
            let mut initial = json!({});
            for (q, v) in result.initial {
                let key = q.map_or_else(
                    || "pass".to_owned(),
                    |p| format!("{}{}", char::from(b'a' + p.x), char::from(b'a' + p.y)),
                );
                initial[key] = exact(v);
            }
            assert_eq!(initial, f["initial"], "{id} {mode}");
            let root = game
                .continue_after(&prefix, 100_000, Some(OutputMode::Value))
                .unwrap()
                .report
                .unwrap()
                .solution
                .unwrap();
            assert_eq!(root.value, result.value, "{id} {mode}");
        }
    }
}

const FOUR_CHAINS: &str =
    "661 W badaeaebaceccded fafbfcfdaebecedeeefe badaaccd aaabacadbabbbcbdcacbcccddadbdcddeaebeced";

// Count the full reference list, including moves behind a joint cutoff.
// Stop replay at the production terminal even if the reference can continue.
fn compare_position(game: &mut Game, row: &str, prefix: &[Option<Point>]) -> (Solution, bool) {
    let check = |game: &mut Game, bypass| {
        values(game, prefix, bypass).unwrap_or_else(|| panic!("incomplete {row} at {prefix:?}"))
    };
    let actual = check(game, Bypass::default());
    let reference = check(game, REFERENCE);
    assert_eq!(actual.value, reference.value, "{row} {prefix:?}");
    if actual.initial.is_empty() && !reference.initial.is_empty() {
        let mut bypass = Bypass::default();
        match actual.value {
            Value::Dead => bypass.enclosure = true,
            Value::Alive => bypass.miai = true,
            Value::Ko(_) => panic!("unexpected ko cutoff {row} {prefix:?}"),
        }
        let open = check(game, bypass);
        assert_eq!(open.value, reference.value, "{row} {prefix:?}");
        assert_eq!(open.initial, reference.initial, "{row} {prefix:?}");
    } else {
        assert_eq!(actual.initial, reference.initial, "{row} {prefix:?}");
    }
    (reference, actual.initial.is_empty())
}

#[test]
#[ignore = "requires GOLVER_MULTI_CASES, see docs/VERIFICATION.md"]
fn compare_multi_corpus() {
    check_corpus(false);
}

#[test]
#[ignore = "requires GOLVER_MULTI_CASES from multi_cases --ko"]
fn compare_multi_ko_corpus() {
    check_corpus(true);
}

fn check_corpus(ko_corner: bool) {
    let input = std::fs::read_to_string(std::env::var("GOLVER_MULTI_CASES").unwrap()).unwrap();
    let (mut complete, mut moves, mut ko, mut roots) = (0, 0, 0, 0);
    let (mut captures, mut recaptures) = (0, 0);
    let capture = Some(Point::new(0, 0));
    let recapture = Some(Point::new(1, 0));
    for row in input.lines() {
        let mut game = fixture(row);
        let (root, terminal) = compare_position(&mut game, row, &[]);
        complete += 1;
        moves += root.initial.len();
        ko += root
            .initial
            .iter()
            .filter(|(_, v)| matches!(v, Value::Ko(_)))
            .count();
        roots += usize::from(matches!(root.value, Value::Ko(_)));
        if ko_corner && !terminal && game.root.turn == engine::Side::Attack {
            let (after, done) = compare_position(&mut game, row, &[capture]);
            assert!(root.initial.contains(&(capture, after.value)), "{row}");
            captures += 1;
            if !done {
                let (paid, _) = compare_position(&mut game, row, &[capture, recapture]);
                assert!(after.initial.contains(&(recapture, paid.value)), "{row}");
                recaptures += 1;
            }
        }
    }
    eprintln!("{complete} roots, {moves} first moves, {ko} ko moves, {roots} ko roots");
    assert!(complete > 0);
    if ko_corner {
        eprintln!("{captures} after capture, {recaptures} after paid recapture");
        assert_eq!(
            complete,
            2 * 729,
            "expected both turns for every ko filling"
        );
        assert!(roots > 0 && ko > 0 && recaptures > 0);
    }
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
        assert_eq!(reference.value.to_string(), "Ko(0,-1/2)");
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
                miai: true,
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
fn partial_capture_closes_the_room_even_with_a_ko_recapture() {
    let mut game = fixture("closed W abacba bbcaaebecedadbdcddde abba aaabacadbabbbcbdcacbcccd");
    let capture = [Some(Point::new(0, 0))];
    let a = values(&mut game, &capture, Bypass::default()).unwrap();
    let b = values(&mut game, &capture, REFERENCE).unwrap();
    // K1 now closes the board. Reopen it to check the complete reply
    // list, including the paid recapture, against the reference.
    assert_eq!(a.value, b.value);
    assert_eq!(a.value, Value::Dead);
    assert!(a.initial.is_empty());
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
    assert!(b.initial.iter().all(|(_, value)| *value == Value::Dead));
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
fn miai_life_ends_play_for_both_turns() {
    // The corner aa touches neither white nor an external liberty.
    // White can divide the eye space at either ba or ab.
    for turn in ["B", "W"] {
        let mut game = fixture_on(
            6,
            &format!("miai {turn} eaebecedaebecede dabbcbdbbcccdcadbdcddd bb aabacadaabbbcbdbacbcccdcadbdcddd"),
        );
        let result = values(&mut game, &[], Bypass::default()).unwrap();
        assert_eq!(result.value, Value::Alive);
        assert!(result.initial.is_empty());
        assert!(game.continue_after(&[None], 100_000, None).is_err());
        let reference = values(&mut game, &[], REFERENCE).unwrap();
        assert_eq!(reference.value, result.value);
        assert!(!reference.initial.is_empty());
    }
}

#[test]
fn miai_life_keeps_the_entering_move_with_a_second_target() {
    // White bb closes the corner pocket. The separate target ff is in atari.
    let mut game = fixture_on(
        6,
        "miai W efeaebecedaebecede ffdacbdbbcccdcadbdcddd ffcb fffeaabacadaabbbcbdbacbcccdcadbdcddd",
    );
    let bb = Some(Point::new(1, 1));
    let before = values(&mut game, &[], Bypass::default()).unwrap();
    assert!(before.initial.contains(&(bb, Value::Alive)));
    let after = values(&mut game, &[bb], Bypass::default()).unwrap();
    assert_eq!(after.value, Value::Alive);
    assert!(after.initial.is_empty());
    let reference = values(&mut game, &[bb], REFERENCE).unwrap();
    assert_eq!(reference.value, after.value);
    assert!(!reference.initial.is_empty());
}

#[test]
fn miai_connection_ends_play_at_either_turn() {
    for (size, row) in [
        // bb can reach the permanent cc chain through cb or bc.
        (5, "wall B abbaacbdcadb bbcc bb bbbccbcc"),
        // Two different permanent chains on opposite sides of dd.
        (7, "two B bcccdcecfcbecedeeefe bdddfd dd bdcdddedfd"),
        // Each chain supplies one corner eye. cb and bc stay outside both.
        (
            4,
            "eyes B da baabbbccdccd bb aabacadaabbbcbdbacbcccdcadbdcddd",
        ),
    ] {
        for turn in ["B", "W"] {
            let mut game = fixture_on(size, &row.replace(" B ", &format!(" {turn} ")));
            let result = values(&mut game, &[], Bypass::default()).unwrap();
            assert_eq!(result.value, Value::Alive);
            assert!(result.initial.is_empty());
            assert!(game.continue_after(&[None], 100_000, None).is_err());

            let reference = values(&mut game, &[], REFERENCE).unwrap();
            assert_eq!(result.value, reference.value);
            assert!(!reference.initial.is_empty());
            if turn == "B" {
                assert!(reference.initial.iter().all(|(_, v)| *v == Value::Alive));
            }
        }
    }
}

#[test]
fn miai_connection_ends_play_before_a_reference_revisit() {
    // Black da can connect to ba or fa after eb captures ea.
    // The unmarked pair eb/ec could be taken if play continued.
    let game = fixture_on(7, "cycle B badafa eadbfbdcfced da bacadaeafaebec");
    check_miai_revisit(game, Point::new(2, 0));
}

#[test]
fn miai_extension_ends_play_before_a_reference_revisit() {
    // Black can join at ea or make a second eye at ad. The detached
    // pair eb/ec does not need a marker for the miai rule to apply.
    let game = fixture(
        "cycle B bacadafagaiaabbbcbgbhbibbcbd eadbfbccdcfcgchciccdddedfdgdhdidbecedeeefegeheieafbfcfdfefffgfhfif bafa aabacadafagahaiaabbbcbebgbhbibacbcecadbdaeea",
    );
    check_miai_revisit(game, Point::new(0, 3));
}

fn check_miai_revisit(mut game: Game, immediate: Point) {
    let eb = Some(Point::new(4, 1));
    let ea = Some(Point::new(4, 0));
    let path = [Some(Point::new(4, 2)), None, eb, ea];
    let normal = Bypass::default();
    let root = values(&mut game, &[], normal).unwrap();
    let before = values(&mut game, &path[..2], normal).unwrap();
    assert_eq!(root.value, Value::Alive);
    assert_eq!(before.value, Value::Alive);
    assert!(before.initial.contains(&(eb, Value::Alive)));

    let cut = values(&mut game, &path[..3], normal).unwrap();
    assert_eq!(cut.value, Value::Alive);
    assert!(cut.initial.is_empty());
    let replay = game.continue_after(&path[..3], 100_000, None).unwrap();
    assert!(replay.revisits.is_empty() && replay.legal_moves.is_empty());
    assert_eq!(
        game.continue_after(&path, 100_000, None).err(),
        Some("move after the end of the game")
    );

    for bypass in [
        Bypass {
            miai: true,
            ..normal
        },
        REFERENCE,
    ] {
        // The return would restore the opening, where Black already
        // had a one-move win. Check it independently of the miai rule.
        let win = values(&mut game, &[Some(immediate)], bypass).unwrap();
        assert_eq!(win.value, Value::Alive);
        assert!(win.initial.is_empty());
        let opening = values(&mut game, &[], bypass).unwrap();
        assert_eq!(opening.value, root.value);
        assert_eq!(opening.initial, root.initial);
        let open = values(&mut game, &path[..2], bypass).unwrap();
        assert_eq!(open.value, before.value);
        assert!(open.initial.contains(&(eb, Value::Dead)));
        let continued = values(&mut game, &path[..3], bypass).unwrap();
        assert_eq!(continued.value, Value::Dead);
        assert!(continued.initial.contains(&(ea, Value::Dead)));
        let end = game.continue_after(&path, 100_000, None).unwrap();
        assert_eq!(end.report.unwrap().solution.unwrap().value, Value::Dead);
        assert_eq!(
            end.revisits,
            [Revisit {
                first_seen_at: 0,
                after: 4,
                reason: RevisitReason::PassBalance(-1),
            }]
        );
    }
}

const TRAPPED_ATARI: &str =
    "one B eaabbbebacbcecedbecedeeeafbf dacbdbccdcadbdcdddae db aabacaabbbcbacbcccadaeaf";

#[test]
fn trapped_atari_is_a_board_terminal_for_both_turns() {
    // White can extend at ca, but Black captures next at ba or aa.
    // If Black plays aa first instead, White lives.
    for row in [
        TRAPPED_ATARI,
        "three B eaabbbebacecadedbecedeeebf badacbdbbcccdcbdcddd db aabacaabbbcbacbcccadaeaf",
    ] {
        for turn in ["B", "W"] {
            let mut game = fixture_on(6, &row.replace(" B ", &format!(" {turn} ")));
            let result = values(&mut game, &[], Bypass::default()).unwrap();
            assert_eq!(result.value, Value::Dead);
            assert!(result.initial.is_empty());
            assert!(game.continue_after(&[None], 100_000, None).is_err());

            let reference = values(&mut game, &[], REFERENCE).unwrap();
            assert_eq!(reference.value, result.value);
            if turn == "B" {
                assert!(reference
                    .initial
                    .contains(&(Some(Point::new(0, 0)), Value::Alive)));
            }
        }
    }
}

#[test]
fn trapped_atari_keeps_the_move_that_reaches_the_terminal() {
    let mut game = fixture_on(
        6,
        "life B eaebecedbecedeeebf dadbdcbdcddd db aaabacadaeafbabbbccacbcc",
    );
    for line in ["abadbbcbbcaeacccaf", "bbcbabbaadccacbc"] {
        let prefix: Vec<_> = points(line).into_iter().map(Some).collect();
        let (last, before) = prefix.split_last().unwrap();
        let prior = values(&mut game, before, Bypass::default()).unwrap();
        assert!(prior.initial.contains(&(*last, Value::Dead)));
        let after = values(&mut game, &prefix, Bypass::default()).unwrap();
        assert_eq!(after.value, Value::Dead);
        assert!(after.initial.is_empty());
        let reference = values(&mut game, &prefix, REFERENCE).unwrap();
        assert_eq!(after.value, reference.value);
        assert!(!reference.initial.is_empty());
    }
}

#[test]
fn trapped_atari_ends_play_before_a_reference_revisit() {
    let mut game = fixture_on(
        5,
        "revisit B bbacbd aaabbccbdbebecedddcd aa aabacadaeaabbbcbdbebacbcccdcecadbdcdddedaebecedeee",
    );
    let dc = Point::new(3, 2);
    let cc = Point::new(2, 2);
    let bc = Point::new(1, 2);
    let prefix = [Some(dc), None, Some(cc)];
    let cycle = [Some(dc), None, Some(cc), Some(bc)];

    // A1 ends play at cc in every mode, including replay without a solve.
    for mode in [
        None,
        Some(OutputMode::Value),
        Some(OutputMode::ValueLine),
        Some(OutputMode::InitialValues),
    ] {
        let state = game.continue_after(&prefix, 100_000, mode).unwrap();
        assert!(state.legal_moves.is_empty());
        assert!(state.revisits.is_empty());
        let result = state.report.unwrap().solution.unwrap();
        assert_eq!(result.value, Value::Dead);
        if mode == Some(OutputMode::InitialValues) {
            assert!(result.initial_complete && result.initial.is_empty());
        }
        if mode == Some(OutputMode::ValueLine) {
            let line = result.line.unwrap();
            assert!(line.steps.is_empty());
            assert_eq!(line.end, End::Board);
        }
    }
    assert_eq!(
        game.continue_after(&cycle, 100_000, None).err(),
        Some("move after the end of the game")
    );

    // Isolate A1's known difference from unrestricted play. White bc
    // captures cc and dc and wins by returning to the initial position.
    let reference = values(&mut game, &prefix, REFERENCE).unwrap();
    assert_eq!(reference.value, Value::Alive);
    assert!(reference.initial.contains(&(Some(bc), Value::Alive)));
    let replay = game.continue_after(&cycle, 100_000, None).unwrap();
    assert_eq!(replay.report.unwrap().solution.unwrap().value, Value::Alive);
    assert_eq!(
        replay.revisits,
        [Revisit {
            first_seen_at: 0,
            after: 4,
            reason: RevisitReason::PassBalance(1),
        }]
    );
}

#[test]
fn sealed_groups_with_one_direct_liberty_agree_with_reference() {
    // Black ac takes just ad, so a ko recapture must be considered.
    for turn in ["B", "W"] {
        let mut game = fixture_on(
            6,
            &format!("one {turn} dadbdcbdcdddaebecede bacaabbbcbbcccad bbad aabacaabbbcbacbcccad"),
        );
        let early = values(&mut game, &[], Bypass::default()).unwrap();
        assert_eq!(early.value, Value::Dead);
        assert!(early.initial.is_empty());
        let reference = values(&mut game, &[], REFERENCE).unwrap();
        assert!(!reference.initial.is_empty());
        assert_eq!(reference.value, early.value);
    }
}

#[test]
fn sealed_groups_share_the_pocket_test_across_marker_sets() {
    // aa-ab is a two-point pocket. Keeping ca empty isolates da.
    for goals in ["ba", "da", "bada"] {
        for turn in ["B", "W"] {
            let mut game = fixture(&format!(
                "room {turn} badabbcbacbcccdc dbeaebecedadbdcddd {goals} aabacadaabbbcbdbacbcccdc"
            ));
            let result = values(&mut game, &[], Bypass::default()).unwrap();
            assert!(result.initial.is_empty());
            assert_eq!(result.value, Value::Dead);
            assert_eq!(
                values(&mut game, &[], REFERENCE).unwrap().value,
                result.value
            );
        }
    }
}

#[test]
fn sealed_groups_use_the_real_chain_around_an_invaded_pocket() {
    // The attackers block aa, but dc is still a potential eye: ec
    // can connect to the enclosing chain through ed without filling dc.
    for goals in ["ca", "caec"] {
        let mut game = fixture(&format!("invaded B cacbdbacbccceccddd badaeaabbbebadbdfafbfcfdfeaebecedeee {goals} aabacadaeaabbbcbdbebacbcccdcecadbdcddded"));
        let result = values(&mut game, &[], Bypass::default()).unwrap();
        assert!(!result.initial.is_empty());
        assert_eq!(result.value, Value::Alive);
        assert_eq!(
            values(&mut game, &[], REFERENCE).unwrap().value,
            result.value
        );
    }
}

#[test]
fn losing_a_chain_can_open_external_air_for_another_target() {
    // Outside XQ, a captured stone leaves a permanent vacancy. Counting
    // every marked chain as a fixed boundary changes these first moves
    // despite preserving both root optima.
    for (row, first) in [
        (
            "split B acbcdadbdc adbdcdddeaebeced acda aaabacbabbbccacbccdc",
            "bb",
        ),
        (
            "split W acbcdadbdc adbdcdddeaebeced acda aaabacbabbbccacbccdc",
            "ab",
        ),
        (
            "span W acbacbdb adbdcdddeaebeced accb aaabacbabbbccacbccdadc",
            "ca",
        ),
    ] {
        let mut game = fixture(row);
        let expected = values(&mut game, &[], REFERENCE).unwrap();
        assert!(expected
            .initial
            .contains(&(Some(points(first)[0]), Value::Alive)));
        let actual = values(&mut game, &[], Bypass::default()).unwrap();
        assert_eq!(actual.value, expected.value, "{row}");
        assert_eq!(actual.initial, expected.initial, "{row}");
    }
}

#[test]
fn miai_extension_ends_play_on_entry_with_multiple_markers() {
    // corner5x4-71118-ba-B. After ab, cb and cc each secure a second eye.
    let mut game = fixture(
        "extend B bacadaeaebecad fafbfcfdaebecedeeefe baad aaabacadbabbbcbdcacbcccddadbdcddeaebeced",
    );
    let prefix = points("dcbdbbbcab")
        .into_iter()
        .map(Some)
        .collect::<Vec<_>>();
    let off = Bypass {
        miai: true,
        ..Bypass::default()
    };
    let result = values(&mut game, &prefix, Bypass::default()).unwrap();
    assert_eq!(result.value, Value::Alive);
    assert!(result.initial.is_empty());
    let mut past = prefix.clone();
    past.push(None);
    assert!(game.continue_after(&past, 100_000, None).is_err());
    let before = values(&mut game, &prefix[..4], Bypass::default()).unwrap();
    assert!(before.initial.contains(&(prefix[4], Value::Alive)));
    let reference = values(&mut game, &prefix, off).unwrap();
    assert!(!reference.initial.is_empty());
    assert!(reference.initial.iter().all(|(_, v)| *v == Value::Alive));
}

#[test]
fn miai_extension_works_for_both_turns_with_an_unmarked_chain() {
    // Same layout as the five-move prefix above, now with fresh history.
    for turn in ["B", "W"] {
        let row = format!(
            "two {turn} bacadaeaabbbebdcecad fafbbcfcbdfdaebecedeeefe baad aabacadaeaabbbcbdbebacbcccdcecadbdcddded"
        );
        let mut game = fixture(&row);
        let actual = values(&mut game, &[], Bypass::default()).unwrap();
        assert_eq!(actual.value, Value::Alive);
        assert!(actual.initial.is_empty());
        let reference = values(&mut game, &[], REFERENCE).unwrap();
        assert_eq!(actual.value, reference.value);
        assert!(!reference.initial.is_empty());

        let mut detached = fixture(&row.replace(" baad ", " ba "));
        let cut = values(&mut detached, &[], Bypass::default()).unwrap();
        assert_eq!(cut.value, Value::Alive);
        assert!(cut.initial.is_empty());
        let open = values(&mut detached, &[], REFERENCE).unwrap();
        assert_eq!(open.value, cut.value);
        assert!(!open.initial.is_empty());
    }
}
