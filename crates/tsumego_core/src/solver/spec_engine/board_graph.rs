//! Interned board layouts, graph edges, and finite board-terminal proofs.
use std::{
    hash::{BuildHasher, RandomState},
    num::NonZeroU32,
    ops::{Index, IndexMut},
};

use hashbrown::{hash_table::Entry, HashTable};

use super::{Bits, Board, Config, Grid, Move, Result, Side, Stop, MAX_WORK};
mod packed_layout;
use packed_layout::PackedLayout;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct BoardLayout {
    board: Board,
    goals: Bits,
}

impl Config {
    pub(super) fn layout(self) -> BoardLayout {
        BoardLayout {
            board: self.board,
            goals: self.goals,
        }
    }
}

pub(super) struct BoardLayouts(LayoutStorage);

enum LayoutStorage {
    Wide(Vec<BoardLayout>),
    Packed { codec: PackedLayout, keys: Vec<u64> },
}

impl Default for BoardLayouts {
    fn default() -> Self {
        Self(LayoutStorage::Wide(Vec::new()))
    }
}

impl BoardLayouts {
    pub(super) fn len(&self) -> usize {
        match &self.0 {
            LayoutStorage::Wide(layouts) => layouts.len(),
            LayoutStorage::Packed { keys, .. } => keys.len(),
        }
    }

    fn get(&self, id: usize) -> BoardLayout {
        match &self.0 {
            LayoutStorage::Wide(layouts) => layouts[id],
            LayoutStorage::Packed { codec, keys } => codec.decode(keys[id]),
        }
    }

    #[cfg(test)]
    pub(super) fn push(&mut self, layout: BoardLayout) {
        match &mut self.0 {
            LayoutStorage::Wide(layouts) => layouts.push(layout),
            LayoutStorage::Packed { codec, keys } => keys.push(codec.encode(layout)),
        }
    }
}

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

// Expansion charges one evaluation before adding at most one edge per point
// plus a pass. The all-ones offset marks an unexpanded node.
const _: () = assert!(MAX_WORK * (Bits::BITS as u64 + 1) < BoardNode::OFFSET_MASK);

// Four-byte alignment keeps one layout ID and one metadata word in 12 bytes.
#[repr(C, packed(4))]
pub(super) struct BoardNode {
    pub(super) board_id: u32,
    meta: u64,
}

impl BoardNode {
    const COUNT_SHIFT: u32 = 40;
    const PAID_SHIFT: u32 = 48;
    const TERMINAL_SHIFT: u32 = 49;
    const BAN_SHIFT: u32 = 51;
    const TURN_SHIFT: u32 = 59;
    const DEATH_CHECKED: u64 = 1 << 60;
    const OFFSET_MASK: u64 = (1 << Self::COUNT_SHIFT) - 1;
    const PAID_MASK: u64 = 1 << Self::PAID_SHIFT;
    const TERMINAL_MASK: u64 = 0b11 << Self::TERMINAL_SHIFT;

    pub(super) fn config(&self, layouts: &BoardLayouts) -> Config {
        let layout = layouts.get(self.board_id as usize);
        Config {
            board: layout.board,
            goals: layout.goals,
            turn: self.turn(),
            ban: self.ban(),
        }
    }

    fn turn(&self) -> Side {
        if (self.meta >> Self::TURN_SHIFT) & 1 == 0 {
            Side::Attack
        } else {
            Side::Defense
        }
    }

    pub(super) fn checked_death(&self) -> bool {
        self.meta & Self::DEATH_CHECKED != 0
    }

    pub(super) fn mark_death_checked(&mut self) {
        self.meta |= Self::DEATH_CHECKED;
    }

    pub(super) fn ban(&self) -> Option<u8> {
        let point = (self.meta >> Self::BAN_SHIFT) as u8;
        (point != u8::MAX).then_some(point)
    }

    pub(super) fn expanded(&self) -> bool {
        self.meta & Self::OFFSET_MASK != Self::OFFSET_MASK
    }

    pub(super) fn first_edge(&self) -> usize {
        debug_assert!(self.expanded());
        (self.meta & Self::OFFSET_MASK) as usize
    }

    pub(super) fn start_edges(&mut self, offset: usize) {
        debug_assert!((offset as u64) < Self::OFFSET_MASK);
        self.meta = (self.meta & !Self::OFFSET_MASK) | offset as u64;
    }

    pub(super) fn legal_count(&self, ko: bool) -> u8 {
        let count = (self.meta >> Self::COUNT_SHIFT) as u8;
        // Only a play at the single ko-ban point can require a threat.
        count - u8::from(!ko && self.meta & Self::PAID_MASK != 0)
    }

    pub(super) fn add_edge(&mut self, paid: bool) {
        debug_assert!(!paid || self.meta & Self::PAID_MASK == 0);
        self.meta += 1 << Self::COUNT_SHIFT;
        self.meta |= u64::from(paid) << Self::PAID_SHIFT;
    }

    #[cfg(test)]
    pub(super) fn set_counts(&mut self, [off, on]: [u8; 2]) {
        debug_assert_eq!(self.legal_count(true), 0);
        assert!(off <= on && on - off <= 1);
        self.meta |=
            (u64::from(on) << Self::COUNT_SHIFT) | (u64::from(on != off) << Self::PAID_SHIFT);
    }

    pub(super) fn terminal(&self) -> Option<Side> {
        match (self.meta & Self::TERMINAL_MASK) >> Self::TERMINAL_SHIFT {
            1 => Some(Side::Attack),
            2 => Some(Side::Defense),
            _ => None,
        }
    }

    pub(super) fn set_terminal(&mut self, side: Option<Side>) {
        let terminal = side.map_or(0, |side| side as u64 + 1);
        self.meta = (self.meta & !Self::TERMINAL_MASK) | (terminal << Self::TERMINAL_SHIFT);
    }

    pub(super) fn edges(&self) -> std::ops::Range<usize> {
        if !self.expanded() {
            return 0..0;
        }
        let first = self.first_edge();
        first..first + usize::from(self.legal_count(true))
    }

    pub(super) fn new(config: Config, board_id: u32) -> Self {
        Self {
            board_id,
            meta: Self::OFFSET_MASK
                | (u64::from(config.ban.unwrap_or(u8::MAX)) << Self::BAN_SHIFT)
                | ((config.turn as u64) << Self::TURN_SHIFT),
        }
    }
}

pub(super) type BoardNodes = BlockArray<BoardNode>;

/// Dense IDs without reallocating and copying an entire growing table.
pub(super) struct BlockArray<T> {
    blocks: Vec<Vec<T>>,
    len: usize,
}

impl<T> Default for BlockArray<T> {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            len: 0,
        }
    }
}

impl<T> BlockArray<T> {
    const BLOCK_LEN: usize = 4096;

    pub(super) fn reserve(&mut self, additional: usize) -> Result<()> {
        let needed = (self.len + additional).div_ceil(Self::BLOCK_LEN);
        while self.blocks.len() < needed {
            let mut block = Vec::new();
            block
                .try_reserve_exact(Self::BLOCK_LEN)
                .map_err(|_| Stop::Limit)?;
            self.blocks.try_reserve(1).map_err(|_| Stop::Limit)?;
            self.blocks.push(block);
        }
        Ok(())
    }

    pub(super) fn push(&mut self, value: T) -> Result<()> {
        self.reserve(1)?;
        self.blocks[self.len / Self::BLOCK_LEN].push(value);
        self.len += 1;
        Ok(())
    }

    fn resize_with(&mut self, len: usize, mut make: impl FnMut() -> T) -> Result<()> {
        debug_assert!(len >= self.len);
        self.reserve(len - self.len)?;
        while self.len < len {
            let block = &mut self.blocks[self.len / Self::BLOCK_LEN];
            let take = (len - self.len).min(Self::BLOCK_LEN - block.len());
            block.resize_with(block.len() + take, &mut make);
            self.len += take;
        }
        Ok(())
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn get(&self, id: usize) -> Option<&T> {
        self.blocks
            .get(id / Self::BLOCK_LEN)?
            .get(id % Self::BLOCK_LEN)
    }

    #[cfg(test)]
    fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.blocks.iter_mut().flatten()
    }
}

impl<T> Index<usize> for BlockArray<T> {
    type Output = T;

    fn index(&self, index: usize) -> &T {
        &self.blocks[index / Self::BLOCK_LEN][index % Self::BLOCK_LEN]
    }
}

impl<T> IndexMut<usize> for BlockArray<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        &mut self.blocks[index / Self::BLOCK_LEN][index % Self::BLOCK_LEN]
    }
}

#[cfg(test)]
impl FromIterator<BoardNode> for BoardNodes {
    fn from_iter<I: IntoIterator<Item = BoardNode>>(nodes: I) -> Self {
        let mut result = Self::default();
        for node in nodes {
            result.push(node).unwrap();
        }
        result
    }
}

/// Intern stone layouts and surviving targets once. A layout may be reached
/// with either turn or with a ko ban, all sharing the same board terminal.
#[derive(Default)]
pub(super) struct BoardIndex {
    // The hash table stores IDs; each key lives in the layout array.
    boards: HashTable<u32>,
    board_hash: RandomState,
    pub(super) layouts: BoardLayouts,
    packed_seed: u64,
    // Both tables grow with the number of distinct boards. Grow in blocks
    // to avoid temporarily retaining two large buffers on Wasm reallocation.
    // Keep terminal bytes separate to avoid padding each pair of node IDs.
    ordinary: BlockArray<[Option<NonZeroU32>; 2]>,
    pub(super) terminals: BlockArray<Option<Option<Side>>>,
    // Ko-banned positions also own their keys in the node array.
    banned: HashTable<u32>,
}

impl BoardIndex {
    pub(super) fn new(grid: &Grid, root: Config) -> Self {
        let mut index = Self::default();
        if let Some(codec) = PackedLayout::for_grid(grid, root) {
            index.layouts = BoardLayouts(LayoutStorage::Packed {
                codec,
                keys: Vec::new(),
            });
            index.packed_seed = index.board_hash.hash_one(0u64);
        }
        index
    }

    fn packed_hash(seed: u64, key: u64) -> u64 {
        // SplitMix64 finalizer for a single seeded integer key.
        let mut mixed = key ^ seed;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d049bb133111eb);
        mixed ^ (mixed >> 31)
    }

    pub(super) fn existing_ordinary(&self, config: Config) -> Option<u32> {
        debug_assert!(config.ban.is_none());
        let layout = config.layout();
        let board = match &self.layouts.0 {
            LayoutStorage::Wide(layouts) => self
                .boards
                .find(self.board_hash.hash_one(layout.board), |id| {
                    layouts[*id as usize] == layout
                }),
            LayoutStorage::Packed { codec, keys } => {
                let key = codec.encode(layout);
                self.boards
                    .find(Self::packed_hash(self.packed_seed, key), |id| {
                        keys[*id as usize] == key
                    })
            }
        }?;
        Some(self.ordinary[*board as usize][config.turn as usize]?.get() - 1)
    }

    pub(super) fn node(&mut self, config: Config, nodes: &mut BoardNodes) -> Result<u32> {
        let layout = config.layout();
        let hash = &self.board_hash;
        let seed = self.packed_seed;
        let before = self.layouts.len();
        let board = match &mut self.layouts.0 {
            LayoutStorage::Wide(layouts) => {
                // Bucket by stones; equality also includes the remaining targets.
                Self::intern(&mut self.boards, layouts, layout, |key| {
                    hash.hash_one(key.board)
                })
            }
            LayoutStorage::Packed { codec, keys } => {
                Self::intern(&mut self.boards, keys, codec.encode(layout), |key| {
                    Self::packed_hash(seed, key)
                })
            }
        }?;
        if board as usize == before {
            self.ordinary.push([None; 2])?;
            self.terminals.push(None)?;
        }
        self.node_on_board(board, config, nodes)
    }

    fn intern<K: Copy + Eq>(
        index: &mut HashTable<u32>,
        keys: &mut Vec<K>,
        key: K,
        hash: impl Fn(K) -> u64,
    ) -> Result<u32> {
        let existing = |id: &u32| keys[*id as usize];
        match index.entry(hash(key), |id| existing(id) == key, |id| hash(existing(id))) {
            Entry::Occupied(entry) => Ok(*entry.get()),
            Entry::Vacant(entry) => {
                let id = u32::try_from(keys.len())
                    .map_err(|_| Stop::Error("too many board configurations"))?;
                entry.insert(id);
                keys.push(key);
                Ok(id)
            }
        }
    }

    pub(super) fn node_on_board(
        &mut self,
        board: u32,
        config: Config,
        nodes: &mut BoardNodes,
    ) -> Result<u32> {
        if let Some(ban) = config.ban {
            let key = (board, config.turn, ban);
            let node_key = |id: &u32| {
                let node = &nodes[*id as usize];
                (
                    node.board_id,
                    node.turn(),
                    node.ban().expect("indexed ko ban"),
                )
            };
            let hash = &self.board_hash;
            return match self.banned.entry(
                hash.hash_one(key),
                |id| node_key(id) == key,
                |id| hash.hash_one(node_key(id)),
            ) {
                Entry::Occupied(entry) => Ok(*entry.get()),
                Entry::Vacant(entry) => {
                    let id = u32::try_from(nodes.len() + 1)
                        .map_err(|_| Stop::Error("too many board configurations"))?
                        - 1;
                    nodes.push(BoardNode::new(config, board))?;
                    entry.insert(id);
                    Ok(id)
                }
            };
        }

        let slot = &mut self.ordinary[board as usize][config.turn as usize];
        if let Some(id) = slot {
            return Ok(id.get() - 1);
        }
        let id = u32::try_from(nodes.len() + 1)
            .map_err(|_| Stop::Error("too many board configurations"))?;
        nodes.push(BoardNode::new(config, board))?;
        *slot = NonZeroU32::new(id);
        Ok(id - 1)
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

// A graph stores many more edges than nodes. Use two-byte alignment so a
// four-byte child and the two-byte move and flags occupy six bytes together.
#[repr(C, packed(2))]
pub(super) struct BoardEdge {
    child: u32,
    move_and_flags: u16,
}

impl BoardEdge {
    // Node allocation checks the one-based encoding, so this cannot be a real ID.
    pub(super) const DEFERRED: u32 = u32::MAX;

    // This edge can remember a negative terminal check without a layout ID.
    const NONTERMINAL: u16 = 1 << 11;

    pub(super) fn mark_nonterminal(&mut self) {
        debug_assert!(self.deferred());
        self.move_and_flags |= Self::NONTERMINAL;
    }

    pub(super) fn checked_nonterminal(&self) -> bool {
        self.move_and_flags & Self::NONTERMINAL != 0
    }

    pub(super) fn deferred(&self) -> bool {
        self.child == Self::DEFERRED
    }

    /// Deferred placements never capture, project the board or create a ban.
    pub(super) fn deferred_config(&self, mut parent: Config) -> Config {
        debug_assert!(self.deferred());
        let Move::Play(q) = self.movement() else {
            unreachable!()
        };
        parent.board.0[parent.turn as usize] |= 1 << q;
        parent.turn = parent.turn.other();
        parent.ban = None;
        parent
    }

    pub(super) fn attach(&mut self, id: u32) {
        debug_assert!(self.deferred() && id != Self::DEFERRED);
        self.child = id;
    }

    const PASS: u16 = Bits::BITS as u16;
    const IRREVERSIBLE: u16 = 1 << 8;
    const LARGE_ATARI: u16 = 1 << 9;
    const IRREVERSIBLE_IF_FRESH: u16 = 1 << 10;

    pub(super) fn new(child: u32, point: Option<u8>, irreversible: bool) -> Self {
        debug_assert!(point.is_none_or(|point| u16::from(point) < Self::PASS));
        let move_and_flags =
            point.map_or(Self::PASS, u16::from) | (u16::from(irreversible) * Self::IRREVERSIBLE);
        Self {
            child,
            move_and_flags,
        }
    }

    pub(super) fn child(&self) -> u32 {
        self.child
    }

    pub(super) fn movement(&self) -> Move {
        let point = self.move_and_flags & 0xff;
        if point == Self::PASS {
            Move::Pass
        } else {
            Move::Play(usize::from(point))
        }
    }

    pub(super) fn requires_ko(&self, ban: Option<u8>) -> bool {
        ban.is_some_and(|point| self.move_and_flags as u8 == point)
    }

    pub(super) fn irreversible(&self) -> bool {
        self.move_and_flags & Self::IRREVERSIBLE != 0
    }

    pub(super) fn irreversible_if_fresh(&self) -> bool {
        self.move_and_flags & Self::IRREVERSIBLE_IF_FRESH != 0
    }

    pub(super) fn mark_irreversible_if_fresh(&mut self, enabled: bool) {
        self.move_and_flags |= u16::from(enabled) * Self::IRREVERSIBLE_IF_FRESH;
    }

    pub(super) fn large_atari(&self) -> bool {
        self.move_and_flags & Self::LARGE_ATARI != 0
    }

    pub(super) fn mark_large_atari_if(&mut self, large_atari: bool) {
        self.move_and_flags |= u16::from(large_atari) * Self::LARGE_ATARI;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_array_keeps_ids_when_appending_across_a_block_boundary() {
        let mut array = BlockArray::<usize>::default();
        let boundary = BlockArray::<usize>::BLOCK_LEN;
        let mut value = 0;
        array
            .resize_with(boundary + 2, || {
                value += 1;
                value
            })
            .unwrap();
        array.push(boundary + 3).unwrap();

        assert_eq!(array.len(), boundary + 3);
        assert_eq!(array[boundary - 1], boundary);
        assert_eq!(array[boundary], boundary + 1);
        assert_eq!(array[boundary + 2], boundary + 3);
        assert_eq!(array.get(boundary + 3), None);
    }

    #[test]
    fn board_ids_and_terminals_survive_growth_across_blocks() {
        let mut index = BoardIndex::default();
        let mut nodes = BoardNodes::default();
        let config = |bits: usize, turn| Config {
            board: Board([bits as Bits, 1 << 16]),
            goals: 1 << 16,
            turn,
            ban: None,
        };
        let count = BlockArray::<BoardNode>::BLOCK_LEN + 2;
        for i in 0..count {
            let id = index.node(config(i, Side::Attack), &mut nodes).unwrap();
            assert_eq!(id as usize, i);
            assert_eq!(index.terminals[i], None);
            index.terminals[i] = Some((i % 2 == 0).then_some(Side::Attack));
        }
        for i in (0..count).rev() {
            let first = index.node(config(i, Side::Attack), &mut nodes).unwrap();
            let other = index.node(config(i, Side::Defense), &mut nodes).unwrap();
            assert_eq!(first as usize, i);
            assert_ne!(other, first);
            assert_eq!(nodes[other as usize].board_id, first);
            assert_eq!(
                index.terminals[i],
                Some((i % 2 == 0).then_some(Side::Attack))
            );
        }
        assert_eq!(index.layouts.len(), count);
        assert_eq!(nodes.len(), 2 * count);
    }

    #[test]
    fn packed_node_keeps_configuration_and_edge_metadata_independent() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Defense,
            ban: Some(127),
            goals: 2,
        };
        let mut layouts = BoardLayouts::default();
        layouts.push(config.layout());
        let mut node = BoardNode::new(config, 0);
        assert_eq!(std::mem::size_of::<BoardNode>(), 12);
        assert!(!node.expanded());
        let offset = 1 << (usize::BITS.min(BoardNode::COUNT_SHIFT) - 1);
        node.set_terminal(Some(Side::Attack));
        node.start_edges(offset);
        for _ in 0..128 {
            node.add_edge(false);
        }
        node.add_edge(true);
        assert_eq!(node.edges(), offset..offset + 129);
        assert_eq!(node.legal_count(false), 128);
        assert_eq!(node.terminal(), Some(Side::Attack));
        node.set_terminal(None);
        assert_eq!(node.terminal(), None);
        assert_eq!(node.config(&layouts), config);
    }

    #[test]
    fn packed_graph_keeps_large_offsets_and_distinguishes_pass_from_play() {
        let config = Config {
            board: Board([0, 0]),
            turn: Side::Defense,
            ban: None,
            goals: 0,
        };
        let mut node = BoardNode::new(config, 0);
        assert!(!node.expanded());
        assert_eq!(node.edges(), 0..0);

        let start = usize::try_from(1u64 << 38).unwrap_or(1024);
        node.start_edges(start);
        for _ in 0..128 {
            node.add_edge(false);
        }
        node.add_edge(true);
        node.set_terminal(Some(Side::Defense));
        assert_eq!(node.edges(), start..start + 129);
        assert_eq!(node.legal_count(false), 128);
        assert_eq!(node.terminal(), Some(Side::Defense));

        let point = (Bits::BITS - 1) as u8;
        let mut play = BoardEdge::new(u32::MAX, Some(point), true);
        play.mark_large_atari_if(true);
        assert_eq!(play.child(), u32::MAX);
        assert_eq!(play.movement(), Move::Play(usize::from(point)));
        assert!(play.requires_ko(Some(point)));
        assert!(play.irreversible());
        assert!(play.large_atari());

        let pass = BoardEdge::new(0, None, false);
        assert_eq!(pass.movement(), Move::Pass);
        assert!(!pass.requires_ko(Some(point)));
        assert!(!pass.large_atari());
    }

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
