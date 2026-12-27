//! Reuse promising moves from nearby boards as ordering hints.
use std::cmp::Reverse;

use super::{points, Bits, Board, Child, Grid, Move, Position, Side};

const PARTITIONS: usize = 3;
// Each partition holds up to 4,096 hints, two distinct positions per bucket.
const BUCKETS: usize = 2048;
type Bucket = [Option<Record>; 2];

#[derive(Clone, Copy)]
struct Record {
    board: Board,
    goals: Bits,
    ban: Option<u8>,
    phase: u8,
    point: u8,
    sequence: u32,
}

impl Record {
    fn new(p: Position, point: usize, sequence: u32) -> Self {
        Self {
            board: p.config.board,
            goals: p.config.goals,
            ban: p.config.ban,
            phase: p.resources.index() as u8 + 4 * p.config.turn as u8,
            point: point as u8,
            sequence,
        }
    }

    fn slot(self, mask: Bits) -> usize {
        let fold = |bits: Bits| (bits as u64) ^ ((bits >> 64) as u64).rotate_left(23);
        let attack = fold(self.board.0[0] & mask).wrapping_mul(0x9e3779b97f4a7c15);
        let defense = fold(self.board.0[1] & mask).wrapping_mul(0xbf58476d1ce4e5b9);
        let goals = fold(self.goals).wrapping_mul(0x94d049bb133111eb);
        let state = u64::from(self.ban.map_or(0, |point| point + 1)) | (u64::from(self.phase) << 8);
        let mut hash = attack ^ defense ^ goals ^ state;
        // This index is only an ordering hint. Lookup rechecks the whole context.
        hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((hash ^ (hash >> 31)) as usize >> 1) & (BUCKETS - 1)
    }

    fn same_context(&self, other: &Self) -> bool {
        self.phase == other.phase && self.goals == other.goals && self.ban == other.ban
    }

    fn distance(self, other: Self) -> u32 {
        let [a, d] = self.board.0;
        let [b, e] = other.board.0;
        ((a ^ b) | (d ^ e)).count_ones()
    }
}

pub(super) struct SimilarOrder {
    masks: [Bits; PARTITIONS],
    tables: [Box<[Bucket]>; PARTITIONS],
    sequence: u32,
}

impl SimilarOrder {
    pub(super) fn new(region: Bits) -> Self {
        let mut masks = [0; PARTITIONS];
        for (i, point) in points(region).enumerate() {
            masks[i % PARTITIONS] |= 1 << point;
        }
        Self {
            masks,
            tables: std::array::from_fn(|_| vec![[None; 2]; BUCKETS].into_boxed_slice()),
            sequence: 0,
        }
    }

    pub(super) fn record(&mut self, p: Position, movement: Move) {
        let Move::Play(point) = movement else { return };
        self.sequence += 1;
        let record = Record::new(p, point, self.sequence);
        for (&mask, table) in self.masks.iter().zip(&mut self.tables) {
            let [latest, previous] = &mut table[record.slot(mask)];
            if latest.is_some_and(|old| old.board != record.board || !old.same_context(&record)) {
                *previous = *latest;
            }
            *latest = Some(record);
        }
    }

    pub(super) fn prefer(
        &self,
        grid: &Grid,
        p: Position,
        children: &mut [Child],
        losses: &[bool; 129],
    ) -> bool {
        if self.sequence == 0 || children.len() < 2 {
            return false;
        }
        let query = Record::new(p, 0, 0);
        // A difference of up to two points leaves a partition unchanged.
        // Also use three-point matches when a partition happens to find one.
        let nearest = self
            .masks
            .iter()
            .zip(&self.tables)
            .flat_map(|(&mask, table)| table[query.slot(mask)].iter().flatten())
            .filter_map(|&candidate| {
                let distance = query.distance(candidate);
                if !query.same_context(&candidate)
                    || !(1..=3).contains(&distance)
                    || losses[usize::from(candidate.point)]
                {
                    return None;
                }
                let i = children.iter().position(|child| {
                    child.movement == Move::Play(usize::from(candidate.point))
                        && (p.config.turn != Side::Attack
                            || !child.can_be_captured_in_reply(grid, p.resources))
                })?;
                Some((distance, Reverse(candidate.sequence), i))
            })
            .min();
        if let Some((_, _, i)) = nearest {
            children[..=i].rotate_right(1);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::Config;

    #[test]
    fn a_repeated_hint_does_not_evict_the_other_position() {
        let mut order = SimilarOrder::new(0x1ff);
        let mut p = Position::root(Config {
            board: Board([0, 1 << 8]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 8,
        });
        // Changing points 0 and 3 leaves partition 2 unchanged.
        let slot = Record::new(p, 0, 0).slot(order.masks[2]);
        order.record(p, Move::Play(6));
        p.config.board.0[0] |= 1 << 0;
        order.record(p, Move::Play(4));
        order.record(p, Move::Play(7));
        let hints = |order: &SimilarOrder| order.tables[2][slot].map(|r| r.unwrap().point);
        assert_eq!(hints(&order), [7, 6]);
        p.config.board.0[0] |= 1 << 3;
        order.record(p, Move::Play(5));
        assert_eq!(hints(&order), [5, 7]);
    }

    #[test]
    fn lookup_requires_the_same_phase_and_a_legal_move_on_a_nearby_board() {
        let grid = Grid::new(3, 3, 0x1ff).unwrap();
        let source = Position::root(Config {
            board: Board([0, 1 << 8]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 8,
        });
        let mut order = SimilarOrder::new(grid.region);
        order.record(source, Move::Play(6));
        let mut query = source;
        query.config.board = Board([1 << 0, (1 << 8) | (1 << 1)]);
        let child = |point| Child {
            edge_offset: None,
            movement: Move::Play(point),
            node: None,
            config: query.config,
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        };
        let mut children = [child(3), child(6)];
        let mut losses = [false; 129];
        order.prefer(&grid, query, &mut children, &losses);
        assert_eq!(children[0].movement, Move::Play(6));

        let mut children = [child(3), child(6)];
        losses[6] = true;
        order.prefer(&grid, query, &mut children, &losses);
        assert_eq!(children[0].movement, Move::Play(3));
        losses[6] = false;
        query.resources.ko = !query.resources.ko;
        order.prefer(&grid, query, &mut children, &losses);
        assert_eq!(children[0].movement, Move::Play(3));
        query.resources.ko = !query.resources.ko;
        // All three changes miss the third partition. A fourth change
        // still hits its bucket but must fail the full distance check.
        query.config.board.0[0] |= 1 << 4;
        assert!(order.prefer(&grid, query, &mut children, &losses));
        assert_eq!(children[0].movement, Move::Play(6));
        children.swap(0, 1);
        query.config.board.0[0] |= 1 << 7;
        order.prefer(&grid, query, &mut children, &losses);
        assert_eq!(children[0].movement, Move::Play(3));
    }
}
