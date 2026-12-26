// Keep a single set of controls (including native selects, listeners and
// disabled states) when switching between desktop and the compact layout.
export function bindMobileLayout({ picker, menu, placements = [] }) {
  const compact = matchMedia('(max-width: 47.99rem)');
  const byId = id => document.getElementById(id);
  const more = byId('more');
  const sheet = byId('more-menu');
  const slot = byId('mobile-picker');
  const entries = [];
  function place(id, parent) {
    const control = byId(id);
    const anchor = document.createComment(id);
    control.before(anchor);
    entries.push({ control, anchor, parent });
  }
  if (picker) place(picker, slot);
  else byId('mobile-title').removeAttribute('aria-hidden');
  for (const id of menu) place(id, sheet);
  for (const [id, parent] of placements) place(id, byId(parent));

  function layout() {
    sheet.close();
    for (const { control, anchor, parent } of entries) {
      if (compact.matches) parent.append(control);
      else anchor.after(control);
    }
  }
  layout();
  compact.addEventListener('change', layout);
  more.onclick = () => {
    const title = byId('mobile-title');
    const fullTitle = byId('menu-title');
    fullTitle.hidden = title.scrollHeight <= title.clientHeight && title.scrollWidth <= title.clientWidth;
    fullTitle.textContent = fullTitle.hidden ? '' : title.textContent;
    sheet.showModal();
  };
  byId('show-help').onclick = () => {
    const dialog = byId('help-dialog');
    dialog.showModal();
    dialog.querySelector('.help-body').scrollTop = 0;
  };
  // Close first so any dialog opened by the action takes focus.
  sheet.addEventListener('click', event => {
    if (event.target.closest('button, a')) sheet.close();
    else if (event.target === sheet) {
      const { left, right, top, bottom } = sheet.getBoundingClientRect();
      if (event.clientX < left || event.clientX > right || event.clientY < top || event.clientY > bottom) sheet.close();
    }
  }, true);
}
