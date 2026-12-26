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
  for (const [attr, property] of [['en', 'textContent'], ['enLabel', 'aria-label'],
    ['enTitle', 'title'], ['enPlaceholder', 'placeholder'], ['enHref', 'href']]) {
    const en = element.dataset[attr];
    if (en === undefined) continue;
    if (property === 'textContent') {
      const ja = element.textContent;
      labels.push(() => { element.textContent = t(ja, en); });
    } else {
      const ja = element.getAttribute(property);
      labels.push(() => element.setAttribute(property, t(ja, en)));
    }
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
    const label = toggle.querySelector('span') ?? toggle;
    label.textContent = t('English', '日本語');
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
