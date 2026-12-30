//! Minimal SGF lexer + parser. Root node only; (; ... ) with correct bracket skip.

use std::collections::HashSet;

use tsumego_core::{Color, Point, ValidationError};

use crate::error::SgfError;
use crate::LoadProblemError;

/// Raw root node content: size, lists of points, optional PL/TR/MA.
pub struct RootNode {
    pub size: Option<u8>,
    pub black_stones: Vec<Point>,
    pub white_stones: Vec<Point>,
    pub player: Option<Color>,
    pub target: Vec<Point>,
    pub fixed: HashSet<Point>,
    pub move_points: Option<Vec<Point>>,
}

/// Parse "(; ... )" and extract root node properties.
pub fn parse_sgf(s: &str) -> Result<RootNode, LoadProblemError> {
    let s = s.trim();
    if !s.ends_with(')') {
        return Err(SgfError::Parse("missing closing ')'".into()).into());
    }
    let mut it = s.chars().peekable();
    if it.next() != Some('(') {
        return Err(SgfError::Parse("expected '('".into()).into());
    }
    skip_whitespace(&mut it);
    if it.next() != Some(';') {
        return Err(SgfError::Parse("expected ';' after '('".into()).into());
    }
    let mut root = RootNode {
        size: None,
        black_stones: Vec::new(),
        white_stones: Vec::new(),
        player: None,
        target: Vec::new(),
        fixed: HashSet::new(),
        move_points: None,
    };
    parse_node(&mut it, &mut root)?;
    Ok(root)
}

fn parse_node<I: Iterator<Item = char>>(
    it: &mut std::iter::Peekable<I>,
    root: &mut RootNode,
) -> Result<(), LoadProblemError> {
    let mut seen = HashSet::new();
    loop {
        skip_whitespace(it);
        match it.peek().copied() {
            // Only delimiters outside property values end the root node.
            None | Some(')' | '(' | ';') => return Ok(()),
            Some(c) if c.is_ascii_alphabetic() => {
                let id = read_ident(it);
                let values = read_prop_values(it)?;
                if values.is_empty() || !seen.insert(id.clone()) {
                    return Err(
                        SgfError::Parse(format!("missing or duplicate property {id}")).into(),
                    );
                }
                if matches!(id.as_str(), "SZ" | "PL" | "GM") && values.len() != 1 {
                    return Err(SgfError::Parse(format!("expected one value for {id}")).into());
                }
                apply_property(&id, &values, root)?;
            }
            Some(_) => {
                return Err(SgfError::Parse("unexpected character in node".into()).into());
            }
        }
    }
}

fn skip_whitespace<I: Iterator<Item = char>>(it: &mut std::iter::Peekable<I>) {
    while it.peek().map(|c| c.is_whitespace()).unwrap_or(false) {
        it.next();
    }
}

fn read_ident<I: Iterator<Item = char>>(it: &mut std::iter::Peekable<I>) -> String {
    let mut id = String::new();
    while it
        .peek()
        .copied()
        .map(|c| c.is_ascii_alphabetic())
        .unwrap_or(false)
    {
        id.push(it.next().unwrap());
    }
    id
}

fn read_prop_values<I: Iterator<Item = char>>(
    it: &mut std::iter::Peekable<I>,
) -> Result<Vec<String>, LoadProblemError> {
    let mut values = Vec::new();
    loop {
        skip_whitespace(it);
        if it.peek() != Some(&'[') {
            break;
        }
        it.next();
        let mut v = String::new();
        loop {
            match it.next() {
                None => return Err(SgfError::Parse("unterminated [ value".into()).into()),
                Some('\\') => match it.next() {
                    Some(']') => v.push(']'),
                    Some('\\') => v.push('\\'),
                    Some(c) => v.push(c),
                    None => return Err(SgfError::Parse("escape at end".into()).into()),
                },
                Some(']') => break,
                Some(c) => v.push(c),
            }
        }
        values.push(v);
    }
    Ok(values)
}

fn apply_property(
    id: &str,
    values: &[String],
    root: &mut RootNode,
) -> Result<(), LoadProblemError> {
    match id {
        "GM" if values[0].trim() != "1" => {
            return Err(SgfError::Parse("expected GM[1] for Go".into()).into());
        }
        "SZ" => {
            let size = values[0].trim();
            if !size.bytes().all(|b| b.is_ascii_digit()) {
                return Err(SgfError::Parse("invalid SZ value".into()).into());
            }
            root.size = Some(
                size.parse()
                    .map_err(|_| SgfError::Parse("invalid SZ value".into()))?,
            );
        }
        "PL" => {
            root.player = Some(match values[0].trim() {
                "B" => Color::Black,
                "W" => Color::White,
                _ => return Err(SgfError::Parse("PL must be B or W".into()).into()),
            });
        }
        "AB" => root.black_stones = point_list(values)?,
        "AW" => root.white_stones = point_list(values)?,
        "TR" => root.target = point_list(values)?,
        "MA" => root.fixed.extend(point_list(values)?),
        "XQ" if values.len() == 1 && values[0].trim().is_empty() => root.move_points = Some(vec![]),
        "XQ" => root.move_points = Some(point_list(values)?),
        _ => {}
    }
    Ok(())
}

// Preserve first occurrence order, including when rectangles overlap.
// Bounds against SZ are checked after reading the whole node (SZ may come last).
fn point_list(values: &[String]) -> Result<Vec<Point>, LoadProblemError> {
    fn point(raw: &str) -> Result<Point, LoadProblemError> {
        match raw.as_bytes() {
            [x @ b'a'..=b's', y @ b'a'..=b's'] => Ok(Point::new(x - b'a', y - b'a')),
            _ => Err(ValidationError::InvalidCoordinate(format!("invalid SGF point {raw}")).into()),
        }
    }
    let mut seen = HashSet::new();
    let mut points = Vec::new();
    for value in values {
        let raw = value.trim();
        let (start, end) = match raw.split_once(':') {
            Some((a, b)) => (point(a)?, point(b)?),
            None => {
                let p = point(raw)?;
                (p, p)
            }
        };
        if start.x > end.x || start.y > end.y {
            return Err(
                ValidationError::InvalidCoordinate(format!("reversed rectangle {raw}")).into(),
            );
        }
        for y in start.y..=end.y {
            for x in start.x..=end.x {
                let p = Point::new(x, y);
                if seen.insert(p) {
                    points.push(p);
                }
            }
        }
    }
    Ok(points)
}
