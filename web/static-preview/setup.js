export const columnNames = 'ABCDEFGHJKLMNOPQRST';

export function boardCoordinate(point, size) {
  const column = columnNames[point.charCodeAt(0) - 97];
  const row = size - (point.charCodeAt(1) - 97);
  return `${column}${row}`;
}

// The search uses move-point indices when choosing between equal lines.
export function editorSetup({ size, board, turn, target, move_points }, points = move_points) {
  return { size, board, turn, target, move_points: points === null ? null : [...points].sort() };
}

// As in the solver, a play spends ko material when it restores the board
// from immediately before the opponent's previous move.
export function koThreatsForTrace(initialBoard, steps) {
  return steps.map((step, index) => {
    if (index === 0 || step.point === null) return false;
    const earlier = index === 1 ? initialBoard : steps[index - 2].board;
    return step.board.every((stone, point) =>
      stone?.color === earlier[point]?.color && stone?.fixed === earlier[point]?.fixed);
  });
}

export function setupSgf({ size, board, turn, target, move_points }) {
  const black = [];
  const white = [];
  const fixed = [];
  for (const [index, stone] of board.entries()) {
    if (!stone) continue;
    const point = String.fromCharCode(97 + index % size, 97 + Math.floor(index / size));
    (stone.color === 'B' ? black : white).push(point);
    if (stone.fixed) fixed.push(point);
  }

  const property = (name, values) => values.length ? name + values.map(value => `[${value}]`).join('') : '';
  const moves = move_points === null ? '' : property('XQ', move_points.length ? move_points : ['']);
  return `(;SZ[${size}]PL[${turn}]` +
    property('AB', black) + property('AW', white) + property('TR', target ? [target] : []) +
    property('MA', fixed) + moves + ')';
}
