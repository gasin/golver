//! Region derivation: BFS from target over non-fixed points; check max_region_points.

use std::collections::VecDeque;

use crate::problem::Problem;
use crate::types::Point;
use crate::ValidationError;

/// Set of points that form the local region (target's connected component w.r.t. non-fixed).
#[derive(Clone, Debug)]
pub struct Region {
    pub points: Vec<Point>,
}

/// Result of successful validation: problem is valid and region is bounded.
#[derive(Debug)]
pub struct ValidatedV1 {
    pub region: Region,
}

/// Derive local region from target by BFS. Walls = fixed stones + board edge.
/// Fails if target is empty, or region size > max_region_points.
pub fn derive_region(problem: &Problem) -> Result<Region, ValidationError> {
    let b = &problem.board;
    let target = problem.target;

    if !b.in_bounds(target) {
        return Err(ValidationError::InvalidCoordinate(format!(
            "target ({},{}) out of bounds",
            target.x, target.y
        )));
    }

    if matches!(b.cell(target), Some(None)) {
        return Err(ValidationError::TargetOnEmpty);
    }

    let mut points = Vec::new();
    let mut seen = vec![false; (b.size as usize) * (b.size as usize)];
    let mut queue = VecDeque::new();
    if let Some(idx) = b.index(target) {
        seen[idx] = true;
        queue.push_back(target);
    }

    while let Some(p) = queue.pop_front() {
        points.push(p);
        if points.len() > problem.max_region_points {
            return Err(ValidationError::RegionTooLarge);
        }
        for q in p.neighbors() {
            if !b.in_bounds(q) {
                continue;
            }
            if b.is_wall(q) {
                continue;
            }
            if let Some(i) = b.index(q) {
                if !seen[i] {
                    seen[i] = true;
                    queue.push_back(q);
                }
            }
        }
    }

    if points.is_empty() {
        return Err(ValidationError::TargetOnEmpty);
    }

    Ok(Region { points })
}
