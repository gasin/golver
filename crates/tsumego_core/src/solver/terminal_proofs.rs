use std::collections::VecDeque;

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
    certificate: Option<Certificate>,
    parents: Vec<Node>,
    attempted_plays: usize,
    unproved_replies: usize,
    longest_reply: usize,
}

/// Builds certificates from complete sets of legal moves already in the board cache.
#[derive(Default)]
pub(super) struct TerminalProofs {
    states: Vec<State>,
}

impl TerminalProofs {
    fn state(&mut self, node: Node) -> &mut State {
        if self.states.len() <= node.0 {
            self.states.resize_with(node.0 + 1, State::default);
        }
        &mut self.states[node.0]
    }

    fn get(&self, node: Node) -> Option<Certificate> {
        self.states.get(node.0)?.certificate
    }

    /// Called once for each point whose placement or illegality was cached.
    pub(super) fn record_attempt(&mut self, node: Node, point_count: usize) -> bool {
        let attempted = &mut self.state(node).attempted_plays;
        *attempted += 1;
        *attempted == point_count
    }

    /// Each legal child, including pass, must be present even if it is unresolved.
    pub(super) fn observe(&mut self, node: Node, children: &[(Node, Option<BoardResult>)]) {
        self.state(node).unproved_replies = children.len();
        for &(child, terminal) in children {
            let state = self.state(child);
            if let Some(result) = terminal {
                state.certificate = Some(Certificate {
                    result,
                    distance: 0,
                });
            }
            if let Some(certificate) = state.certificate {
                if let Some(derived) = self.receive(node, certificate) {
                    self.propagate(node, derived);
                    return;
                }
            } else {
                state.parents.push(node);
            }
        }
    }

    pub(super) fn remaining_replies(&self, node: Node, point_count: usize) -> usize {
        self.states
            .get(node.0)
            .filter(|s| s.attempted_plays == point_count && s.certificate.is_none())
            .map_or(point_count + 1, |s| s.unproved_replies)
    }

    pub(super) fn distance_for(&self, node: Node, result: BoardResult) -> Option<usize> {
        let certificate = self.get(node)?;
        (certificate.result == result).then_some(certificate.distance)
    }

    /// A certificate's distance strictly decreases along each of its replies.
    /// An earlier node without a matching certificate, or with greater distance,
    /// cannot appear in that certificate.
    pub(super) fn certificate_avoiding(
        &self,
        node: Node,
        earlier: impl Iterator<Item = Node>,
    ) -> Option<(BoardResult, usize)> {
        let certificate = self.get(node)?;
        let avoids_history = earlier.filter_map(|node| self.get(node)).all(|prior| {
            prior.result != certificate.result || prior.distance > certificate.distance
        });
        avoids_history.then_some((certificate.result, certificate.distance))
    }

    fn receive(&mut self, node: Node, child: Certificate) -> Option<Certificate> {
        let state = &mut self.states[node.0];
        if state.certificate.is_some() {
            return None;
        }
        if child.winner() == node.turn() {
            return Some(Certificate {
                result: child.result,
                distance: child.distance + 1,
            });
        }
        state.longest_reply = state.longest_reply.max(child.distance);
        state.unproved_replies -= 1;
        (state.unproved_replies == 0).then_some(Certificate {
            result: child.result,
            distance: state.longest_reply + 1,
        })
    }

    fn propagate(&mut self, node: Node, certificate: Certificate) {
        self.states[node.0].certificate = Some(certificate);
        let mut ready = VecDeque::from([(node, certificate)]);
        while let Some((child, certificate)) = ready.pop_front() {
            for parent in std::mem::take(&mut self.states[child.0].parents) {
                if let Some(derived) = self.receive(parent, certificate) {
                    self.states[parent.0].certificate = Some(derived);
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
}
