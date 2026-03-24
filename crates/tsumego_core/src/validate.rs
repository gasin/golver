//! Input validation: SGF / [`Problem`](crate::Problem) constraints → derived [`Region`](crate::Region).
//!
//! Does **not** run life/death or search; see [`crate::solver`].

use crate::problem::Problem;
use crate::region::{derive_region, ValidatedV1};
use crate::validation_error::ValidationError;

/// Validates input: problem layout and region derivation only.
pub fn validate_v1(problem: Problem) -> Result<ValidatedV1, ValidationError> {
    let region = derive_region(&problem)?;
    Ok(ValidatedV1 { region })
}
