function compareValues(left, right) {
  const order = { Dead: 0, Ko: 1, Alive: 2 };
  const difference = order[left.result] - order[right.result];
  if (difference || left.result !== 'Ko') return difference;

  for (let index = 0; index < left.ko.length; index++) {
    const [a, b = '1'] = left.ko[index].split('/');
    const [c, d = '1'] = right.ko[index].split('/');
    const delta = BigInt(a) * BigInt(d) - BigInt(c) * BigInt(b);
    if (delta !== 0n) return delta > 0n ? 1 : -1;
  }
  return 0;
}

export async function calculateInitialValues(input, request, timeLimit) {
  const deadline = performance.now() + timeLimit;
  const timeLeft = () => deadline - performance.now();
  const shared = await request(input, timeLeft());
  if (shared.initial || !shared.search_work?.memory_limited || timeLeft() <= 0) return shared;

  const prefix = input.moves ?? [];
  const read = (moves, calculate) => request({
    setup: input.setup,
    moves,
    calculate,
    solveMode: 'value',
  }, timeLeft());
  const position = await read(prefix, false);
  if (!position.legal_moves?.length) return shared;

  const setup = JSON.parse(input.setup);
  const target = setup.targets[0];
  const targetIndex = (target.charCodeAt(1) - 97) * setup.size + target.charCodeAt(0) - 97;
  const defender = setup.board[targetIndex].color;
  const searchWork = { ...shared.search_work };

  async function readValue(moves, maySplit) {
    if (timeLeft() <= 0) return null;
    const result = await read(moves, true);
    for (const counter of ['evaluations', 'rule_states', 'attack_states', 'board_states', 'generated_moves', 'board_layouts']) {
      const work = result.search_work?.[counter];
      if (work !== undefined) searchWork[counter] = (searchWork[counter] ?? 0) + work;
    }
    if (['Dead', 'Alive', 'Ko'].includes(result.result)) return result;
    if (!maySplit || !result.search_work?.memory_limited || timeLeft() <= 0) return null;

    // A first move that cannot fit can still be evaluated one reply at a time.
    const branch = await read(moves, false);
    const maximize = branch.turn === defender;
    const winning = maximize ? 'Alive' : 'Dead';
    let best = null;
    let incomplete = false;
    for (const reply of branch.legal_moves ?? []) {
      const child = await readValue([...moves, reply], false);
      if (!child) {
        incomplete = true;
      } else if (child.result === winning) {
        return child;
      } else if (!best || (maximize ? compareValues(child, best) > 0 : compareValues(child, best) < 0)) {
        best = child;
      }
      if (timeLeft() <= 0) return null;
    }
    return incomplete ? null : best;
  }

  const known = new Map(shared.initial_progress ?? []);
  const outcomes = [];
  for (const point of position.legal_moves) {
    const movement = point ?? 'pass';
    const child = known.get(movement) ?? await readValue([...prefix, point], true);
    if (!child) return { ...shared, search_work: searchWork };
    outcomes.push([movement, child]);
  }

  outcomes.sort(([, a], [, b]) => position.turn === defender ? compareValues(b, a) : compareValues(a, b));
  const best = outcomes[0][1];
  return {
    ...position,
    result: best.result,
    ko: best.ko,
    initial: outcomes.map(([point, child]) => [
      point, child.result === 'Ko' ? `Ko(${child.ko.join(',')})` : child.result,
    ]),
    search_work: { ...searchWork, memory_limited: false },
  };
}
