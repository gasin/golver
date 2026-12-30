import { compareValues, orderedInitialValues } from './initial-values.js';
import { boardIndex } from './setup.js';

export async function calculateInitialValues(input, request, timeLimit, onProgress) {
  const deadline = performance.now() + timeLimit;
  const timeLeft = () => deadline - performance.now();
  const known = new Map();
  function record(entry) {
    const [point, {result, ko}] = entry;
    const value = { result, ko };
    if (known.has(point)) return;
    known.set(point, value);
    onProgress?.([point, value]);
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
  const defender = setup.board[boardIndex(setup.targets[0], setup.size)].color;
  const defending = position.turn === defender;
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
    if (!child) {
      // As in Rust, an outright win settles the value even if the table is incomplete.
      const win = defending ? 'Alive' : 'Dead';
      const proved = [...known.values()].some(value => value.result === win);
      return {
        ...shared,
        ...(proved ? {result: win, ko: null} : {}),
        initial_progress: [...known],
        search_work: searchWork,
      };
    }
    record([movement, child]);
  }

  const legal = position.legal_moves.map(point => point ?? 'pass');
  const initial = orderedInitialValues(legal.map(point => [point, known.get(point)]), defending);
  const best = known.get(initial[0][0]);
  return {
    ...position,
    result: best.result,
    ko: best.ko,
    initial,
    search_work: { ...searchWork, memory_limited: false },
  };
}
