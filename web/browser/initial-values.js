export function compareValues(left, right) {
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

export function initialValueText(value) {
  return value.result === 'Ko' ? `Ko(${value.ko.join(',')})` : value.result;
}

export function orderedInitialValues(entries, defending) {
  return [...entries]
    .sort(([, a], [, b]) => defending ? compareValues(b, a) : compareValues(a, b))
    .map(([point, value]) => [point, initialValueText(value)]);
}

export async function calculateInitialValues(input, request, timeLimit, onProgress) {
  const deadline = performance.now() + timeLimit;
  const timeLeft = () => deadline - performance.now();
  const known = new Map();
  function record(entry) {
    const [point, value] = entry;
    if (known.has(point)) return;
    known.set(point, value);
    onProgress?.(entry);
  }
  const shared = await request(input, timeLeft(), record);
  if (shared.initial) return shared;
  for (const entry of shared.initial_progress ?? []) record(entry);
  shared.initial_progress = [...known];
  if (!shared.search_work?.memory_limited || timeLeft() <= 0) return shared;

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

  for (const point of position.legal_moves) {
    const movement = point ?? 'pass';
    if (known.has(movement)) continue;
    const child = await readValue([...prefix, point], true);
    if (!child) return { ...shared, initial_progress: [...known], search_work: searchWork };
    record([movement, child]);
  }

  const legal = position.legal_moves.map(point => point ?? 'pass');
  const initial = orderedInitialValues(legal.map(point => [point, known.get(point)]), position.turn === defender);
  const best = known.get(initial[0][0]);
  return {
    ...position,
    result: best.result,
    ko: best.ko,
    initial,
    search_work: { ...searchWork, memory_limited: false },
  };
}
