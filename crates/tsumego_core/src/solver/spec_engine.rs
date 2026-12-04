//! Exact reference solver for tsumego-spec, using the full legal move set.
use std::{
    collections::{HashMap, VecDeque},
    fmt,
    num::NonZeroU8,
};

pub(super) type Bits = u128;
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn points(mut mask: Bits) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let p = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(p)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Side {
    Attack,
    Defense,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Attack => Self::Defense,
            Self::Defense => Self::Attack,
        }
    }

    fn sign(self) -> i8 {
        match self {
            Self::Attack => -1,
            Self::Defense => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Board(pub(super) [Bits; 2]);

impl Board {
    fn stones(self, side: Side) -> Bits {
        self.0[side as usize]
    }

    fn occupied(self) -> Bits {
        self.0[0] | self.0[1]
    }
}

#[derive(Clone)]
pub(super) struct Grid {
    edges: Vec<Bits>,
    region: Bits,
}

impl Grid {
    pub(super) fn new(width: usize, height: usize, region: Bits) -> Result<Self> {
        let size = width.checked_mul(height).ok_or("invalid size")?;
        if size == 0 || size > 128 || width > 26 || height > 26 {
            return Err("reference grid needs 1–128 intersections and SGF coordinates");
        }
        if size < 128 && region >> size != 0 {
            return Err("region is outside grid");
        }
        let mut edges = vec![0; size];
        for (i, neighbors) in edges.iter_mut().enumerate() {
            if i % width > 0 {
                *neighbors |= 1 << (i - 1);
            }
            if i % width + 1 < width {
                *neighbors |= 1 << (i + 1);
            }
            if i >= width {
                *neighbors |= 1 << (i - width);
            }
            if i + width < size {
                *neighbors |= 1 << (i + width);
            }
        }
        Ok(Self { edges, region })
    }

    fn adjacent(&self, block: Bits) -> Bits {
        points(block).fold(0, |set, p| set | self.edges[p])
    }

    fn block(&self, p: usize, side: Bits) -> Bits {
        let mut block = 1 << p;
        let mut border = block;
        while border != 0 {
            border = self.adjacent(border) & side & !block;
            block |= border;
        }
        block
    }

    fn place(&self, b: Board, side: Side, p: usize) -> Option<Board> {
        self.place_with_liberties(b, side, p)
            .map(|(board, _)| board)
    }

    fn place_with_liberties(&self, mut b: Board, side: Side, p: usize) -> Option<(Board, Bits)> {
        let bit = 1 << p;
        if bit & self.region & !b.occupied() == 0 {
            return None;
        }
        let own = side as usize;
        let opp = side.other() as usize;
        b.0[own] |= bit;
        let mut candidates = self.edges[p] & b.0[opp];
        // All other opposing blocks keep their liberties on a valid board.
        while let Some(q) = points(candidates).next() {
            let block = self.block(q, b.0[opp]);
            candidates &= !block;
            if self.adjacent(block) & !b.occupied() == 0 {
                b.0[opp] &= !block;
            }
        }
        let liberties = self.adjacent(self.block(p, b.0[own])) & !b.occupied();
        (liberties != 0).then_some((b, liberties))
    }

    pub(super) fn validate(&self, b: Board, targets: Bits) -> Result<()> {
        let size = self.edges.len();
        if b.0[0] & b.0[1] != 0 || (size < 128 && b.occupied() >> size != 0) {
            return Err("invalid stone placement");
        }
        if targets == 0 || targets & !b.stones(Side::Defense) != 0 {
            return Err("targets must be nonempty defending stones");
        }
        for stones in b.0 {
            let mut unseen = stones;
            while let Some(q) = points(unseen).next() {
                let block = self.block(q, stones);
                unseen &= !block;
                if self.adjacent(block) & !b.occupied() == 0 {
                    return Err("initial block has no liberties");
                }
                if (block & targets).count_ones() > 1 {
                    return Err("a target block has multiple representatives");
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rat(i128, i128);

impl Rat {
    fn new(num: i128, den: i128) -> Self {
        assert!(den > 0);
        let (mut a, mut b) = (num.abs(), den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self(num / a, den / a)
    }
}

impl Ord for Rat {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Arithmetic is bounded by MAX_WORK, see solve().
        (self.0 * other.1).cmp(&(other.0 * self.1))
    }
}

impl PartialOrd for Rat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Rat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.1 == 1 {
            write!(f, "{}", self.0)
        } else {
            write!(f, "{}/{}", self.0, self.1)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Dead,
    Ko([Rat; 4]),
    Alive,
}

impl Value {
    pub fn status_name(self) -> &'static str {
        match self {
            Self::Alive => "Alive",
            Self::Dead => "Dead",
            Self::Ko(_) => "Ko",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dead => f.write_str("Dead"),
            Self::Alive => f.write_str("Alive"),
            Self::Ko([p, k, bp, bk]) => write!(f, "Ko({p},{k},{bp},{bk})"),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Moments {
    n: i128,
    s: i128,
    a: i128,
    b: i128,
}

impl Moments {
    fn append(mut self, x: i8) -> Self {
        if x != 0 {
            self.n += 1;
            self.s += i128::from(x);
            self.a += self.s;
            self.b += self.a;
        }
        self
    }

    fn finite(self) -> [Rat; 2] {
        [Rat::new(self.s, 1), Rat::new(self.a - self.n * self.s, 1)]
    }

    fn close(self, before: Self) -> [Rat; 2] {
        let len = self.n - before.n;
        if len == 0 {
            return self.finite();
        }
        assert_eq!(self.s, before.s);
        let area = self.a - before.a;
        let volume = self.b - before.b;
        [
            Rat::new(area, len),
            Rat::new(2 * volume - area * (2 * before.n + len + 1), 2 * len),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    Pass,
    Play(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Config {
    pub(super) board: Board,
    pub(super) turn: Side,
    pub(super) ban: Bits,
    pub(super) goals: Bits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Resources {
    pass: bool,
    ko: bool,
}

impl Resources {
    fn index(self) -> usize {
        usize::from(self.pass) + 2 * usize::from(self.ko)
    }
}

#[derive(Clone, Copy, Default)]
struct History {
    pass: Moments,
    ko: Moments,
    frozen_pass: Option<[Rat; 2]>,
    frozen_ko: Option<[Rat; 2]>,
    pass_count: u64,
    ply: usize,
}

impl History {
    fn step(mut self, state: Config, m: Move, fuel: Resources) -> Self {
        self.ply += 1;
        match m {
            Move::Pass => {
                self.pass_count += 1;
                if fuel.pass {
                    self.pass = self.pass.append(state.turn.sign());
                }
            }
            Move::Play(p) if state.ban & (1 << p) != 0 => {
                assert!(fuel.ko);
                self.ko = self.ko.append(-state.turn.sign());
            }
            Move::Play(_) => {}
        }
        self
    }

    fn rebase(self, value: Value, resources: Resources, restore: bool) -> Value {
        let Value::Ko([pm, km, pb, kb]) = value else {
            return value;
        };
        let convert =
            |active: bool, prefix: Moments, frozen: Option<[Rat; 2]>, mu: Rat, beta: Rat| {
                if !active {
                    return if restore {
                        frozen.expect("inactive resource has a fixed evaluation")
                    } else {
                        [Rat::new(0, 1); 2]
                    };
                }
                // Prepending a finite word changes the constant coefficient by its
                // net sum and the linear coefficient by its own coefficient minus
                // the word length times the suffix's constant coefficient.
                if prefix.n == 0 {
                    return [mu, beta];
                }
                let direction = if restore { 1 } else { -1 };
                let shifted = Rat::new(mu.0 + direction * prefix.s * mu.1, mu.1);
                let suffix_mu = if restore { mu } else { shifted };
                let correction =
                    (prefix.a - prefix.n * prefix.s) * suffix_mu.1 - prefix.n * suffix_mu.0;
                let shifted_beta = Rat::new(
                    beta.0 * suffix_mu.1 + direction * correction * beta.1,
                    beta.1 * suffix_mu.1,
                );
                [shifted, shifted_beta]
            };
        let [pm, pb] = convert(resources.pass, self.pass, self.frozen_pass, pm, pb);
        let [km, kb] = convert(resources.ko, self.ko, self.frozen_ko, km, kb);
        Value::Ko([pm, km, pb, kb])
    }

    fn value(self, before: Self) -> Value {
        let [pm, pb] = self
            .frozen_pass
            .unwrap_or_else(|| self.pass.close(before.pass));
        let [km, kb] = self.frozen_ko.unwrap_or_else(|| self.ko.close(before.ko));
        Value::Ko([pm, km, pb, kb])
    }
}

#[derive(Clone, Copy)]
struct BoardProof {
    winner: Side,
    distance: usize,
}

impl BoardProof {
    fn outcome_index(self) -> usize {
        self.winner as usize
    }
}

struct BoardNode {
    config: Config,
    terminal: Option<Side>,
    parents: Vec<(usize, bool)>,
    legal_count: [usize; 2],
    first_edge: usize,
}

impl BoardNode {
    fn new(config: Config) -> Self {
        Self {
            config,
            terminal: None,
            parents: Vec::new(),
            legal_count: [0; 2],
            first_edge: 0,
        }
    }
}

/// Find configurations from which a player can force a board terminal in
/// finitely many moves. The two graphs differ in whether ko recaptures are legal.
fn board_proofs(nodes: &[BoardNode], ko: bool) -> Vec<Option<BoardProof>> {
    let mut result = vec![None; nodes.len()];
    let mut remaining: Vec<_> = nodes
        .iter()
        .map(|node| node.legal_count[ko as usize])
        .collect();
    let mut queue = VecDeque::new();
    for (i, node) in nodes.iter().enumerate() {
        if let Some(winner) = node.terminal {
            result[i] = Some(BoardProof {
                winner,
                distance: 0,
            });
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let proof = result[i].expect("queued nodes have a proof");
        for &(parent, paid_ko) in &nodes[i].parents {
            if result[parent].is_some() || (paid_ko && !ko) {
                continue;
            }
            remaining[parent] -= 1;
            // The winning player needs one response. For the other player,
            // every response must attain the same outcome. FIFO visits proofs
            // in nondecreasing distance, so each required successor is closer.
            if proof.winner == nodes[parent].config.turn || remaining[parent] == 0 {
                result[parent] = Some(BoardProof {
                    distance: proof.distance + 1,
                    ..proof
                });
                queue.push_back(parent);
            }
        }
    }
    result
}

struct Child {
    movement: Move,
    node: Option<u32>,
    config: Config,
    irreversible: bool,
    priority: u8,
}

struct BoardEdge {
    child: u32,
    point: Option<u8>,
    irreversible: bool,
}

fn board_result(winner: Side) -> Value {
    match winner {
        Side::Defense => Value::Alive,
        Side::Attack => Value::Dead,
    }
}

struct ProvenBoard {
    config: Config,
    winner: Option<Side>,
    first_edge: usize,
    proofs: [Option<BoardProof>; 2],
}

#[derive(Default)]
struct BoardGraph {
    nodes: Vec<ProvenBoard>,
    edges: Vec<BoardEdge>,
}

#[derive(Clone, Copy)]
enum Bound {
    Exact(Value),
    Upper(Value),
    Lower(Value),
}

pub(super) struct Search {
    grid: Grid,
    remaining: u64,
    pub(super) rule_states: u64,
    pub(super) attack_states: u64,
    /* Only history-independent facts are cached. */
    can_capture: HashMap<(Board, usize), bool>,
    end: HashMap<(Board, Bits), Option<Side>>,
    alpha_beta: bool,
    move_hints: HashMap<(Config, Resources), Move>,
    // Board points are 0–127. Store point + 1, with u8::MAX reserved for pass.
    graph_hints: Vec<[Option<NonZeroU8>; 4]>,
    entry_bounds: HashMap<(Config, Resources), Bound>,
    use_board_proofs: bool,
    pub(super) board_states: u64,
    board_graph: BoardGraph,
}

#[derive(Default)]
struct Epoch {
    seen: HashMap<Config, History>,
    graph_seen: HashMap<u32, History>,
    // One epoch has a fixed ko phase. Track the least ancestor rank for each outcome.
    min_rank: [Option<usize>; 2],
}

impl Epoch {
    fn push(&mut self, p: Position, proof: Option<BoardProof>) -> [Option<usize>; 2] {
        let previous = self.min_rank;
        if let Some(proof) = proof {
            let min_rank = &mut self.min_rank[proof.outcome_index()];
            *min_rank = Some(min_rank.map_or(proof.distance, |rank| rank.min(proof.distance)));
        }
        if let Some(id) = p.node {
            self.graph_seen.insert(id, p.history);
        } else {
            self.seen.insert(p.config, p.history);
        }
        previous
    }

    fn pop(&mut self, p: Position, previous_min_rank: [Option<usize>; 2]) {
        if let Some(id) = p.node {
            self.graph_seen.remove(&id);
        } else {
            self.seen.remove(&p.config);
        }
        self.min_rank = previous_min_rank;
    }

    fn earlier(&self, p: Position) -> Option<&History> {
        match p.node {
            Some(id) => self.graph_seen.get(&id),
            None => self.seen.get(&p.config),
        }
    }

    fn accepts(&self, proof: BoardProof) -> bool {
        // A certificate's required successors have the same outcome and a
        // strictly smaller rank. Only such ancestors can be revisited by it.
        self.min_rank[proof.outcome_index()].is_none_or(|rank| rank >= proof.distance)
    }
}

#[derive(Clone, Copy)]
struct Position {
    config: Config,
    // Present when configurations and transitions come from the prepared graph.
    node: Option<u32>,
    resources: Resources,
    history: History,
}

impl Position {
    fn child(self, successor: &Child) -> Self {
        Self {
            config: successor.config,
            node: successor.node,
            history: self
                .history
                .step(self.config, successor.movement, self.resources),
            ..self
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Ending {
    Board(Value),
    Cycle(Value, usize, [i128; 2]),
}

impl Ending {
    fn value(self) -> Value {
        match self {
            Self::Board(v) | Self::Cycle(v, _, _) => v,
        }
    }
}

enum Inspection {
    Finish(Ending),
    Retire(Position),
    Choose,
}

pub const MAX_WORK: u64 = 1_000_000_000;

impl Search {
    pub(super) fn new(
        grid: Grid,
        remaining: u64,
        alpha_beta: bool,
        use_board_proofs: bool,
    ) -> Self {
        Self {
            grid,
            remaining,
            rule_states: 0,
            attack_states: 0,
            can_capture: HashMap::new(),
            end: HashMap::new(),
            alpha_beta,
            move_hints: HashMap::new(),
            graph_hints: Vec::new(),
            entry_bounds: HashMap::new(),
            use_board_proofs,
            board_states: 0,
            board_graph: BoardGraph::default(),
        }
    }

    fn charge(&mut self) -> Result<()> {
        self.remaining = self.remaining.checked_sub(1).ok_or("work limit reached")?;
        Ok(())
    }

    // Exact UL test: evaluate the attack-only DAG, where every move adds
    // an attack stone. An outside liberty gives a proved early exit.
    fn capturable(&mut self, b: Board, goal: usize) -> Result<bool> {
        let key = (b, goal);
        if let Some(&answer) = self.can_capture.get(&key) {
            return Ok(answer);
        }
        self.charge()?;
        self.attack_states += 1;
        let block = self.grid.block(goal, b.stones(Side::Defense));
        let liberties = self.grid.adjacent(block) & !b.occupied();
        // With two singleton liberties wholly surrounded by this block, neither
        // is a legal attack-only placement while the other remains empty.
        let sealed = points(liberties)
            .filter(|&q| self.grid.edges[q] & !block == 0)
            .take(2)
            .count();
        let mut found = false;
        if liberties & !self.grid.region == 0 && sealed < 2 {
            // Earlier adjacent trials often supply a short witness.
            let empty = self.grid.region & !b.occupied();
            for q in points(liberties).chain(points(empty & !liberties)) {
                if let Some(next) = self.grid.place(b, Side::Attack, q) {
                    if next.stones(Side::Defense) & (1 << goal) == 0
                        || self.capturable(next, goal)?
                    {
                        found = true;
                        break;
                    }
                }
            }
        }
        self.can_capture.insert(key, found);
        Ok(found)
    }

    fn board_end(&mut self, c: Config) -> Result<Option<Side>> {
        let key = (c.board, c.goals);
        if let Some(&value) = self.end.get(&key) {
            return Ok(value);
        }
        let mut winner = (c.goals == 0).then_some(Side::Attack);
        for goal in points(c.goals) {
            if !self.capturable(c.board, goal)? {
                winner = Some(Side::Defense);
                break;
            }
        }
        self.end.insert(key, winner);
        Ok(winner)
    }

    fn inspect(&mut self, p: Position, epoch: &Epoch) -> Result<Inspection> {
        self.charge()?;
        self.rule_states += 1;
        let winner = match p.node {
            Some(id) => self.board_graph.nodes[id as usize].winner,
            None => self.board_end(p.config)?,
        };
        if let Some(winner) = winner {
            return Ok(Inspection::Finish(Ending::Board(board_result(winner))));
        }
        let Some(&before) = epoch.earlier(p) else {
            return Ok(Inspection::Choose);
        };
        let h = p.history;
        let diff = [h.pass.s - before.pass.s, h.ko.s - before.ko.s];
        let finish = |v| Ok(Inspection::Finish(Ending::Cycle(v, before.ply, diff)));
        if diff != [0, 0] {
            return finish(if diff > [0, 0] {
                Value::Alive
            } else {
                Value::Dead
            });
        }
        if h.ko.n > before.ko.n {
            return finish(h.value(before));
        }
        if h.pass_count == before.pass_count {
            return finish(Value::Alive);
        }
        let mut next = p;
        if p.resources.pass {
            next.resources.pass = false;
            next.history.frozen_pass = Some(h.pass.close(before.pass));
        } else if p.resources.ko {
            next.resources.ko = false;
            next.history.frozen_ko = Some(h.ko.close(before.ko));
        } else {
            return finish(Value::Alive);
        }
        Ok(Inspection::Retire(next))
    }

    fn children(&self, p: Position) -> Vec<Child> {
        let c = p.config;
        let ko_enabled = p.resources.ko;
        let Some(id) = p.node.map(|id| id as usize) else {
            return self
                .generate_children(c, ko_enabled)
                .into_iter()
                .map(|(m, child, irreversible)| {
                    let winner = self.end.get(&(child.board, child.goals)).copied().flatten();
                    Child {
                        movement: m,
                        node: None,
                        config: child,
                        irreversible,
                        priority: Self::move_priority(c, child, winner),
                    }
                })
                .collect();
        };
        let start = self.board_graph.nodes[id].first_edge;
        let end = self
            .board_graph
            .nodes
            .get(id + 1)
            .map_or(self.board_graph.edges.len(), |node| node.first_edge);
        self.board_graph.edges[start..end]
            .iter()
            .filter_map(|edge| {
                let m = edge
                    .point
                    .map_or(Move::Pass, |p| Move::Play(usize::from(p)));
                if !ko_enabled && matches!(m, Move::Play(q) if c.ban & (1 << q) != 0) {
                    return None;
                }
                let child = &self.board_graph.nodes[edge.child as usize];
                Some(Child {
                    movement: m,
                    node: Some(edge.child),
                    config: child.config,
                    irreversible: edge.irreversible,
                    priority: Self::move_priority(c, child.config, child.winner),
                })
            })
            .collect()
    }

    fn move_priority(parent: Config, child: Config, winner: Option<Side>) -> u8 {
        if winner == Some(parent.turn) || (child.goals == 0 && parent.turn == Side::Attack) {
            0
        } else if parent.goals != child.goals {
            2
        } else {
            3
        }
    }

    fn generate_children(&self, c: Config, ko_enabled: bool) -> Vec<(Move, Config, bool)> {
        let turn = c.turn.other();
        let mut moves = Vec::new();
        for q in points(self.grid.region & !c.board.occupied()) {
            if !ko_enabled && c.ban & (1 << q) != 0 {
                continue;
            }
            let Some((board, liberties)) = self.grid.place_with_liberties(c.board, c.turn, q)
            else {
                continue;
            };
            let mut ban = 0;
            // A restoring placement must occupy a captured stone's point.
            // If multiple opposing stones were captured, one play cannot
            // restore them all.
            let captured = c.board.stones(turn) & !board.stones(turn);
            if captured.is_power_of_two() {
                let r = captured.trailing_zeros() as usize;
                if self.grid.place(board, turn, r) == Some(c.board) {
                    ban = captured;
                }
            }
            let goals = c.goals & board.stones(Side::Defense);
            moves.push((
                Move::Play(q),
                Config {
                    board,
                    turn,
                    ban,
                    goals,
                },
                liberties & !self.grid.region != 0 || goals != c.goals,
            ));
        }
        moves.push((Move::Pass, Config { turn, ban: 0, ..c }, false));
        moves
    }

    fn prepare_board_proofs(&mut self, root: Config) -> Result<()> {
        let mut index = HashMap::from([(root, 0)]);
        let mut nodes = vec![BoardNode::new(root)];
        let mut edges = Vec::new();
        let mut next = 0;
        while next < nodes.len() {
            self.charge()?;
            self.board_states += 1;
            let config = nodes[next].config;
            nodes[next].first_edge = edges.len();
            nodes[next].terminal = self.board_end(config)?;
            if nodes[next].terminal.is_none() {
                for (m, child, irreversible) in self.generate_children(config, true) {
                    let paid = matches!(m, Move::Play(q) if config.ban & (1 << q) != 0);
                    let id = *index.entry(child).or_insert_with(|| {
                        nodes.push(BoardNode::new(child));
                        nodes.len() - 1
                    });
                    let point = match m {
                        Move::Play(q) => Some(q as u8),
                        Move::Pass => None,
                    };
                    edges.push(BoardEdge {
                        child: u32::try_from(id).map_err(|_| "too many board configurations")?,
                        point,
                        irreversible,
                    });
                    nodes[id].parents.push((next, paid));
                    nodes[next].legal_count[1] += 1;
                    nodes[next].legal_count[0] += usize::from(!paid);
                }
            }
            next += 1;
        }
        drop(index);
        let without_ko = board_proofs(&nodes, false);
        let with_ko = board_proofs(&nodes, true);
        let nodes: Vec<_> = nodes
            .into_iter()
            .zip(without_ko.into_iter().zip(with_ko))
            .map(|(node, (off, on))| ProvenBoard {
                config: node.config,
                winner: node.terminal,
                first_edge: node.first_edge,
                proofs: [off, on],
            })
            .collect();
        self.graph_hints.resize(nodes.len(), [None; 4]);
        self.board_graph = BoardGraph { nodes, edges };
        Ok(())
    }

    fn hint(&self, p: Position) -> Option<Move> {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = self.graph_hints[node as usize][phase]?.get();
            Some(if byte == u8::MAX {
                Move::Pass
            } else {
                Move::Play(usize::from(byte - 1))
            })
        } else {
            self.move_hints.get(&(p.config, p.resources)).copied()
        }
    }

    fn save_hint(&mut self, p: Position, m: Move) {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = match m {
                Move::Pass => u8::MAX,
                Move::Play(q) => (q as u8) + 1,
            };
            self.graph_hints[node as usize][phase] = NonZeroU8::new(byte);
        } else {
            self.move_hints.insert((p.config, p.resources), m);
        }
    }

    fn proof(&self, p: Position) -> Option<BoardProof> {
        self.board_graph.nodes[p.node? as usize].proofs[p.resources.ko as usize]
    }

    fn child_value(
        &mut self,
        child: Position,
        irreversible: bool,
        epoch: &mut Epoch,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Result<Value> {
        if irreversible {
            // An anchored stone cannot be removed, and an old position with
            // that same anchored stone would have prevented us from playing it.
            // Captured goals also never return. Only the revisit history is cut.
            self.entry_value(child, alpha, beta)
        } else {
            self.value(child, epoch, alpha, beta)
        }
    }

    // Only called when prior positions cannot trigger a revisit, after a
    // resource deactivation or a placement that made the prior boards unreachable.
    fn entry_value(
        &mut self,
        p: Position,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Result<Value> {
        if !self.alpha_beta {
            return self.value(p, &mut Epoch::default(), alpha, beta);
        }
        let key = (p.config, p.resources);
        let restore = |value| p.history.rebase(value, p.resources, true);
        if let Some(&bound) = self.entry_bounds.get(&key) {
            match bound {
                Bound::Exact(v) => return Ok(restore(v)),
                Bound::Upper(v) => {
                    let v = restore(v);
                    if alpha.is_some_and(|a| v <= a) {
                        return Ok(v);
                    }
                }
                Bound::Lower(v) => {
                    let v = restore(v);
                    if beta.is_some_and(|b| v >= b) {
                        return Ok(v);
                    }
                }
            }
        }
        let value = self.value(p, &mut Epoch::default(), alpha, beta)?;
        let relative = p.history.rebase(value, p.resources, false);
        let bound = if alpha.is_some_and(|a| value <= a) {
            Bound::Upper(relative)
        } else if beta.is_some_and(|b| value >= b) {
            Bound::Lower(relative)
        } else {
            Bound::Exact(relative)
        };
        self.entry_bounds
            .entry(key)
            .and_modify(|prior| {
                *prior = match (*prior, bound) {
                    (Bound::Lower(a), Bound::Lower(b)) => Bound::Lower(a.max(b)),
                    (Bound::Upper(a), Bound::Upper(b)) => Bound::Upper(a.min(b)),
                    (Bound::Lower(a), Bound::Upper(b)) | (Bound::Upper(b), Bound::Lower(a))
                        if a == b =>
                    {
                        Bound::Exact(a)
                    }
                    (_, new) => new,
                };
            })
            .or_insert(bound);
        Ok(value)
    }

    fn value(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        mut alpha: Option<Value>,
        mut beta: Option<Value>,
    ) -> Result<Value> {
        match self.inspect(p, epoch)? {
            Inspection::Finish(end) => return Ok(end.value()),
            Inspection::Retire(u) => return self.entry_value(u, alpha, beta),
            Inspection::Choose => {}
        }
        let proof = self.proof(p);
        if let Some(proof) = proof.filter(|&proof| epoch.accepts(proof)) {
            return Ok(board_result(proof.winner));
        }
        let maximize = p.config.turn == Side::Defense;
        let mut best = if maximize { Value::Dead } else { Value::Alive };
        let previous_min_rank = epoch.push(p, proof);
        let result = (|| {
            let mut children = self.children(p);
            let hint = self.hint(p);
            children.sort_by_key(|child| {
                if child.priority != 0 && hint == Some(child.movement) {
                    1
                } else {
                    child.priority
                }
            });
            let mut best_move = None;
            for child in children {
                let m = child.movement;
                let val =
                    self.child_value(p.child(&child), child.irreversible, epoch, alpha, beta)?;
                if best_move.is_none() || (maximize && val > best) || (!maximize && val < best) {
                    best_move = Some(m);
                }
                if maximize {
                    best = best.max(val);
                    alpha = Some(alpha.map_or(best, |bound| bound.max(best)));
                } else {
                    best = best.min(val);
                    beta = Some(beta.map_or(best, |bound| bound.min(best)));
                }
                if self.alpha_beta
                    && (matches!((alpha, beta), (Some(lo), Some(hi)) if lo >= hi)
                        || (maximize && best == Value::Alive)
                        || (!maximize && best == Value::Dead))
                {
                    break;
                }
            }
            if let Some(m) = best_move {
                // The search result may be a bound and depends on the history.
                // Reuse only the move, as an ordering hint for another visit.
                self.save_hint(p, m);
            }
            Ok(best)
        })();
        epoch.pop(p, previous_min_rank);
        result
    }

    fn principal_line(
        &mut self,
        mut p: Position,
        target: Value,
        mut epoch: Epoch,
        line: &mut Line,
    ) -> Result<()> {
        loop {
            match self.inspect(p, &epoch)? {
                Inspection::Finish(end) => {
                    assert_eq!(end.value(), target);
                    line.end = end;
                    return Ok(());
                }
                Inspection::Retire(next) => {
                    line.deactivations.push((p.history.ply, p.resources.pass));
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Choose => {
                    epoch.push(p, self.proof(p));
                    let mut chosen = None;
                    for successor in self.children(p) {
                        let child = p.child(&successor);
                        if self.child_value(
                            child,
                            successor.irreversible,
                            &mut epoch,
                            None,
                            None,
                        )? == target
                        {
                            if successor.irreversible {
                                epoch = Epoch::default();
                            }
                            line.steps.push(Step::new(p, successor.movement, child));
                            chosen = Some(child);
                            break;
                        }
                    }
                    p = chosen.expect("the minimax value has an attaining move");
                }
            }
        }
    }

    pub(super) fn solve(&mut self, root: Config, trace: bool) -> Result<Output> {
        // MAX_WORK bounds the number of placements on a line and keeps the
        // moments and exact rational comparisons within i128.
        let mut p = Position {
            config: root,
            node: None,
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        };
        let mut epoch = Epoch::default();
        if let Inspection::Finish(end) = self.inspect(p, &epoch)? {
            return Ok(Output {
                value: end.value(),
                initial: Vec::new(),
                line: trace.then(|| Line {
                    steps: Vec::new(),
                    deactivations: Vec::new(),
                    end,
                }),
            });
        }
        if self.use_board_proofs {
            self.prepare_board_proofs(root)?;
            p.node = Some(0);
        }
        if !trace {
            return Ok(Output {
                value: self.value(p, &mut epoch, None, None)?,
                initial: Vec::new(),
                line: None,
            });
        }
        epoch.push(p, self.proof(p));
        let mut initial = Vec::new();
        let mut best = None;
        for successor in self.children(p) {
            let child = p.child(&successor);
            let value = self.child_value(child, successor.irreversible, &mut epoch, None, None)?;
            initial.push((successor.movement, value));
            if best
                .as_ref()
                .is_none_or(|&(current, _, _, _)| match root.turn {
                    Side::Attack => value < current,
                    Side::Defense => value > current,
                })
            {
                best = Some((value, successor.movement, child, successor.irreversible));
            }
        }
        let (value, first, child, irreversible) = best.expect("pass is always legal");
        if irreversible {
            epoch = Epoch::default();
        }
        let mut line = Line {
            steps: vec![Step::new(p, first, child)],
            deactivations: Vec::new(),
            end: Ending::Board(value),
        };
        self.principal_line(child, value, epoch, &mut line)?;
        Ok(Output {
            value,
            initial,
            line: Some(line),
        })
    }
}

pub(super) struct Output {
    pub(super) value: Value,
    pub(super) initial: Vec<(Move, Value)>,
    pub(super) line: Option<Line>,
}

pub(super) struct Line {
    pub(super) steps: Vec<Step>,
    pub(super) deactivations: Vec<(usize, bool)>,
    pub(super) end: Ending,
}

pub(super) struct Step {
    pub(super) movement: Move,
    pub(super) paid_ko: bool,
    pub(super) board: Board,
    pub(super) goals: Bits,
}

impl Step {
    fn new(p: Position, movement: Move, child: Position) -> Self {
        let paid_ko = matches!(movement, Move::Play(q) if p.config.ban & (1 << q) != 0);
        Self {
            movement,
            paid_ko,
            board: child.config.board,
            goals: child.config.goals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finite_prefix_and_frozen_pass_round_trip_a_ko_bound() {
        let history = History {
            ko: Moments::default().append(1).append(-1).append(1),
            frozen_pass: Some([Rat::new(13, 2), Rat::new(-3, 4)]),
            ..History::default()
        };
        let resources = Resources {
            pass: false,
            ko: true,
        };
        // The infinite ko suffix is (+,-) repeated. The actual ko sequence
        // prepends (+,-,+), while the earlier pass value is kept as recorded.
        let relative = Value::Ko([
            Rat::new(0, 1),
            Rat::new(1, 2),
            Rat::new(0, 1),
            Rat::new(1, 4),
        ]);
        let absolute = Value::Ko([
            Rat::new(13, 2),
            Rat::new(3, 2),
            Rat::new(-3, 4),
            Rat::new(-9, 4),
        ]);
        assert_eq!(history.rebase(relative, resources, true), absolute);
        assert_eq!(history.rebase(absolute, resources, false), relative);
    }

    #[test]
    fn board_proof_checks_the_rank_and_ko_phase_of_prior_configurations() {
        let grid = Grid::new(3, 1, 0b111).unwrap();
        let mut search = Search::new(grid, 10, true, true);
        let config = Config {
            board: Board([0b001, 0b010]),
            turn: Side::Attack,
            ban: 0,
            goals: 0b010,
        };
        let prior = Config {
            turn: Side::Defense,
            ..config
        };
        let p = Position {
            config,
            node: None,
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        };
        let proof = BoardProof {
            winner: Side::Attack,
            distance: 2,
        };
        let prior_proof = BoardProof {
            distance: 1,
            ..proof
        };
        search.board_graph.nodes.push(ProvenBoard {
            config: prior,
            winner: None,
            first_edge: 0,
            proofs: [None, Some(prior_proof)],
        });
        let mut epoch = Epoch::default();
        let prior_on = Position {
            config: prior,
            node: Some(0),
            ..p
        };
        assert!(epoch.accepts(proof));
        let previous = epoch.push(prior_on, search.proof(prior_on));
        assert!(!epoch.accepts(proof));
        assert!(epoch.accepts(BoardProof {
            winner: Side::Defense,
            ..proof
        }));
        assert!(epoch.accepts(prior_proof));
        epoch.pop(prior_on, previous);
        assert!(epoch.accepts(proof));
        assert!(epoch.earlier(prior_on).is_none());

        let prior_off = Position {
            resources: Resources {
                ko: false,
                ..p.resources
            },
            ..prior_on
        };
        let mut after_retirement = Epoch::default();
        after_retirement.push(prior_off, search.proof(prior_off));
        assert!(after_retirement.accepts(proof));
    }
}
