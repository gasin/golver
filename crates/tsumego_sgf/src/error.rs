//! SGF / I/O errors separate from [`tsumego_core::ValidationError`].

use thiserror::Error;
use tsumego_core::ValidationError;

/// Low-level SGF read or syntax issues (not problem semantics).
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SgfError {
    #[error("SgfParse: {0}")]
    Parse(String),
    #[error("Io: {0}")]
    Io(String),
}

/// Any failure loading a [`tsumego_core::Problem`] from an SGF source.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LoadProblemError {
    #[error("{0}")]
    Sgf(#[from] SgfError),
    #[error("{0}")]
    Validation(#[from] ValidationError),
}

impl SgfError {
    /// Stable tag for manifests / APIs (`case.toml` → `[expect].load` when load fails at SGF layer).
    pub fn stable_tag(&self) -> &'static str {
        match self {
            SgfError::Parse(_) => "SgfParse",
            SgfError::Io(_) => "Io",
        }
    }
}

impl LoadProblemError {
    /// Stable tag combining SGF and validation failures (`case.toml` → `[expect].load`).
    pub fn stable_tag(&self) -> &'static str {
        match self {
            LoadProblemError::Sgf(e) => e.stable_tag(),
            LoadProblemError::Validation(e) => e.stable_tag(),
        }
    }
}

#[cfg(test)]
mod stable_tag_tests {
    use super::*;

    #[test]
    fn load_error_delegates_tags() {
        let e: LoadProblemError = SgfError::Parse("x".into()).into();
        assert_eq!(e.stable_tag(), "SgfParse");
        let e: LoadProblemError = SgfError::Io("e".into()).into();
        assert_eq!(e.stable_tag(), "Io");
        let e: LoadProblemError = ValidationError::RegionTooLarge.into();
        assert_eq!(e.stable_tag(), "RegionTooLarge");
    }
}
