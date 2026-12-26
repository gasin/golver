//! A graph node ID belongs to one active store. Replay and independent
//! probes can also use positions without node IDs.
use super::{
    board_graph::BoardEdge, BoardBuilder, BoardContext, BoardGraph, BoardProof, Config, Position,
    Result, Side,
};

pub(super) enum SearchGraph {
    Detached,
    Building(Box<BoardBuilder>),
    Complete(Box<BoardGraph>),
}

impl SearchGraph {
    pub(super) fn builder(&self) -> Option<&BoardBuilder> {
        match self {
            Self::Building(graph) => Some(graph),
            _ => None,
        }
    }

    pub(super) fn builder_mut(&mut self) -> Option<&mut BoardBuilder> {
        match self {
            Self::Building(graph) => Some(graph),
            _ => None,
        }
    }

    pub(super) fn edges(&self, id: usize) -> &[BoardEdge] {
        let (nodes, edges) = match self {
            Self::Building(graph) => (&graph.nodes, &graph.edges),
            Self::Complete(graph) => (&graph.nodes, &graph.edges),
            Self::Detached => unreachable!("a detached position has no graph ID"),
        };
        debug_assert!(nodes[id].expanded());
        &edges[nodes[id].edges()]
    }

    // Reading a child for move ordering must not trigger a terminal test.
    pub(super) fn child_data(&self, id: usize) -> (Config, Option<Side>) {
        match self {
            Self::Building(graph) => (graph.config(id), graph.known_terminal(id).flatten()),
            Self::Complete(graph) => {
                let node = &graph.nodes[id];
                (node.config(&graph.layouts), node.terminal())
            }
            Self::Detached => unreachable!("a detached position has no graph ID"),
        }
    }

    pub(super) fn terminal(
        &mut self,
        ctx: &mut BoardContext,
        id: usize,
        stop_on_proof: bool,
    ) -> Result<Option<Side>> {
        match self {
            Self::Building(graph) if graph.expanded_nonterminal(id) => Ok(None),
            Self::Building(graph) => {
                let winner = graph.terminal(ctx, id)?;
                if let Some(winner) = winner {
                    graph.prove_terminal(id, winner)?;
                    graph.check_root_proof(stop_on_proof)?;
                }
                Ok(winner)
            }
            Self::Complete(graph) => Ok(graph.nodes[id].terminal()),
            Self::Detached => unreachable!("a detached position has no graph ID"),
        }
    }

    pub(super) fn proof(&self, node: u32, ko: bool) -> Option<BoardProof> {
        match self {
            Self::Building(graph) => graph.phase_proof(node as usize, ko),
            Self::Complete(graph) => graph.proof(node as usize, ko),
            Self::Detached => None,
        }
    }

    // Outside the complete Dead attractor the defender can force either
    // board life or a resource-free repetition. Missing pending proofs
    // say nothing about the outcome.
    pub(super) fn lives_without_resources(&self, p: Position) -> bool {
        !p.resources.pass
            && !p.resources.ko
            && p.node.is_some()
            && matches!(self, Self::Complete(_))
            && self
                .fixed_proof(p)
                .is_none_or(|proof| proof.winner == Side::Defense)
    }

    // Only a complete graph can supply a rank that stays valid on the stack.
    pub(super) fn fixed_proof(&self, p: Position) -> Option<BoardProof> {
        let Self::Complete(graph) = self else {
            return None;
        };
        graph.proof(p.node? as usize, p.resources.ko)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Grid, Resources, RootGoal};

    #[test]
    fn only_complete_graphs_can_infer_life_from_a_missing_death_proof() {
        let root = Config {
            board: Board([1, 2]),
            goals: 2,
            turn: Side::Defense,
            ban: None,
        };
        let p = Position {
            node: Some(0),
            resources: Resources {
                pass: false,
                ko: false,
            },
            ..Position::root(root)
        };
        let mut board = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 100);
        let pending = BoardBuilder::on_demand(&mut board, &p, RootGoal::AllMoves).unwrap();
        assert!(!SearchGraph::Building(Box::new(pending)).lives_without_resources(p));
        let dead = Some(BoardProof {
            winner: Side::Attack,
            distance: 1,
        });
        let complete = SearchGraph::Complete(Box::new(BoardGraph {
            proofs: [vec![None, dead], vec![dead, None]],
            ..BoardGraph::default()
        }));
        assert!(complete.lives_without_resources(p));
        assert!(!complete.lives_without_resources(Position { node: Some(1), ..p }));
        assert!(!complete.lives_without_resources(Position { node: None, ..p }));
        assert!(!complete.lives_without_resources(Position {
            resources: Resources {
                pass: false,
                ko: true
            },
            ..p
        }));
    }
}
