//! Bounded win search for practice replies. At a forced Alive/Dead win,
//! all legal player moves preserve the value. The automatic side needs
//! one move that wins in time, the other side must be covered in full.
use super::{
    board_result, optional_work, Child, Config, Epoch, HashMap, Inspection, Move, Position,
    Resources, Result, Search, Side,
};

#[derive(Default)]
struct Bounds {
    too_short: usize,
    sufficient: Option<usize>,
    hint: Option<Move>,
}

struct WinSearch<'s, 'a> {
    search: &'s mut Search<'a>,
    winner: Side,
    bounds: HashMap<(Config, Resources), Bounds>,
}

impl Search<'_> {
    pub(in crate::solver) fn shortest_win(
        &mut self,
        root: Config,
        moves: &[Move],
        replies: &[Move],
    ) -> Result<Option<(Move, usize)>> {
        let (p, mut epoch, end) = self.replay(root, moves, &mut Vec::new())?;
        if end.is_some() {
            return Err("already terminal");
        }
        let max_depth = self.board.remaining as usize;
        let mut search = WinSearch {
            search: self,
            winner: p.config.turn,
            bounds: HashMap::new(),
        };
        let mut children = search.children(p);
        children.retain(|child| replies.contains(&child.movement));
        if children.is_empty() {
            return Err("no legal reply");
        }
        // Legal generation is in reading order with pass last.
        for depth in 1..=max_depth {
            for child in &children {
                match optional_work(search.after_move(p, &mut epoch, child, depth - 1))? {
                    Some(true) => return Ok(Some((child.movement, depth))),
                    Some(false) => {}
                    None => return Ok(None),
                }
            }
        }
        Ok(None)
    }
}

impl WinSearch<'_, '_> {
    fn children(&self, p: Position) -> Vec<Child> {
        let board = &self.search.board;
        board
            .generate_legal_children_in(p.config, p.resources.ko, board.grid.region)
            .map(|child| board.generated_child(p.config, child, None))
            .collect()
    }

    fn after_move(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        child: &Child,
        remaining: usize,
    ) -> Result<bool> {
        let next = p.child(child);
        if child.resets_history(epoch) {
            return self.win_in(next, &mut Epoch::default(), remaining);
        }
        let before = epoch.push(p, None);
        let result = self.win_in(next, epoch, remaining);
        epoch.pop(p, before);
        result
    }

    fn win_in(&mut self, p: Position, epoch: &mut Epoch, remaining: usize) -> Result<bool> {
        match self.search.inspect(p, epoch)? {
            Inspection::Finish(end) => return Ok(end.value() == board_result(self.winner)),
            Inspection::Retire(next) => return self.win_in(next, &mut Epoch::default(), remaining),
            Inspection::Choose if remaining == 0 => return Ok(false),
            Inspection::Choose => {}
        }
        // Only a fresh epoch can share a bound. Prior resource scores can
        // affect the grade of a ko, but a ko never counts as a win here.
        let key = (p.config, p.resources);
        let fresh = epoch.is_empty();
        let mut hint = None;
        if let Some(bounds) = self.bounds.get(&key) {
            if fresh {
                if remaining <= bounds.too_short {
                    return Ok(false);
                }
                if bounds.sufficient.is_some_and(|limit| remaining >= limit) {
                    return Ok(true);
                }
            }
            hint = bounds.hint;
        }
        let automatic = p.config.turn == self.winner;
        let mut children = self.children(p);
        children.sort_unstable_by_key(|child| (Some(child.movement) != hint, child.priority));
        let mut decisive = None;
        for child in &children {
            if self.after_move(p, epoch, child, remaining - 1)? == automatic {
                decisive = Some(child.movement);
                break;
            }
        }
        let won = decisive.is_some() == automatic;
        if fresh || decisive.is_some() {
            let entry = self.bounds.entry(key).or_default();
            if decisive.is_some() {
                entry.hint = decisive;
            }
            if fresh {
                if won {
                    entry.sufficient = Some(remaining);
                } else {
                    entry.too_short = remaining;
                }
            }
        }
        Ok(won)
    }
}
