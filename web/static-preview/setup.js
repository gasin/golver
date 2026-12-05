export const columnNames = 'ABCDEFGHJKLMNOPQRST';

export function boardCoordinate(point, size) {
  const column = columnNames[point.charCodeAt(0) - 97];
  const row = size - (point.charCodeAt(1) - 97);
  return `${column}${row}`;
}

// The search uses move-point indices when choosing between equal lines.
export function editorSetup({ size, board, turn, targets, move_points }, points = move_points) {
  return {
    size, turn, targets,
    board: board.map(stone => stone && { color: stone.color, fixed: false }),
    move_points: points === null ? null : [...points].sort(),
  };
}

export function setupSgf({ size, board, turn, targets, move_points }) {
  const black = [];
  const white = [];
  for (const [index, stone] of board.entries()) {
    if (!stone) continue;
    const point = String.fromCharCode(97 + index % size, 97 + Math.floor(index / size));
    (stone.color === 'B' ? black : white).push(point);
  }

  const property = (name, values) => values.length ? name + values.map(value => `[${value}]`).join('') : '';
  const moves = move_points === null ? '' : property('XQ', move_points.length ? move_points : ['']);
  return `(;SZ[${size}]PL[${turn}]` +
    property('AB', black) + property('AW', white) + property('TR', targets) +
    moves + ')';
}
