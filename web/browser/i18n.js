const key = 'golver.language';
const requested = new URLSearchParams(location.search).get('lang');
let saved;
try { saved = localStorage.getItem(key); } catch {}
const valid = value => value === 'en' || value === 'ja';
export let language = valid(requested) ? requested : valid(saved) ? saved :
  navigator.language.startsWith('ja') ? 'ja' : 'en';
export const t = (ja, en) => language === 'ja' ? ja : en;

// Bind only static labels and links. The board and user-entered problem names stay intact.
const labels = [];
for (const element of document.querySelectorAll('[data-en], [data-en-label], [data-en-title], [data-en-placeholder], [data-en-href]')) {
  for (const [attr, property] of [['en', 'textContent'], ['enLabel', 'ariaLabel'],
    ['enTitle', 'title'], ['enPlaceholder', 'placeholder'], ['enHref', 'href']]) {
    const en = element.dataset[attr];
    if (en === undefined) continue;
    const ja = element[property];
    labels.push(() => { element[property] = t(ja, en); });
  }
}

// Setting link.href turns relative paths into absolute URLs. Collect them once.
const localLinks = document.querySelectorAll('a[href^="./"]');
const toggle = document.querySelector('#language');
function apply() {
  document.documentElement.lang = language;
  for (const update of labels) update();
  for (const block of document.querySelectorAll('[data-language]')) {
    block.hidden = block.dataset.language !== language;
  }
  for (const link of localLinks) {
    const url = new URL(link.href);
    url.searchParams.set('lang', language);
    link.href = url;
  }
  if (toggle) {
    toggle.textContent = t('English', '日本語');
    toggle.lang = t('en', 'ja');
  }
}
toggle?.addEventListener('click', () => {
  language = t('en', 'ja');
  try { localStorage.setItem(key, language); } catch {}
  const url = new URL(location.href);
  url.searchParams.set('lang', language);
  history.replaceState(null, '', url);
  apply();
  document.dispatchEvent(new Event('golver-language'));
});
apply();

const titles = {
  seki: 'Seki', ko: 'Direct ko', 'two-stage': 'Two-stage ko',
  approach: 'One-step approach ko', 'approach-two-stage': 'Two-stage approach ko',
  mannen: 'Ten-thousand-year ko', 'mannen-2': 'Ten-thousand-year ko 2',
  'mannen-3': 'Ten-thousand-year ko with an outside liberty',
  bent: 'Bent four in the corner', chosei: 'Eternal life (chosei)',
  'mannen-beta': 'Complex ko',
};

export function exampleTitle(fixture) {
  if (!fixture) return '';
  const title = titles[fixture.spec_example] ?? fixture.title
    .replace(/^サンプル/, 'Sample ').replace(/^3×3の詰碁/, '3×3 tsumego ');
  return t(fixture.title, title);
}

const errors = {
  'メモリ上限に達しました。': 'Memory limit reached.',
  'ソルバを読み込めませんでした。もう一度お試しください。': 'Could not load the solver. Please try again.',
  '盤サイズが無効です': 'Invalid board size.',
  '対象の石を指定してください': 'Select a target stone.',
  '着手範囲を指定してください': 'Select the playing area.',
  'その交点には着手できません。': 'You cannot play there.',
  'すでに終端に達しています。': 'The position is already settled.',
  '着手点が盤の外にあります': 'The move is outside the board.',
  '実行モードが無効です': 'Invalid solver mode.',
};

export function solverError(message) {
  const detail = message.replace(/^Error: /, '');
  return t(message, errors[detail] ?? detail.replace('交点の指定が無効です', 'Invalid point'));
}
