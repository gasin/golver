//! Errors from problem semantics and board validation (no SGF syntax).

use thiserror::Error;

/// Validation failures for [`crate::Problem`] and derived operations (region, play state, static life).
///
/// SGF 読み取り・字句解析の失敗は `tsumego_sgf` クレートの `SgfError` / `LoadProblemError` 側。
///
/// 列挙子を増やす場合は **破壊的変更**（呼び出し側の `match` / [`stable_tag`](ValidationError::stable_tag) / フィクスチャ `case.toml` の `expect.validate` 更新）を伴う。
/// 入力検証の世代を分けたいときは `validate_v2` など別 API を検討する。
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    #[error("TargetMissing")]
    TargetMissing,
    #[error("TargetOnEmpty")]
    TargetOnEmpty,
    #[error("RegionTooLarge")]
    RegionTooLarge,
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
            ValidationError::RegionTooLarge => "RegionTooLarge",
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
