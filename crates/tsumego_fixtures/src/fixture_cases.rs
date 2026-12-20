//! Per-case manifests under `fixtures/sgf/cases/<slug>/case.toml`.
//! Keep problem.sgf beside the manifest unless the sgf field points to a shared file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One row of golden expectations, loadable from the `cases/` directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SgfFixtureCase {
    /// Directory name under `fixtures/sgf/cases/`.
    pub slug: String,
    /// Path to `.sgf` relative to `fixtures/sgf/` (for `load_setup`).
    pub file: String,
    pub expected_load: String,
    pub expected_validate: String,
    /// Expected status (Alive, Dead, Unknown, Ko or a dash for skipped analysis).
    pub expected_life: String,
    pub note: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CaseToml {
    /// Path relative to `fixtures/sgf/`. Omit if `problem.sgf` exists next to this file.
    pub sgf: Option<String>,
    pub expect: ExpectToml,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ExpectToml {
    pub load: String,
    pub validate: String,
    pub life: String,
}

impl CaseToml {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }

    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string(self).map_err(|error| error.to_string())
    }
}

/// Load every `fixtures/sgf/cases/*/case.toml` under `fixtures_sgf_root`, sorted by `slug`.
pub fn load_sgf_fixture_cases(fixtures_sgf_root: &Path) -> Result<Vec<SgfFixtureCase>, String> {
    let cases_dir = fixtures_sgf_root.join("cases");
    let read_dir = std::fs::read_dir(&cases_dir)
        .map_err(|e| format!("read_dir {}: {}", cases_dir.display(), e))?;

    let mut dirs: Vec<PathBuf> = read_dir
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();

    dirs.sort();

    let mut out = Vec::new();
    for dir in dirs {
        let slug = dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("invalid case directory name: {}", dir.display()))?
            .to_string();

        let case_toml = dir.join("case.toml");
        if !case_toml.is_file() {
            continue;
        }

        let text = std::fs::read_to_string(&case_toml)
            .map_err(|e| format!("read {}: {}", case_toml.display(), e))?;
        let parsed: CaseToml =
            CaseToml::parse(&text).map_err(|e| format!("parse {}: {}", case_toml.display(), e))?;

        let problem_here = dir.join("problem.sgf");
        let file = if problem_here.is_file() {
            format!("cases/{}/problem.sgf", slug)
        } else if let Some(sgf) = parsed.sgf {
            sgf
        } else {
            return Err(format!(
                "case {:?}: set `sgf = \"...\"` in case.toml or add problem.sgf in this directory",
                slug
            ));
        };

        out.push(SgfFixtureCase {
            slug,
            file,
            expected_load: parsed.expect.load,
            expected_validate: parsed.expect.validate,
            expected_life: parsed.expect.life,
            note: parsed.note,
        });
    }

    if out.is_empty() {
        return Err(format!("no case.toml found under {}", cases_dir.display()));
    }

    Ok(out)
}
