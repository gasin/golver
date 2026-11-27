//! Shared interpretation of `fixtures/sgf/cases/*/ko_rules.toml` for native development tools.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;
use tsumego_core::solver::game_model::{
    Move, PassConsumption, PassRule, Resources, Side, TieBreak, Value,
};
use tsumego_core::{Color, Point, Problem};
use tsumego_sgf::{load_problem_with_move_points, SgfFixtureCase};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum StoneColor {
    B,
    W,
}

impl From<StoneColor> for Color {
    fn from(color: StoneColor) -> Self {
        match color {
            StoneColor::B => Self::Black,
            StoneColor::W => Self::White,
        }
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Pass {
    Once(StoneColor),
    Infinite { repeat: [StoneColor; 2] },
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", deny_unknown_fields)]
pub enum Expected {
    Alive,
    Dead,
    Ko {
        pass_difference: i64,
        ko_threat_difference: i64,
        passes: Vec<Pass>,
        ko_threats: Vec<StoneColor>,
    },
}

impl Expected {
    pub fn value(&self, defender: Color, rule: PassRule, id: &str) -> Value {
        let to_side = |color| {
            if Color::from(color) == defender {
                Side::Defense
            } else {
                Side::Attack
            }
        };
        match self {
            Self::Alive => Value::Alive,
            Self::Dead => Value::Dead,
            Self::Ko {
                pass_difference,
                ko_threat_difference,
                passes,
                ko_threats,
            } => Value::Ko {
                entry_resources: Resources {
                    passes: *pass_difference,
                    ko_threats: *ko_threat_difference,
                },
                tie_break: TieBreak {
                    passes: passes
                        .iter()
                        .map(|pass| match pass {
                            Pass::Once(color) => PassConsumption::Once(to_side(*color)),
                            Pass::Infinite {
                                repeat: [first, second],
                            } => {
                                assert!(
                                    rule == PassRule::Infinite,
                                    "{id}: first_pass_revisit has an infinite pass"
                                );
                                assert_ne!(
                                    first, second,
                                    "{id}: pass period must alternate colors"
                                );
                                PassConsumption::Infinite(to_side(*first))
                            }
                        })
                        .collect(),
                    ko_threats: ko_threats.iter().copied().map(to_side).collect(),
                },
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleExpectations {
    scenarios: BTreeMap<String, Scenario>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    to_play: Option<StoneColor>,
    target: Option<String>,
    pub move_budget: Option<usize>,
    #[serde(default)]
    after: Vec<String>,
    infinite_after: Option<Vec<String>>,
    #[serde(default)]
    pub reference_only: bool,
    pub first_pass_revisit: Expected,
    pub infinite_pass: Expected,
}

fn sgf_point(coordinate: &str) -> Result<Point, String> {
    match coordinate.as_bytes() {
        &[x @ b'a'..=b's', y @ b'a'..=b's'] => Ok(Point::new(x - b'a', y - b'a')),
        _ => Err(format!("invalid SGF point {coordinate:?}")),
    }
}

impl Scenario {
    fn path(&self, rule: PassRule) -> &[String] {
        match rule {
            PassRule::FirstRevisit => &self.after,
            PassRule::Infinite | PassRule::AttackDuty => {
                self.infinite_after.as_deref().unwrap_or(&self.after)
            }
        }
    }

    /// Only scenarios at the initial position in both profiles are root variants.
    pub fn is_root(&self) -> bool {
        self.after.is_empty() && self.path(PassRule::Infinite).is_empty()
    }

    pub fn problem(&self, base: &Problem) -> Result<Problem, String> {
        let mut problem = base.clone();
        if let Some(turn) = self.to_play {
            problem.to_play = turn.into();
        }
        if let Some(target) = &self.target {
            problem.target = sgf_point(target)?;
        }
        Ok(problem)
    }

    /// Indices refer to the caller's XQ order; no sorting or deduplication occurs here.
    pub fn moves(&self, rule: PassRule, points: &[Point]) -> Result<Vec<Move>, String> {
        self.path(rule)
            .iter()
            .map(|played| {
                if played == "pass" {
                    return Ok(Move::Pass);
                }
                let point = sgf_point(played)?;
                points
                    .iter()
                    .position(|&candidate| candidate == point)
                    .map(Move::Play)
                    .ok_or_else(|| format!("{played} is outside XQ"))
            })
            .collect()
    }
}

pub fn load_case_problem(
    fixture_root: &Path,
    case: &SgfFixtureCase,
) -> Result<(Problem, Option<Vec<Point>>), String> {
    let path = fixture_root.join(&case.file);
    load_problem_with_move_points(&path, case.max_region_points)
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub fn load_scenarios(
    fixture_root: &Path,
    slug: &str,
) -> Result<BTreeMap<String, Scenario>, String> {
    let path = fixture_root.join("cases").join(slug).join("ko_rules.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let rules: RuleExpectations =
        toml::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if rules.scenarios.is_empty() {
        return Err(format!("{}: no scenarios", path.display()));
    }
    for (name, row) in &rules.scenarios {
        if row.reference_only
            && (!row.after.is_empty() || row.infinite_after.is_some() || row.move_budget.is_some())
        {
            return Err(format!(
                "{slug}/{name}: reference-only scenario has search options"
            ));
        }
    }
    Ok(rules.scenarios)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario(options: &str) -> Scenario {
        toml::from_str(&format!(
            "{options}\nfirst_pass_revisit = {{ status = 'Alive' }}\ninfinite_pass = {{ status = 'Alive' }}"
        ))
        .unwrap()
    }

    #[test]
    fn an_explicit_empty_infinite_path_does_not_inherit_the_finite_path() {
        let points = [Point::new(1, 0), Point::new(0, 0)];
        let inherited = scenario("after = ['pass', 'ba']");
        let replaced = scenario("after = ['pass', 'ba']\ninfinite_after = []");
        let expected = [Move::Pass, Move::Play(0)];
        assert_eq!(
            inherited.moves(PassRule::Infinite, &points).unwrap(),
            expected
        );
        assert_eq!(
            replaced.moves(PassRule::FirstRevisit, &points).unwrap(),
            expected
        );
        assert!(replaced
            .moves(PassRule::Infinite, &points)
            .unwrap()
            .is_empty());
        assert!(!inherited.is_root());
        assert!(!replaced.is_root());
        assert!(!scenario("infinite_after = ['pass']").is_root());
        assert!(scenario("infinite_after = []").is_root());
        assert!(scenario("reference_only = true").is_root());
    }

    #[test]
    fn paths_respect_the_supplied_domain_and_its_point_order() {
        let ba = Point::new(1, 0);
        let aa = Point::new(0, 0);
        let valid = scenario("after = ['ba']");
        assert_eq!(
            valid.moves(PassRule::Infinite, &[ba, aa]).unwrap(),
            [Move::Play(0)]
        );
        assert_eq!(
            valid.moves(PassRule::Infinite, &[aa, ba]).unwrap(),
            [Move::Play(1)]
        );
        assert_eq!(
            valid.moves(PassRule::Infinite, &[aa]).unwrap_err(),
            "ba is outside XQ"
        );
        assert!(scenario("after = ['zz']")
            .moves(PassRule::Infinite, &[aa])
            .unwrap_err()
            .contains("invalid SGF point"));
    }

    #[test]
    fn turn_and_target_overrides_apply_to_the_variant_only() {
        let base = tsumego_sgf::parse_sgf_to_problem("(;SZ[3]PL[B]AB[aa]AW[ba]TR[aa])", 9).unwrap();
        let edited = scenario("to_play = 'W'\ntarget = 'ba'")
            .problem(&base)
            .unwrap();
        assert_eq!(
            (edited.to_play, edited.target),
            (Color::White, Point::new(1, 0))
        );
        assert_eq!(
            (base.to_play, base.target),
            (Color::Black, Point::new(0, 0))
        );
        assert_eq!(edited.board, base.board);
    }
}
