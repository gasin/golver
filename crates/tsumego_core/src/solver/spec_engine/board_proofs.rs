//! Finite proof ranks and propagation through the partially expanded board graph.
use std::num::NonZeroU32;

use super::{
    board_graph::{BlockArray, BoardEdge, BoardNodes},
    Result, Side, Stop,
};

#[derive(Clone, Copy)]
pub(super) struct BoardProof {
    pub(super) winner: Side,
    pub(super) distance: u32,
}

impl BoardProof {
    pub(super) fn outcome_index(self) -> usize {
        self.winner as usize
    }

    pub(super) fn avoids(self, ancestor_rank: Option<u32>) -> bool {
        // Required successors have the same winner and strictly smaller rank.
        ancestor_rank.is_none_or(|rank| rank >= self.distance)
    }
}

/// Propagate proofs for the root's ko phase while expanding the graph.
/// Only fully generated move sets can prove a parent.
#[derive(Default)]
pub(super) struct RootProofs {
    facts: BlockArray<RootFact>,
    proved: Vec<u32>,
    // Share storage across the nodes in this ko phase. A processed proof
    // releases its overflow links for use by later expansions.
    links: Vec<ProofParent>,
    free_link: Option<NonZeroU32>,
    reverse_parents: Vec<u32>,
}

struct ProofParent {
    node: u32,
    next: Option<NonZeroU32>,
}

#[derive(Default)]
struct RootFact {
    // Node and link indices are stored as index + 1. The first two parents
    // fit inline. From the third onward the second slot points to a list
    // in reverse insertion order.
    first_parent: Option<NonZeroU32>,
    second_parent_or_link: Option<NonZeroU32>,
    has_overflow: bool,
    distance: u32,
    winner: Option<Side>,
    remaining: u8,
}

impl RootProofs {
    pub(super) fn register_terminal(
        &mut self,
        id: u32,
        winner: Side,
        nodes: &BoardNodes,
    ) -> Result<()> {
        self.facts.resize_with(nodes.len(), RootFact::default)?;
        self.prove_terminal(id, winner);
        self.propagate(nodes);
        Ok(())
    }

    pub(super) fn win_in_one(&mut self, id: usize, mover: Side, nodes: &BoardNodes) -> Result<()> {
        self.facts.resize_with(nodes.len(), RootFact::default)?;
        self.facts[id].remaining = 1;
        self.observe(
            id as u32,
            mover,
            BoardProof {
                winner: mover,
                distance: 0,
            },
        );
        self.propagate(nodes);
        Ok(())
    }

    fn prove_terminal(&mut self, id: u32, winner: Side) {
        let fact = &mut self.facts[id as usize];
        if fact.winner.is_none() {
            fact.winner = Some(winner);
            fact.distance = 0;
            self.proved.push(id);
        }
    }

    fn observe(&mut self, parent: u32, turn: Side, proof: BoardProof) {
        let fact = &mut self.facts[parent as usize];
        if fact.winner.is_none() {
            fact.remaining -= 1;
            if turn == proof.winner {
                fact.distance = proof.distance + 1;
            } else {
                fact.distance = fact.distance.max(proof.distance + 1);
            }
            if turn == proof.winner || fact.remaining == 0 {
                fact.winner = Some(proof.winner);
                self.proved.push(parent);
            }
        }
    }

    pub(super) fn proof(&self, id: usize) -> Option<BoardProof> {
        let fact = self.facts.get(id)?;
        Some(BoardProof {
            winner: fact.winner?,
            distance: fact.distance,
        })
    }

    pub(super) fn expanded(
        &mut self,
        id: usize,
        nodes: &BoardNodes,
        edges: &[BoardEdge],
        ko: bool,
    ) -> Result<()> {
        self.facts.resize_with(nodes.len(), RootFact::default)?;
        let node = &nodes[id];
        if let Some(winner) = node.terminal() {
            self.prove_terminal(id as u32, winner);
        } else {
            self.facts[id].remaining = node.legal_count(ko);
            for edge in &edges[node.edges()] {
                if !ko && edge.requires_ko(node.ban()) {
                    continue;
                }
                // The legal count includes unresolved edges. They cannot
                // contribute to an all-replies proof until attached.
                if edge.deferred() {
                    continue;
                }
                let child = edge.child() as usize;
                if let Some(winner) = nodes[child].terminal() {
                    self.prove_terminal(edge.child(), winner);
                }
                if let Some(proof) = self.proof(child) {
                    self.observe(id as u32, node.turn(), proof);
                    if self.facts[id].winner.is_some() {
                        break;
                    }
                } else {
                    self.add_parent(child, id as u32)?;
                }
            }
        }
        self.propagate(nodes);
        Ok(())
    }

    pub(super) fn attach(&mut self, parent: u32, child: u32, nodes: &BoardNodes) -> Result<()> {
        self.facts.resize_with(nodes.len(), RootFact::default)?;
        if self.facts[parent as usize].winner.is_none() {
            if let Some(proof) = self.proof(child as usize) {
                self.observe(parent, nodes[parent as usize].turn(), proof);
                self.propagate(nodes);
            } else {
                self.add_parent(child as usize, parent)?;
            }
        }
        Ok(())
    }

    fn add_parent(&mut self, child: usize, parent: u32) -> Result<()> {
        let fact = &mut self.facts[child];
        let encoded = NonZeroU32::new(parent + 1);
        if fact.first_parent.is_none() {
            fact.first_parent = encoded;
            return Ok(());
        }
        let Some(second) = fact.second_parent_or_link else {
            fact.second_parent_or_link = encoded;
            return Ok(());
        };

        let next = if fact.has_overflow {
            Some(second)
        } else {
            self.push_link(second.get() - 1, None)?
        };
        let head = self.push_link(parent, next)?;
        self.facts[child].second_parent_or_link = head;
        self.facts[child].has_overflow = true;
        Ok(())
    }

    fn push_link(&mut self, node: u32, next: Option<NonZeroU32>) -> Result<Option<NonZeroU32>> {
        let link = ProofParent { node, next };
        if let Some(free) = self.free_link {
            let slot = &mut self.links[free.get() as usize - 1];
            self.free_link = slot.next;
            *slot = link;
            Ok(Some(free))
        } else {
            let index = u32::try_from(self.links.len() + 1)
                .map_err(|_| Stop::Error("too many pending proof links"))?;
            self.links.push(link);
            Ok(NonZeroU32::new(index))
        }
    }

    fn propagate(&mut self, nodes: &BoardNodes) {
        while let Some(child) = self.proved.pop() {
            let proof = self
                .proof(child as usize)
                .expect("queued nodes have a proof");
            let fact = &mut self.facts[child as usize];
            if let Some(first) = fact.first_parent.take() {
                let second = fact.second_parent_or_link.take();
                let overflow = std::mem::take(&mut fact.has_overflow);
                let parent = first.get() - 1;
                self.observe(parent, nodes[parent as usize].turn(), proof);
                if !overflow {
                    if let Some(second) = second {
                        let parent = second.get() - 1;
                        self.observe(parent, nodes[parent as usize].turn(), proof);
                    }
                    continue;
                }
                let mut link = second;
                while let Some(id) = link {
                    let parent = &mut self.links[id.get() as usize - 1];
                    self.reverse_parents.push(parent.node);
                    link = std::mem::replace(&mut parent.next, self.free_link);
                    self.free_link = Some(id);
                }
                // Visit parents in their original insertion order to keep
                // the propagation order and the proof ranks the same.
                while let Some(parent) = self.reverse_parents.pop() {
                    self.observe(parent, nodes[parent as usize].turn(), proof);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{board_graph::BoardNode, Board, Config};
    use super::*;

    #[test]
    fn a_partial_graph_proof_covers_every_opposing_reply() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut nodes: BoardNodes = (0..4).map(|_| BoardNode::new(config, 0)).collect();
        nodes[0].start_edges(0);
        nodes[0].set_counts([1; 2]);
        nodes[1] = BoardNode::new(
            Config {
                turn: Side::Defense,
                ..config
            },
            0,
        );
        nodes[1].start_edges(1);
        nodes[1].set_counts([2; 2]);
        nodes[2].start_edges(3);
        nodes[2].set_terminal(Some(Side::Attack));
        let edges: Vec<_> = [1, 2, 3]
            .map(|child| BoardEdge::new(child, None, false))
            .into();

        let mut proofs = RootProofs::default();
        proofs.expanded(0, &nodes, &edges[..1], true).unwrap();
        assert!(proofs.proof(0).is_none());
        proofs.expanded(1, &nodes, &edges, true).unwrap();
        assert!(proofs.proof(0).is_none());
        proofs.expanded(2, &nodes, &edges, true).unwrap();
        assert!(proofs.proof(0).is_none());

        nodes[3].start_edges(3);
        nodes[3].set_terminal(Some(Side::Attack));
        proofs.expanded(3, &nodes, &edges, true).unwrap();
        assert_eq!(
            proofs.proof(0).map(|proof| proof.winner),
            Some(Side::Attack)
        );
    }

    #[test]
    fn proof_propagation_reuses_released_parent_links() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let defender = Config {
            turn: Side::Defense,
            ..config
        };
        let mut nodes: BoardNodes = [defender, defender, defender, config, config]
            .into_iter()
            .map(|position| BoardNode::new(position, 0))
            .collect();
        let edges: Vec<_> = [3, 4, 3, 4, 3, 4]
            .map(|child| BoardEdge::new(child, None, false))
            .into();
        let mut proofs = RootProofs::default();
        for (parent, node) in nodes.iter_mut().take(3).enumerate() {
            node.start_edges(2 * parent);
            node.set_counts([2; 2]);
        }

        for parent in 0..3 {
            proofs.expanded(parent, &nodes, &edges, true).unwrap();
        }
        assert_eq!(proofs.links.len(), 4);
        proofs.register_terminal(3, Side::Attack, &nodes).unwrap();
        assert!((0..3).all(|parent| proofs.proof(parent).is_none()));
        proofs.register_terminal(4, Side::Attack, &nodes).unwrap();
        assert!((0..3).all(|parent| {
            let proof = proofs.proof(parent).unwrap();
            proof.winner == Side::Attack && proof.distance == 1
        }));

        for _ in 0..4 {
            nodes.push(BoardNode::new(config, 0)).unwrap();
        }
        let second_edges = [8; 3].map(|child| BoardEdge::new(child, None, false));
        for (i, node) in nodes.iter_mut().skip(5).take(3).enumerate() {
            node.start_edges(i);
            node.set_counts([1; 2]);
        }
        for parent in 5..8 {
            proofs
                .expanded(parent, &nodes, &second_edges, true)
                .unwrap();
        }
        assert_eq!(proofs.links.len(), 4);
        proofs.register_terminal(8, Side::Attack, &nodes).unwrap();
        assert!((5..8).all(|parent| proofs.proof(parent).unwrap().distance == 1));
    }
}
