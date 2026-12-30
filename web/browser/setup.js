export const columnNames = 'ABCDEFGHJKLMNOPQRST';

export function boardCoordinate(point, size) {
  const column = columnNames[point.charCodeAt(0) - 97];
  const row = size - (point.charCodeAt(1) - 97);
  return `${column}${row}`;
}

export function sgfPoint(index, size) {
  return String.fromCharCode(97 + index % size, 97 + Math.floor(index / size));
}

export function boardIndex(point, size) {
  return (point.charCodeAt(1) - 97) * size + point.charCodeAt(0) - 97;
}

export function connectedPoints(board, size, start) {
  const color = board[start]?.color;
  const connected = new Set([start]);
  const pending = [start];
  while (pending.length) {
    const index = pending.pop();
    const x = index % size;
    const neighbors = [
      x > 0 ? index - 1 : -1,
      x + 1 < size ? index + 1 : -1,
      index - size,
      index + size,
    ];
    for (const neighbor of neighbors) {
      if (neighbor < 0 || neighbor >= board.length || connected.has(neighbor)
        || board[neighbor]?.color !== color) continue;
      connected.add(neighbor);
      pending.push(neighbor);
    }
  }
  return Array.from(connected, index => sgfPoint(index, size));
}

// Only normalize starting diagrams. Two targets that join during play
// keep both markers until captured, since the marker set affects revisits.
export function distinctTargets(board, size, marks) {
  const covered = new Set();
  const targets = [];
  let color;
  for (const mark of marks) {
    if (covered.has(mark)) continue;
    const index = boardIndex(mark, size);
    const stone = board[index];
    if (!stone || (color && stone.color !== color)) return [];
    color = stone.color;
    targets.push(mark);
    for (const point of connectedPoints(board, size, index)) covered.add(point);
  }
  return targets;
}

export function toggleTarget({ board, size, targets }, index) {
  const point = sgfPoint(index, size);
  if (targets.includes(point)) return targets.filter(mark => mark !== point);
  if (targets.length && board[boardIndex(targets[0], size)].color !== board[index].color) return null;
  const chain = connectedPoints(board, size, index);
  const next = targets.slice();
  const previous = targets.findIndex(mark => chain.includes(mark));
  if (previous < 0) next.push(point);
  else next[previous] = point;
  return next;
}

// The search uses move-point indices when choosing between equal lines.
export function editorSetup({ size, board, turn, targets, move_points }, points = move_points) {
  return {
    size, turn, targets,
    board: board.map(stone => stone && { color: stone.color, fixed: false }),
    move_points: points === null ? null : [...points].sort(),
  };
}
