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
