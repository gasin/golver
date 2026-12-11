//! Length of an Alive/Dead proof in the game with first-revisit adjudication.
use std::collections::HashMap;

use super::{
    board_result, Child, Config, Epoch, Inspection, Position, Resources, Result, Search, Side,
};

#[derive(Default)]
struct Bounds {
    too_short: Option<usize>,
    enough: Option<usize>,
}

pub(super) struct FinishSearch {
    winner: Side,
    entries: HashMap<(Config, Resources), Bounds>,
}

impl FinishSearch {
    pub(super) fn new(winner: Side) -> Self {
        Self {
            winner,
            entries: HashMap::new(),
        }
    }

    /// The least horizon at which the winner can force the given result.
    pub(super) fn distance(&mut self, search: &mut Search<'_>, root: Position) -> Result<usize> {
        // The root is nonterminal here.
        let mut rejected = 0;
        let mut accepted = 1;
        while !self.entry(search, root, accepted)? {
            rejected = accepted;
            accepted = accepted.checked_mul(2).ok_or("work limit reached")?;
        }
        while rejected + 1 < accepted {
            let middle = rejected + (accepted - rejected) / 2;
            if self.entry(search, root, middle)? {
                accepted = middle;
            } else {
                rejected = middle;
            }
        }
        Ok(accepted)
    }

    /// Select a continuation whose remaining distance is exactly `distance - 1`.
    pub(super) fn follows(
        &mut self,
        search: &mut Search<'_>,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        distance: usize,
    ) -> Result<bool> {
        if parent.config.turn == self.winner {
            return self.child(search, parent, child, epoch, distance - 1);
        }
        // Every move by the losing player still loses by the known horizon.
        // Pick one for which the winner cannot force the previous horizon.
        if distance == 1 {
            return Ok(true);
        }
        Ok(!self.child(search, parent, child, epoch, distance - 2)?)
    }

    fn child(
        &mut self,
        search: &mut Search<'_>,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        moves: usize,
    ) -> Result<bool> {
        let p = parent.child(child);
        if child.resets_history(epoch) {
            self.entry(search, p, moves)
        } else {
            self.can_finish(search, p, epoch, moves)
        }
    }

    fn entry(&mut self, search: &mut Search<'_>, p: Position, moves: usize) -> Result<bool> {
        // No prior position is eligible for a revisit at an epoch entry.
        // Earlier resource prefixes can affect a Ko's value, but their
        // contributions cancel in the differences deciding Alive/Dead.
        let key = (p.config, p.resources);
        if let Some(bounds) = self.entries.get(&key) {
            if bounds.enough.is_some_and(|limit| moves >= limit) {
                return Ok(true);
            }
            if bounds.too_short.is_some_and(|limit| moves <= limit) {
                return Ok(false);
            }
        }
        let enough = self.can_finish(search, p, &mut Epoch::default(), moves)?;
        let bounds = self.entries.entry(key).or_default();
        if enough {
            bounds.enough = Some(moves);
        } else {
            bounds.too_short = Some(moves);
        }
        Ok(enough)
    }

    fn can_finish(
        &mut self,
        search: &mut Search<'_>,
        p: Position,
        epoch: &mut Epoch,
        moves: usize,
    ) -> Result<bool> {
        match search.inspect(p, epoch)? {
            Inspection::Finish(end) => return Ok(end.value() == board_result(self.winner)),
            Inspection::Retire(next) => return self.entry(search, next, moves),
            Inspection::Choose => {}
        }
        if moves == 0 {
            return Ok(false);
        }
        let proof = search.proof(p);
        if let Some(proof) = search.accepted_proof(p, epoch) {
            if proof.winner != self.winner {
                return Ok(false);
            }
            if proof.distance as usize <= moves {
                return Ok(true);
            }
        }
        // With both resources disabled, repetition is Alive. A Dead
        // certificate still needs the history check to give an upper bound.
        if search.has_complete_graph(p)
            && !p.resources.pass
            && !p.resources.ko
            && self.winner == Side::Attack
            && proof
                .is_none_or(|proof| proof.winner != self.winner || proof.distance as usize > moves)
        {
            return Ok(false);
        }

        let winner_to_move = p.config.turn == self.winner;
        let previous_prefix = epoch.push(p, proof);
        let result = (|| {
            let hint = search.hint(p);
            let mut children = search.children(p)?;
            children.sort_by_key(|child| {
                if child.priority != 0 && hint == Some(child.movement) {
                    1
                } else {
                    child.priority
                }
            });
            for child in &children {
                if self.child(search, p, child, epoch, moves - 1)? == winner_to_move {
                    return Ok(winner_to_move);
                }
            }
            Ok(!winner_to_move)
        })();
        epoch.pop(p, previous_prefix);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        board_graph::{BoardEdge, BoardGraph, BoardNode}, history::History, Board, Config, Grid, Move,
        OutputMode,
    };
    use super::*;

    #[test]
    fn winner_shortens_and_loser_delays_the_same_outcome() {
        // The first root move takes five plies. After the second root
        // move, the defender can choose between losing in one or two.
        let links: [&[u32]; 9] = [&[1, 5], &[2], &[3], &[4], &[8], &[7, 6], &[8], &[], &[]];
        let turns = [
            Side::Attack,
            Side::Defense,
            Side::Attack,
            Side::Defense,
            Side::Attack,
            Side::Defense,
            Side::Attack,
            Side::Attack,
            Side::Defense,
        ];
        let mut graph = BoardGraph::default();
        for (id, targets) in links.into_iter().enumerate() {
            let config = Config {
                board: Board([1 << id, 0]),
                goals: 1,
                turn: turns[id],
                ban: None,
            };
            graph.layouts.push(config.layout());
            let mut node = BoardNode::new(config, id as u32);
            node.start_edges(graph.edges.len());
            node.set_terminal(targets.is_empty().then_some(Side::Attack));
            node.set_counts([targets.len() as u8; 2]);
            graph.nodes.push(node).unwrap();
            graph.edges.extend(
                targets
                    .iter()
                    .enumerate()
                    .map(|(point, &child)| BoardEdge::new(child, Some(point as u8), false)),
            );
        }
        graph.proofs = [vec![None; graph.nodes.len()], vec![None; graph.nodes.len()]];
        let root = Position {
            config: graph.nodes[0].config(&graph.layouts),
            node: Some(0),
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        };
        let mut search = Search::new(Grid::new(2, 2, 0).unwrap(), 1_000, true, false);
        search.graph_hints.resize(graph.nodes.len(), [None; 4]);
        search.board_graph = graph;
        let line = search
            .principal_line(root, board_result(Side::Attack), OutputMode::FullTrace)
            .unwrap();
        let moves: Vec<_> = line.steps.iter().map(|step| step.movement).collect();
        assert_eq!(moves, [Move::Play(1), Move::Play(1), Move::Play(0)]);

        let line = search
            .principal_line(root, board_result(Side::Attack), OutputMode::ValueLine)
            .unwrap();
        assert_eq!(line.steps.len(), 5);
        assert_eq!(line.steps[0].movement, Move::Play(0));
    }
}
