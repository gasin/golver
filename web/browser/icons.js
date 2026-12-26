// Use the same localized labels for controls, tooltips and the help panel.
const paths = {
  file: '<path d="M5 3h9l5 5v13H5zM14 3v5h5M9 12h6m-6 4h4"/>',
  help: '<circle cx="12" cy="12" r="9"/><path d="M9 9a3 3 0 1 1 4.5 2.6Q12 12.4 12 14m0 3h.01"/>',
  language: '<path d="M3 6h12M9 3v3m3 0q-1 7-9 11m2-8q2 4 6 6m1 6 5-12 5 12m-8-4h6"/>',
  share: '<path d="M12 15V3m-5 5 5-5 5 5M5 12H4v9h16v-9h-1"/>',
  erase: '<path d="m3 14 11-11 7 7-10 11H9l-6-6zM8 9l7 7m-4 5h10"/>',
  target: '<path d="m12 3 9 9-9 9-9-9z" fill="var(--target-mark)" stroke="white" stroke-width="3" paint-order="stroke"/>',
  area: '<rect x="3" y="3" width="18" height="18" rx="2" stroke-dasharray="3 3"/>',
  point: '<path d="M12 2v20M2 12h20"/><circle cx="12" cy="12" r="4" fill="currentColor"/>',
  save: '<path d="M4 3h13l4 4v13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM7 3v6h9V3M7 21v-8h10v8"/>',
  plus: '<path d="M12 4v16M4 12h16"/>',
  create: '<path d="M5 3h9l5 5v13H5zM14 3v5h5m-7 3v6m-3-3h6"/>',
  settings: '<path d="M3 7h3m6 0h9M3 17h9m6 0h3"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>',
  undo: '<path d="M9 4 3 10l6 6M3 10h11a7 7 0 0 1 7 7v2"/>',
  reset: '<path d="M3 4v6h6M3.6 10a8.5 8.5 0 1 1 1.2 6"/>',
  answer: '<path d="M2 12Q6 5 12 5t10 7q-4 7-10 7T2 12Z"/><circle cx="12" cy="12" r="3"/>',
  reply: '<path d="M6 16V8m0 7q0-6 6-6h8m-4-4 4 4-4 4"/><circle cx="6" cy="19" r="2.5"/><circle cx="6" cy="5" r="2.5"/>',
  auto: '<path d="M3 4v6h6M3.6 10a8.5 8.5 0 1 1 1.2 6M9 12l2 2 4-5"/>',
  cancel: '<path d="m6 6 12 12M18 6 6 18"/>',
  previous: '<path d="M20 12H4m7-7-7 7 7 7"/>',
  next: '<path d="M4 12h16m-7-7 7 7-7 7"/>',
  download: '<path d="M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5"/>',
  copy: '<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M4 16H3V3h13v1"/>',
};

function installIcons() {
  const key = document.querySelector('.icon-key');
  const updates = [];
  for (const control of document.querySelectorAll('[data-icon]')) {
    const name = control.dataset.icon;
    const label = control.querySelector('span');
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    svg.classList.add('icon');
    svg.innerHTML = paths[name];
    control.prepend(svg);
    let description;
    // The collection pager already includes Next. Offline collections cannot share.
    if (key && !control.closest('dialog') && !['language', 'help'].includes(name)
        && control.id !== 'again' && (name !== 'share' || document.getElementById('share-dialog'))) {
      const row = document.createElement('li');
      if (control.closest('.pager')) row.className = 'pager-key';
      description = document.createElement('span');
      row.append(svg.cloneNode(true), description);
      key.append(row);
    }
    updates.push(() => {
      control.title = label.textContent;
      if (description) description.textContent = label.textContent;
    });
  }
  const refresh = () => updates.forEach(update => update());
  document.addEventListener('golver-language', refresh);
  refresh();
}
installIcons();
