//! Shared regression fixtures for integration tests and the local editor.

mod fixture_cases;

pub use fixture_cases::{load_sgf_fixture_cases, CaseToml, ExpectToml, SgfFixtureCase};

/// Location of the SGF fixtures in this checkout.
pub fn sgf_fixture_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf")
}
