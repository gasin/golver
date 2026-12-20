use std::ops::Range;

use super::super::finite_proof::Guidance;
use super::{BoardBuilder, BoardContext, Result, Side};

const UNSEEN: u32 = u32::MAX;

#[derive(Default)]
pub(super) struct RegionScratch {
    members: Vec<usize>,
    offsets: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Visit {
    number: u32,
    low: u32,
    member_offset: usize,
}

impl Visit {
    const NEW: Self = Self {
        number: UNSEEN,
        low: UNSEEN,
        member_offset: 0,
    };
}

struct ComponentWalk {
    visits: Vec<Visit>,
    frames: Vec<(usize, Range<usize>)>,
    active: Vec<usize>,
    number: u32,
}

impl ComponentWalk {
    fn enter(&mut self, member: usize, edges: Range<usize>) {
        self.visits[member] = Visit {
            number: self.number,
            low: self.number,
            member_offset: self.active.len(),
        };
        self.number += 1;
        self.active.push(member);
        self.frames.push((member, edges));
    }
}

impl BoardBuilder {
    pub(in crate::solver::spec_engine) fn region_closed(&self, id: usize) -> bool {
        self.closed.get(id).copied().unwrap_or(false)
    }

    /// Complete the reachable region up to known exits. A path through a known
    /// exit cannot return to its source, so every cycle in the region is visible.
    pub(in crate::solver::spec_engine) fn complete_region(
        &mut self,
        ctx: &mut BoardContext,
        guidance: &mut Guidance<'_>,
        start: usize,
    ) -> Result<Option<Side>> {
        let mut scratch = std::mem::take(&mut self.region_scratch);
        let result = self.complete_region_with(ctx, guidance, start, &mut scratch);
        self.region_scratch = scratch;
        result
    }

    fn complete_region_with(
        &mut self,
        ctx: &mut BoardContext,
        guidance: &mut Guidance<'_>,
        start: usize,
        scratch: &mut RegionScratch,
    ) -> Result<Option<Side>> {
        let RegionScratch { members, offsets } = scratch;
        for id in members.drain(..) {
            offsets[id] = UNSEEN;
        }
        members.push(start);
        offsets.resize(self.nodes.len(), UNSEEN);
        offsets[start] = 0;
        let mut cursor = 0;
        while let Some(&id) = members.get(cursor) {
            cursor += 1;
            if !self.nodes[id].expanded() {
                self.expand(ctx, id)?;
                guidance.advance(ctx, self)?;
                if let Some(winner) = guidance.winner(self) {
                    return Ok(Some(winner));
                }
                offsets.resize(self.nodes.len(), UNSEEN);
            }
            for edge in &self.edges[self.nodes[id].edges()] {
                let child = edge.child() as usize;
                if !edge.irreversible() && offsets[child] == UNSEEN && !self.region_closed(child) {
                    offsets[child] = members.len() as u32;
                    members.push(child);
                }
            }
        }

        self.closed.resize(self.nodes.len(), false);
        if members.len() == 1 {
            self.closed[start] = true;
            for edge in &mut self.edges[self.nodes[start].edges()] {
                edge.mark_irreversible_if(edge.child() as usize != start);
            }
        } else {
            self.mark_region_exits(members, offsets);
        }
        Ok(None)
    }

    // Iterative Tarjan. When popping a component, all its other reachable
    // components have finished. A link to any of them is an exit.
    fn mark_region_exits(&mut self, members: &[usize], offsets: &[u32]) {
        let mut walk = ComponentWalk {
            visits: vec![Visit::NEW; members.len()],
            frames: Vec::new(),
            active: Vec::new(),
            number: 0,
        };
        walk.enter(0, self.nodes[members[0]].edges());
        while let Some((member, edges)) = walk.frames.last_mut() {
            let member = *member;
            if let Some(next) = edges.next() {
                let edge = &self.edges[next];
                let child = edge.child() as usize;
                if edge.irreversible() || self.closed[child] {
                    continue;
                }
                let offset = offsets[child] as usize;
                let visit = walk.visits[offset];
                if visit.number == UNSEEN {
                    walk.enter(offset, self.nodes[child].edges());
                } else {
                    walk.visits[member].low = walk.visits[member].low.min(visit.number);
                }
                continue;
            }

            walk.frames.pop();
            let visit = walk.visits[member];
            if visit.low == visit.number {
                let component = &walk.active[visit.member_offset..];
                for &offset in component {
                    for edge in &mut self.edges[self.nodes[members[offset]].edges()] {
                        edge.mark_irreversible_if(self.closed[edge.child() as usize]);
                    }
                }
                for &offset in component {
                    self.closed[members[offset]] = true;
                }
                walk.active.truncate(visit.member_offset);
            }
            if let Some(&(parent, _)) = walk.frames.last() {
                walk.visits[parent].low = walk.visits[parent].low.min(visit.low);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{
        board_graph::{BoardEdge, BoardNode},
        Board, Config, Grid,
    };

    #[test]
    fn closing_a_region_preserves_cycles_and_stops_at_known_exits() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut search = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 100);
        let mut graph = BoardBuilder::new(&mut search, config, true).unwrap();
        for _ in 1..5 {
            graph.nodes.push(BoardNode::new(config, 0)).unwrap();
        }
        for (id, first, count) in [(0, 0, 1), (1, 1, 2), (2, 3, 1), (4, 4, 1)] {
            graph.nodes[id].start_edges(first);
            graph.nodes[id].set_counts([count; 2]);
        }
        graph.edges = [(1, false), (0, false), (2, false), (3, true), (1, false)]
            .map(|(child, irreversible)| BoardEdge::new(child, None, irreversible))
            .into();

        assert!(graph
            .complete_region(&mut search, &mut Guidance::default(), 0)
            .unwrap()
            .is_none());
        assert_eq!(graph.closed, [true, true, true, false, false]);
        assert!(!graph.nodes[3].expanded());
        assert!(!graph.edges[0].irreversible());
        assert!(!graph.edges[1].irreversible());
        assert!(graph.edges[2].irreversible());

        assert!(graph
            .complete_region(&mut search, &mut Guidance::default(), 4)
            .unwrap()
            .is_none());
        assert_eq!(graph.closed, [true, true, true, false, true]);
        assert!(graph.edges[4].irreversible());
    }

    #[test]
    fn local_component_exits_agree_with_reachability() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut search = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 100);
        for mask in 0..(1 << 9) {
            let mut graph = BoardBuilder::new(&mut search, config, true).unwrap();
            let mut reaches = [[false; 3]; 3];
            for (from, row) in reaches.iter_mut().enumerate() {
                if from > 0 {
                    graph.nodes.push(BoardNode::new(config, 0)).unwrap();
                }
                let first = graph.edges.len();
                for (to, reachable) in row.iter_mut().enumerate() {
                    if mask & (1 << (3 * from + to)) != 0 {
                        *reachable = true;
                        graph.edges.push(BoardEdge::new(to as u32, None, false));
                    }
                }
                graph.nodes[from].start_edges(first);
                graph.nodes[from].set_counts([(graph.edges.len() - first) as u8; 2]);
                row[from] = true;
            }
            for via in 0..3 {
                for from in 0..3 {
                    for to in 0..3 {
                        reaches[from][to] |= reaches[from][via] && reaches[via][to];
                    }
                }
            }

            assert!(graph
                .complete_region(&mut search, &mut Guidance::default(), 0)
                .unwrap()
                .is_none());
            assert_eq!(graph.closed, reaches[0], "graph {mask}");
            for (from, &reachable) in reaches[0].iter().enumerate() {
                for edge in &graph.edges[graph.nodes[from].edges()] {
                    assert_eq!(
                        edge.irreversible(),
                        reachable && !reaches[edge.child() as usize][from],
                        "graph {mask}, edge {from} to {}",
                        edge.child()
                    );
                }
            }
        }
    }
}
