//! Pointwise training targets and a reference checker for minimum proof-tree size.
use std::io;

use super::{
    board_order::BoardInput, board_result, Child, Epoch, Inspection, Position, Result, Search,
    Side, Value,
};

const HEADER: &[u8] = if cfg!(feature = "rho") {
    b"golver-private-gotools\nspec-move-targets-v2\n"
} else {
    b"golver-private-gotools\nspec-move-targets-v1\n"
};
const VALUES_HEADER: &[u8] = if cfg!(feature = "rho") {
    b"golver-private-gotools\nspec-move-values-v2\n"
} else {
    b"golver-private-gotools\nspec-move-values-v1\n"
};

#[derive(Clone, Copy)]
struct Target {
    board: BoardInput,
    depth: usize,
    point: usize,
    parent_value: Option<Value>,
    value: Value,
    proof_size: Option<u64>,
    work: u64,
}

struct MoveValue {
    before: BoardInput,
    after: BoardInput,
    depth: usize,
    point: usize,
    paid_ko: bool,
    value: Value,
}

enum Rows {
    Targets(Vec<Target>),
    Values(Vec<MoveValue>),
}

pub(super) struct MoveTargets {
    rows: Rows,
    sampled: u8,
}

impl MoveTargets {
    pub(super) fn new(values_only: bool) -> Self {
        let rows = if values_only {
            Rows::Values(Vec::new())
        } else {
            Rows::Targets(Vec::new())
        };
        Self { rows, sampled: 0 }
    }

    pub(super) fn values_only(&self) -> bool {
        matches!(self.rows, Rows::Values(_))
    }

    pub(super) fn take_sample(&mut self, depth: usize) -> bool {
        let bucket = match depth {
            0 => 0,
            1..=3 => 1,
            4..=9 => 2,
            10..=19 => 3,
            _ => 4,
        };
        if self.sampled & (1 << bucket) != 0 {
            return false;
        }
        self.sampled |= 1 << bucket;
        true
    }

    pub(super) fn record(
        &mut self,
        board: BoardInput,
        depth: usize,
        point: usize,
        parent_value: Option<Value>,
        value: Value,
        proof_size: Option<u64>,
        work: u64,
    ) {
        let Rows::Targets(rows) = &mut self.rows else {
            unreachable!()
        };
        rows.push(Target {
            board,
            depth,
            point,
            parent_value,
            value,
            proof_size,
            work,
        });
    }

    pub(super) fn record_value(
        &mut self,
        before: BoardInput,
        after: BoardInput,
        depth: usize,
        point: usize,
        value: Value,
    ) {
        let Rows::Values(rows) = &mut self.rows else {
            unreachable!()
        };
        let paid_ko = before.channels[4] & (1 << point) != 0;
        rows.push(MoveValue {
            before,
            after,
            depth,
            point,
            paid_ko,
            value,
        });
    }

    pub(super) fn write(&self, mut out: impl io::Write) -> io::Result<()> {
        let rows = match &self.rows {
            Rows::Values(rows) => {
                out.write_all(VALUES_HEADER)?;
                for row in rows {
                    write!(
                        out,
                        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                        row.before.width,
                        row.before.height,
                        row.before.phase,
                        row.after.phase,
                        row.depth,
                        row.point,
                        u8::from(row.paid_ko),
                        row.value
                    )?;
                    for plane in row.before.channels.into_iter().chain(row.after.channels) {
                        write!(out, "\t{plane:032x}")?;
                    }
                    writeln!(out)?;
                }
                return out.flush();
            }
            Rows::Targets(rows) => rows,
        };
        out.write_all(HEADER)?;
        for row in rows {
            write!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                row.board.width,
                row.board.height,
                row.board.phase,
                row.depth,
                row.point,
                row.parent_value
                    .map_or_else(|| "-".to_owned(), |value| value.to_string()),
                row.value,
                row.proof_size.unwrap_or(0),
                row.work,
            )?;
            for plane in row.board.channels {
                write!(out, "\t{plane:032x}")?;
            }
            writeln!(out)?;
        }
        out.flush()
    }
}

pub(super) fn minimum_winning_proof(
    search: &mut Search<'_>,
    p: Position,
    past: &mut Epoch,
    winner: Side,
) -> Result<Option<u64>> {
    match search.inspect(p, past)? {
        Inspection::Finish(end) => return Ok((end.value() == board_result(winner)).then_some(1)),
        Inspection::Retire(next) => {
            return Ok(
                minimum_winning_proof(search, next, &mut Epoch::default(), winner)?.map(|n| n + 1),
            );
        }
        Inspection::Choose => {}
    }
    let previous_prefix = past.push(p);
    let result = continue_proof(search, p, past, winner);
    past.pop(p, previous_prefix);
    result
}

fn continue_proof(
    search: &mut Search<'_>,
    p: Position,
    past: &mut Epoch,
    winner: Side,
) -> Result<Option<u64>> {
    let children = search.children(p)?;
    if p.config.turn == winner {
        let mut minimum = None;
        for child in &children {
            if let Some(size) = child_proof(search, p, child, past, winner)? {
                minimum = Some(minimum.map_or(size, |best: u64| best.min(size)));
                if size == 1 {
                    break;
                }
            }
        }
        return Ok(minimum.map(|size| size + 1));
    }
    let mut total = 1;
    for child in &children {
        let Some(size) = child_proof(search, p, child, past, winner)? else {
            return Ok(None);
        };
        total += size;
    }
    Ok(Some(total))
}

fn child_proof(
    search: &mut Search<'_>,
    p: Position,
    child: &Child,
    past: &mut Epoch,
    winner: Side,
) -> Result<Option<u64>> {
    let next = p.child(child);
    if child.resets_history(past) {
        minimum_winning_proof(search, next, &mut Epoch::default(), winner)
    } else {
        minimum_winning_proof(search, next, past, winner)
    }
}
