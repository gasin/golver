use std::collections::VecDeque;
use std::num::NonZeroUsize;

use super::game_model::{BoardResult, Side};

#[derive(Clone, Copy)]
struct Certificate {
    result: BoardResult,
    distance: usize,
}

impl Certificate {
    fn winner(self) -> Side {
        match self.result {
            BoardResult::Alive => Side::Defense,
            BoardResult::Dead => Side::Attack,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Node(usize);

impl Node {
    pub(super) fn new(board: usize, turn: Side) -> Self {
        Self(2 * board + usize::from(turn == Side::Defense))
    }

    fn turn(self) -> Side {
        if self.0 % 2 == 0 {
            Side::Attack
        } else {
            Side::Defense
        }
    }
}

#[derive(Default)]
struct State {
    result: Option<BoardResult>,
    // The tail links back to the oldest waiting parent.
    parent_tail: Option<NonZeroUsize>,
    // A u8 board size allows at most 255² placement points plus one pass.
    attempted_plays: u16,
    unproved_replies: u16,
    // Longest proved reply until `result` is assigned, certificate rank after.
    distance: usize,
}

impl State {
    fn certificate(&self) -> Option<Certificate> {
        Some(Certificate {
            result: self.result?,
            distance: self.distance,
        })
    }

    fn certify(&mut self, certificate: Certificate) {
        self.result = Some(certificate.result);
        self.distance = certificate.distance;
    }
}

/// Builds certificates from complete sets of legal moves already in the board cache.
#[derive(Default)]
pub(super) struct TerminalProofs {
    states: Vec<State>,
    parents: Vec<ParentLink>,
    // A linear list of slots reclaimed when their child is certified.
    free_parent: Option<NonZeroUsize>,
}

struct ParentLink {
    parent: Node,
    next: Option<NonZeroUsize>,
}

impl TerminalProofs {
    fn state(&mut self, node: Node) -> &mut State {
        if self.states.len() <= node.0 {
            self.states.resize_with(node.0 + 1, State::default);
        }
        &mut self.states[node.0]
    }

    fn get(&self, node: Node) -> Option<Certificate> {
        self.states.get(node.0)?.certificate()
    }

    /// Called once for each point whose placement or illegality was cached.
    pub(super) fn record_attempt(&mut self, node: Node, point_count: usize) -> bool {
        let attempted = &mut self.state(node).attempted_plays;
        *attempted += 1;
        usize::from(*attempted) == point_count
    }

    pub(super) fn is_certified(&self, node: Node) -> bool {
        self.states
            .get(node.0)
            .is_some_and(|state| state.result.is_some())
    }

    /// The winning side needs just one actual legal move to a board terminal.
    pub(super) fn observe_winning_play(&mut self, node: Node, result: BoardResult) {
        let certificate = Certificate {
            result,
            distance: 1,
        };
        debug_assert!(certificate.winner() == node.turn());
        if self.state(node).result.is_none() {
            self.propagate(node, certificate);
        }
    }

    /// Every defense reply leaves a board terminal or an immediate attack capture.
    pub(super) fn observe_forced_capture_next(&mut self, defender: Node) {
        debug_assert!(defender.turn() == Side::Defense);
        if self.state(defender).result.is_none() {
            self.propagate(
                defender,
                Certificate {
                    result: BoardResult::Dead,
                    distance: 2,
                },
            );
        }
    }

    /// A proved favorable child suffices before the other moves are generated.
    /// Returns whether the parent now has a certificate.
    pub(super) fn observe_proved_move(&mut self, node: Node, child: Node) -> bool {
        if self.is_certified(node) {
            return true;
        }
        if let Some(proof) = self
            .get(child)
            .filter(|proof| proof.winner() == node.turn())
        {
            self.propagate(
                node,
                Certificate {
                    result: proof.result,
                    distance: proof.distance + 1,
                },
            );
            return true;
        }
        false
    }

    fn add_parent(&mut self, child: Node, parent: Node) {
        let tail = self.states[child.0].parent_tail;
        let link = ParentLink { parent, next: None };
        let index = if let Some(index) = self.free_parent {
            let slot = &mut self.parents[index.get() - 1];
            self.free_parent = slot.next;
            *slot = link;
            index
        } else {
            self.parents.push(link);
            NonZeroUsize::new(self.parents.len()).unwrap()
        };
        // A circular list needs just one index per child while appends and
        // draining preserve the original FIFO notification order.
        if let Some(tail) = tail {
            let first = self.parents[tail.get() - 1].next.replace(index);
            self.parents[index.get() - 1].next = first;
        } else {
            self.parents[index.get() - 1].next = Some(index);
        }
        self.states[child.0].parent_tail = Some(index);
    }

    fn detach_parents(&mut self, child: Node) -> Option<NonZeroUsize> {
        self.states[child.0]
            .parent_tail
            .take()
            .and_then(|tail| self.parents[tail.get() - 1].next.take())
    }

    fn pop_parent(&mut self, pending: &mut Option<NonZeroUsize>) -> Option<Node> {
        let index = (*pending)?;
        let link = &mut self.parents[index.get() - 1];
        *pending = link.next;
        link.next = self.free_parent.replace(index);
        Some(link.parent)
    }

    /// Each legal child, including pass, must be present even if it is unresolved.
    pub(super) fn observe(&mut self, node: Node, children: &[(Node, Option<BoardResult>)]) {
        let state = self.state(node);
        if state.result.is_some() {
            return;
        }
        state.unproved_replies = u16::try_from(children.len()).unwrap();
        for &(child, terminal) in children {
            let state = self.state(child);
            if let Some(result) = terminal {
                state.certify(Certificate {
                    result,
                    distance: 0,
                });
            }
            if let Some(certificate) = state.certificate() {
                if let Some(derived) = self.receive(node, certificate) {
                    self.propagate(node, derived);
                    return;
                }
            } else {
                self.add_parent(child, node);
            }
        }
    }

    pub(super) fn remaining_replies(&self, node: Node, point_count: usize) -> usize {
        self.states
            .get(node.0)
            .filter(|s| usize::from(s.attempted_plays) == point_count && s.result.is_none())
            .map_or(point_count + 1, |s| usize::from(s.unproved_replies))
    }

    pub(super) fn distance_for(&self, node: Node, result: BoardResult) -> Option<usize> {
        let certificate = self.get(node)?;
        (certificate.result == result).then_some(certificate.distance)
    }

    /// The caller has already checked the current position for repetition.
    /// Only earlier nodes with the same outcome and a strictly smaller
    /// distance can occur later in the certificate.
    pub(super) fn certificate_avoiding(
        &self,
        node: Node,
        earlier: impl Iterator<Item = Node>,
    ) -> Option<(BoardResult, usize)> {
        let certificate = self.get(node)?;
        let avoids_history = earlier.filter_map(|node| self.get(node)).all(|prior| {
            prior.result != certificate.result || prior.distance >= certificate.distance
        });
        avoids_history.then_some((certificate.result, certificate.distance))
    }

    fn receive(&mut self, node: Node, child: Certificate) -> Option<Certificate> {
        let state = &mut self.states[node.0];
        if state.result.is_some() {
            return None;
        }
        if child.winner() == node.turn() {
            return Some(Certificate {
                result: child.result,
                distance: child.distance + 1,
            });
        }
        state.distance = state.distance.max(child.distance);
        state.unproved_replies -= 1;
        (state.unproved_replies == 0).then_some(Certificate {
            result: child.result,
            distance: state.distance + 1,
        })
    }

    fn propagate(&mut self, node: Node, certificate: Certificate) {
        self.states[node.0].certify(certificate);
        let mut ready = VecDeque::from([(node, certificate)]);
        while let Some((child, certificate)) = ready.pop_front() {
            let mut parents = self.detach_parents(child);
            while let Some(parent) = self.pop_parent(&mut parents) {
                if let Some(derived) = self.receive(parent, certificate) {
                    self.states[parent.0].certify(derived);
                    ready.push_back((parent, derived));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::iter;

    #[test]
    fn parent_notifications_preserve_order_through_slot_reuse() {
        let mut proofs = TerminalProofs::default();
        let child = Node::new(0, Side::Attack);
        let other_child = Node::new(1, Side::Attack);
        let first = Node::new(2, Side::Defense);
        let second = Node::new(3, Side::Defense);
        let third = Node::new(4, Side::Defense);
        proofs.state(other_child);
        proofs.add_parent(child, first);
        proofs.add_parent(child, second);

        let mut queue = proofs.detach_parents(child);
        assert_eq!(
            proofs.pop_parent(&mut queue).map(|node| node.0),
            Some(first.0)
        );
        proofs.add_parent(other_child, third);
        assert_eq!(proofs.parents.len(), 2);
        assert_eq!(
            proofs.pop_parent(&mut queue).map(|node| node.0),
            Some(second.0)
        );
        assert!(proofs.pop_parent(&mut queue).is_none());
        assert!(proofs.detach_parents(child).is_none());

        proofs.add_parent(other_child, first);
        let mut queue = proofs.detach_parents(other_child);
        assert_eq!(
            proofs.pop_parent(&mut queue).map(|node| node.0),
            Some(third.0)
        );
        assert_eq!(
            proofs.pop_parent(&mut queue).map(|node| node.0),
            Some(first.0)
        );
        assert!(proofs.pop_parent(&mut queue).is_none());
        assert_eq!(proofs.parents.len(), 2);
    }

    #[test]
    fn one_proved_winning_child_certifies_the_parent_before_its_other_moves() {
        let mut proofs = TerminalProofs::default();
        let attack = Node::new(0, Side::Attack);
        let reply = Node::new(1, Side::Defense);
        let after_pass = Node::new(1, Side::Attack);
        proofs.observe_winning_play(after_pass, BoardResult::Dead);
        proofs.observe(reply, &[(after_pass, None)]);
        assert_eq!(proofs.distance_for(attack, BoardResult::Dead), None);
        assert!(proofs.observe_proved_move(attack, reply));
        assert_eq!(proofs.distance_for(attack, BoardResult::Dead), Some(3));
    }

    #[test]
    fn an_unproved_pass_cycle_cannot_certify_death() {
        let attack = Node::new(0, Side::Attack);
        let defense = Node::new(0, Side::Defense);
        let dead = Node::new(1, Side::Attack);
        let mut proofs = TerminalProofs::default();
        proofs.observe(attack, &[(defense, None)]);
        proofs.observe(defense, &[(attack, None), (dead, Some(BoardResult::Dead))]);
        assert_eq!(proofs.certificate_avoiding(attack, iter::empty()), None);
        assert_eq!(proofs.certificate_avoiding(defense, iter::empty()), None);
    }

    #[test]
    fn a_certificate_needs_every_opponent_reply_and_avoids_earlier_nodes() {
        let defense = Node::new(0, Side::Defense);
        let attack = Node::new(0, Side::Attack);
        let dead = Node::new(1, Side::Defense);
        let mut proofs = TerminalProofs::default();
        proofs.observe(defense, &[(attack, None)]);
        assert_eq!(proofs.certificate_avoiding(defense, iter::empty()), None);
        proofs.observe(attack, &[(defense, None), (dead, Some(BoardResult::Dead))]);
        assert_eq!(
            proofs.certificate_avoiding(defense, iter::empty()),
            Some((BoardResult::Dead, 2))
        );
        assert_eq!(
            proofs.certificate_avoiding(defense, iter::once(attack)),
            None
        );
        assert_eq!(proofs.distance_for(defense, BoardResult::Dead), Some(2));
        assert_eq!(proofs.distance_for(defense, BoardResult::Alive), None);
    }

    #[test]
    fn an_earlier_certificate_at_the_same_distance_cannot_be_a_descendant() {
        let attack = Node::new(0, Side::Attack);
        let earlier = Node::new(1, Side::Attack);
        let dead = Node::new(2, Side::Defense);
        let mut proofs = TerminalProofs::default();
        for node in [attack, earlier] {
            proofs.observe(node, &[(dead, Some(BoardResult::Dead))]);
        }
        assert_eq!(
            proofs.certificate_avoiding(attack, iter::once(earlier)),
            Some((BoardResult::Dead, 1))
        );
    }
}
