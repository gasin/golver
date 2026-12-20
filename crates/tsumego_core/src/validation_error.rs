//! Errors from problem semantics and board validation (no SGF syntax).

use thiserror::Error;

#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    #[error("TargetMissing")]
    TargetMissing,
    #[error("TargetOnEmpty")]
    TargetOnEmpty,
    #[error("FixedMarkWithoutStone")]
    FixedMarkWithoutStone,
    #[error("PlayerMissing")]
    PlayerMissing,
    #[error("TargetMultiple")]
    TargetMultiple,
    #[error("InvalidCoordinate: {0}")]
    InvalidCoordinate(String),
}

impl ValidationError {
    /// Stable machine-readable tag for manifests and APIs (e.g. `fixtures/sgf/cases/*/case.toml` → `[expect].validate`).
    ///
    /// Must stay in sync with fixture expectations; prefer this over ad-hoc `match` in adapters.
    pub fn stable_tag(&self) -> &'static str {
        match self {
            ValidationError::TargetMissing => "TargetMissing",
            ValidationError::TargetOnEmpty => "TargetOnEmpty",
            ValidationError::FixedMarkWithoutStone => "FixedMarkWithoutStone",
            ValidationError::PlayerMissing => "PlayerMissing",
            ValidationError::TargetMultiple => "TargetMultiple",
            ValidationError::InvalidCoordinate(_) => "InvalidCoordinate",
        }
    }
}

#[cfg(test)]
mod stable_tag_tests {
    use super::*;

    #[test]
    fn stable_tags_match_manifest_convention() {
        assert_eq!(ValidationError::TargetMissing.stable_tag(), "TargetMissing");
        assert_eq!(
            ValidationError::InvalidCoordinate("".into()).stable_tag(),
            "InvalidCoordinate"
        );
    }
}
