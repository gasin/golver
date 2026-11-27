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
    let mut it = s.chars().peekable();
    if it.next() != Some('(') {
        return Err(SgfError::Parse("expected '('".into()).into());
    }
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
    loop {
        skip_whitespace(it);
        match it.peek().copied() {
            None | Some(')') => return Ok(()),
            Some('(') => {
                it.next();
                skip_whitespace(it);
                if it.next() != Some(';') {
                    return Err(SgfError::Parse("expected ';' in variation".into()).into());
                }
                parse_node(it, root)?;
                skip_whitespace(it);
                if it.next() != Some(')') {
                    return Err(SgfError::Parse("expected ')'".into()).into());
                }
                continue;
            }
            Some(';') => {
                it.next();
                continue;
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let id = read_ident(it);
                let values = read_prop_values(it)?;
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
        "SZ" => {
            if let Some(v) = values.first() {
                let n: u8 = v
                    .trim()
                    .parse()
                    .map_err(|_| SgfError::Parse("invalid SZ value".into()))?;
                root.size = Some(n);
            }
        }
        "AB" => {
            for v in values {
                for pt in parse_point_list(v, root.size)? {
                    root.black_stones.push(pt);
                }
            }
        }
        "AW" => {
            for v in values {
                for pt in parse_point_list(v, root.size)? {
                    root.white_stones.push(pt);
                }
            }
        }
        "PL" => {
            if let Some(v) = values.first() {
                root.player = Some(match v.trim() {
                    "B" => Color::Black,
                    "W" => Color::White,
                    _ => return Err(SgfError::Parse("PL must be B or W".into()).into()),
                });
            }
        }
        "TR" => {
            for v in values {
                for pt in parse_point_list(v, root.size)? {
                    root.target.push(pt);
                }
            }
        }
        "MA" => {
            for v in values {
                for pt in parse_point_list(v, root.size)? {
                    root.fixed.insert(pt);
                }
            }
        }
        "XQ" => {
            let points = root.move_points.get_or_insert_with(Vec::new);
            for value in values {
                if !value.trim().bytes().all(|ch| (b'a'..=b's').contains(&ch)) {
                    return Err(SgfError::Parse("invalid XQ move point".into()).into());
                }
                points.extend(parse_point_list(value, root.size)?);
            }
        }
        _ => {}
    }
    Ok(())
}

fn parse_point_list(s: &str, size: Option<u8>) -> Result<Vec<Point>, LoadProblemError> {
    let s = s.trim();
    let mut pts = Vec::new();
    let mut chars = s.chars().peekable();
    while chars.peek().is_some() {
        let (x, y) = read_one_point(&mut chars)?;
        let pt = Point::new(x, y);
        if let Some(sz) = size {
            if x >= sz || y >= sz {
                return Err(ValidationError::InvalidCoordinate(format!(
                    "point ({},{}) out of SZ {}",
                    x, y, sz
                ))
                .into());
            }
        }
        pts.push(pt);
    }
    Ok(pts)
}

/// Read one SGF point (two letters, e.g. "dd") and advance iterator.
fn read_one_point<I: Iterator<Item = char>>(
    it: &mut std::iter::Peekable<I>,
) -> Result<(u8, u8), LoadProblemError> {
    let c1 = it
        .next()
        .ok_or_else(|| SgfError::Parse("expected point".into()))?;
    let c2 = it
        .next()
        .ok_or_else(|| SgfError::Parse("expected point (second char)".into()))?;
    let x = (c1 as u8).saturating_sub(b'a');
    let y = (c2 as u8).saturating_sub(b'a');
    if x > 18 || y > 18 {
        return Err(ValidationError::InvalidCoordinate(format!(
            "SGF point {}{} out of range",
            c1, c2
        ))
        .into());
    }
    Ok((x, y))
}
