const titles = {
  seki: 'Seki', ko: 'Direct ko', 'two-stage': 'Two-stage ko',
  approach: 'One-step approach ko', 'approach-two-stage': 'Two-stage approach ko',
  mannen: 'Ten-thousand-year ko', 'mannen-2': 'Ten-thousand-year ko 2',
  'mannen-3': 'Ten-thousand-year ko with an outside liberty',
  bent: 'Bent four in the corner', chosei: 'Eternal life (chosei)',
  'mannen-beta': 'Complex ko',
};

export function exampleTitle(fixture, language) {
  if (!fixture) return '';
  const title = titles[fixture.spec_example] ?? fixture.title
    .replace(/^サンプル/, 'Sample ').replace(/^3×3の詰碁/, '3×3 tsumego ');
  return language === 'ja' ? fixture.title : title;
}

// Some Wasm diagnostics are already suitable for display in Japanese.
const moveErrors = {
  'ページを再読み込みしてください。': 'Reload the page to update the solver.',
  'メモリ上限に達しました。': 'Memory limit reached.',
  'ソルバを読み込めませんでした。もう一度お試しください。': 'Could not load the solver. Please try again.',
  '盤サイズが無効です': 'Invalid board size.',
  'その交点には着手できません。': 'You cannot play there.',
  'すでに終端に達しています。': 'The position is already settled.',
  '着手点が盤の外にあります': 'The move is outside the board.',
  '実行モードが無効です': 'Invalid solver mode.',
};

const validationErrors = {
  '対象の石を指定してください': ['対象石を指定してください。', 'Select a target stone.'],
  '着手範囲を指定してください': ['着手範囲を指定してください。', 'Select the playing area.'],
  'initial block has no liberties': [
    '呼吸点のない連があります。石の配置を確認してください。',
    'A group has no liberties. Check the stone placement.',
  ],
  'spec solver supports up to 128 intersections after trimming empty margins': [
    '石と着手範囲を囲む領域が、余白を含めて128交点を超えています。',
    'The area enclosing the stones and playing area exceeds 128 intersections including margins.',
  ],
  'spec requires at least one target': ['対象石を指定してください。', 'Select a target stone.'],
  'target is on an empty or invalid point': ['石のある交点を選んでください。', 'Select a point occupied by a stone.'],
  'targets must be stones of the same color': ['対象石は同じ色にしてください。', 'Target stones must be the same color.'],
  'target is repeated': ['対象石が重複しています。', 'A target stone is marked twice.'],
  'a target block has multiple representatives': ['対象石は一つの連につき1つだけ指定してください。', 'Mark only one target stone per group.'],
  'move point is outside the board': ['盤外の交点が着手範囲に含まれています。', 'The playing area extends beyond the board.'],
  'invalid stone placement': ['石の配置が無効です。', 'Invalid stone placement.'],
  'unsupported continuation settings': ['この設定では手順を再現できません。', 'Cannot replay moves with these settings.'],
  'rho search depth exceeded': ['万年判定の探索深度が上限に達しました。', 'The pass loop search reached its depth limit.'],
  'work limit reached': ['探索上限に達しました。', 'Search limit reached.'],
};

// Only known diagnostics can be displayed verbatim. Runtime exceptions may be
// in another language and can contain internal details or input data.
export function solverError(message, language) {
  const detail = String(message).replace(/^Error: /, '');
  if (Object.hasOwn(moveErrors, detail)) return language === 'ja' ? detail : moveErrors[detail];
  if (Object.hasOwn(validationErrors, detail)) return validationErrors[detail][language === 'ja' ? 0 : 1];
  if (detail.startsWith('交点の指定が無効です (')) {
    return language === 'ja' ? '交点の指定が無効です。' : 'Invalid point.';
  }
  return language === 'ja' ? '局面を処理できませんでした。' : 'Could not process this position.';
}
