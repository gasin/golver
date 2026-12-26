import { t } from './i18n.js';

// Recompute from the displayed line so that undo and restored links agree.
export function showResources(events = []) {
  for (const kind of ['pass', 'ko']) {
    const lamp = document.getElementById(kind + '-lamp');
    const depleted = events.some(event => event.reason === kind + '_exhausted');
    lamp.classList.toggle('off', depleted);
    const label = lamp.textContent + (depleted ? t('のランプは消灯', ', light off') : t('のランプは点灯', ', light on'));
    if (lamp.getAttribute('aria-label') !== label) lamp.setAttribute('aria-label', label);
    lamp.title = label;
  }
}
