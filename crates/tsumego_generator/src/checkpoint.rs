//! Reuse completed screens across interrupted, extended or higher-budget runs.
//! A survivor is cheap to store as a marker. Reassess it to reconstruct the
//! full solver line before global deduplication and rendering.
use super::selection::{assess, Decision, Puzzle};
use super::{shape::Shape, Args, Check};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, path::Path};

pub enum Screen {
    Rejected(String),
    Pending(String),
    Candidate(Box<Puzzle>),
}

// Position key, rejection, unresolved reason. Two nulls indicate a candidate.
type Entry = (u32, Option<String>, Option<String>);

// Bump when a screening rule or solver change can alter a rejection within
// the same spec release. Budgets are checked separately to allow retries.
pub(super) const SCREEN_REVISION: u32 = 1;
const SPEC: &str = tsumego_core::solver::tsumego_spec::SPEC_VERSION;
type Snapshot = (String, u32, u64, u64, Vec<Entry>);

fn key(shape: Shape) -> u32 {
    2 * shape.black + u32::from(shape.turn == tsumego_core::Color::White)
}

// Restore input order before matching results to checkpoint slots.
fn assess_pending(args: &Args, cases: &[Shape]) -> Vec<Check<Decision>> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..args.workers.get().min(cases.len()))
            .map(|_| {
                std::thread::Builder::new()
                    .stack_size(32 * 1024 * 1024)
                    .spawn_scoped(scope, || {
                        let mut rows = vec![];
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&shape) = cases.get(i) else { break };
                            if i.is_multiple_of(2000) && cases.len() > 128 {
                                eprintln!("Starting {} / {}", i + 1, cases.len())
                            }
                            rows.push((i, assess(shape, args)));
                        }
                        rows
                    })
                    .expect("could not start generator worker")
            })
            .collect();
        let mut rows: Vec<_> = threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect();
        rows.sort_by_key(|r| r.0);
        rows.into_iter().map(|(_, decision)| decision).collect()
    })
}

pub fn batch(
    args: &Args,
    cases: &[Shape],
    path: Option<&Path>,
) -> Result<Vec<Screen>, Box<dyn std::error::Error>> {
    let mut saved = Vec::<Entry>::new();
    let mut retry = false;
    if let Some(file) = path.filter(|p| p.exists()) {
        let (spec, revision, budget, verify, rows): Snapshot =
            serde_json::from_slice(&fs::read(file)?)
                .map_err(|_| "invalid or old checkpoint, use a fresh checkpoint directory")?;
        if spec != SPEC || revision != SCREEN_REVISION {
            return Err("incompatible screening rules, use a fresh checkpoint directory".into());
        }
        if args.budget < budget || args.verify_budget < verify {
            return Err("use a fresh checkpoint directory for lower budgets".into());
        }
        retry = budget != args.budget || verify != args.verify_budget;
        saved = rows;
    }
    let mut pending = vec![];
    let mut results = vec![];
    for (i, &shape) in cases.iter().enumerate() {
        let cached = match saved.get(i) {
            Some((id, ..)) if *id != key(shape) => {
                return Err("checkpoint position mismatch".into())
            }
            Some((_, Some(label), None)) => Some(Screen::Rejected(label.clone())),
            Some((_, None, Some(reason))) if !retry => Some(Screen::Pending(reason.clone())),
            _ => {
                pending.push(shape);
                None
            }
        };
        results.push(cached);
    }
    let mut computed = assess_pending(args, &pending).into_iter();
    let mut out = Vec::with_capacity(cases.len());
    for (i, (shape, cached)) in cases.iter().zip(results).enumerate() {
        if let Some(result) = cached {
            out.push(result);
            continue;
        }
        let decision = computed.next().expect("one decision per pending position");
        let id = key(*shape);
        let (entry, result) = match decision {
            Ok(Decision::Reject(s)) => ((id, Some(s.into()), None), Screen::Rejected(s.into())),
            Ok(Decision::Keep(p)) => ((id, None, None), Screen::Candidate(p)),
            Err(s) => ((id, None, Some(s.into())), Screen::Pending(s.into())),
        };
        if i < saved.len() {
            saved[i] = entry;
        } else {
            saved.push(entry);
        }
        out.push(result);
    }
    if let Some(file) = path {
        // Only advance the budget for entries actually visited in this batch.
        saved.truncate(cases.len());
        let tmp = file.with_extension("tmp");
        fs::write(
            &tmp,
            serde_json::to_vec(&(
                SPEC,
                SCREEN_REVISION,
                args.budget,
                args.verify_budget,
                saved,
            ))?,
        )?;
        fs::rename(tmp, file)?;
    }
    Ok(out)
}
