import { t } from './i18n.js';
import { bindNotice } from './analysis-ui.js';
import { maxFileBytes, problemUrl, readDiagram, withLine } from './problem.js';

const el = id => document.getElementById(id);

export function bindTransfer({ createBlank, openDiagram, defaultProblemName, hasUnsavedChanges, snapshot, run, announce }) {
  const create = el('new-dialog');
  const sgf = el('sgf-dialog');
  const nameDialog = el('name-dialog');
  const title = el('problem-title');
  const discard = el('discard-dialog');
  const text = el('sgf-input');
  const file = el('sgf-file');
  const sgfNotice = bindNotice(el('sgf-error'));
  let name = '';
  let revision = 0;

  function resetInput() {
    revision++;
    name = file.value = text.value = '';
    sgfNotice('');
    el('import-sgf').disabled = false;
  }
  async function loadFile(source) {
    if (!source) return;
    resetInput();
    if (source.size > maxFileBytes) {
      sgfNotice(t('1 MiB 以下の SGF ファイルを選択してください。', 'Choose an SGF file up to 1 MiB.'), true);
      return;
    }
    const request = revision;
    el('import-sgf').disabled = true;
    try {
      const data = await source.text();
      if (request !== revision) return;
      name = source.name.replace(/\.sgf$/i, '').slice(0,80);
      text.value = data;
    } catch {
      if (request === revision) sgfNotice(t('SGF ファイルを読み込めませんでした。', 'Could not read this SGF file.'), true);
    } finally {
      if (request === revision) el('import-sgf').disabled = false;
    }
  }
  file.onchange = () => loadFile(file.files[0]);
  text.oninput = () => {
    revision++;
    name = '';
    el('import-sgf').disabled = false;
    sgfNotice('');
  };
  function chooseName(action, suggestion = '') {
    const initial = suggestion.trim() || defaultProblemName();
    title.value = title.placeholder = initial;
    el('name-form').onsubmit = event => {
      event.preventDefault();
      nameDialog.close();
      const chosen = title.value.trim() || initial;
      replaceProblem(() => action(chosen));
    };
    nameDialog.showModal();
    title.select();
  }
  el('cancel-name').onclick = () => nameDialog.close();

  // Choosing a source or parsing an invalid file must not discard edits.
  function replaceProblem(action) {
    if (!hasUnsavedChanges()) return run(action);
    discard.returnValue = '';
    discard.onclose = () => {
      discard.onclose = null;
      if (discard.returnValue === 'discard') run(action);
    };
    discard.showModal();
  }
  el('new-problem').onclick = () => create.showModal();
  el('blank-problem').onclick = () => {
    create.close();
    chooseName(createBlank);
  };
  el('open-sgf').onclick = () => {
    create.close();
    resetInput();
    sgf.showModal();
  };
  for (const event of ['dragover','drop']) {
    document.addEventListener(event, e => {
      if (!e.dataTransfer.types.includes('Files')) return;
      e.preventDefault();
      if (event !== 'drop' || el('new-problem').disabled || document.querySelector('dialog[open]:not(#sgf-dialog, #new-dialog)')) return;
      if (create.open) create.close();
      if (!sgf.open) sgf.showModal();
      loadFile(e.dataTransfer.files[0]);
    });
  }
  document.addEventListener('golver-language', () => sgfNotice(''));
  el('import-sgf').onclick = () => {
    let setup;
    try { setup = readDiagram(text.value); }
    catch (error) {
      if (error instanceof RangeError) {
        sgfNotice(t('SGF は 1 MiB 以下にしてください。', 'Use an SGF up to 1 MiB.'), true);
        return;
      }
      sgfNotice(t('先頭に石の配置（AB・AW）がある1〜19路の問題図を指定してください。',
        'Use a 1–19 line board with setup stones (AB or AW) in the first node.'), true);
      return;
    }
    sgf.close();
    chooseName(title => openDiagram(setup, title), name);
  };

  const updateShare = bindShare({ snapshot, run, announce });
  return ({busy, editing, target, area, moves}) => {
    el('new-problem').disabled = busy;
    el('share').hidden = editing;
    updateShare(busy || editing || !target || !area, moves);
  };
}

export function bindShare({ snapshot, run, announce, directLink = () => false }) {
  const share = el('share-dialog');
  const line = el('include-line');
  function shareProblem(action) {
    share.close();
    return run(action, () => t('共有できませんでした。', 'Could not share this problem.'));
  }
  async function copy(value) {
    try {
      await navigator.clipboard.writeText(value);
      announce(t('コピーしました。','Copied.'));
    } catch {
      window.prompt(t('コピーしてください。','Copy this text.'), value);
    }
  }
  function exportProblem(download) {
    return shareProblem(async () => {
      const {sgf,turn,moves} = await snapshot();
      const content = line.checked ? withLine(sgf,turn,moves) : sgf;
      if (!download) return copy(content);
      const a = document.createElement('a');
      a.download = 'golver.sgf';
      a.href = URL.createObjectURL(new Blob([content], { type:'application/x-go-sgf' }));
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    });
  }
  el('download-sgf').onclick = () => exportProblem(true);
  el('copy-sgf').onclick = () => exportProblem(false);
  function copyLink() {
    return shareProblem(async () => copy(await problemUrl(location.href, await snapshot(true))));
  }
  el('copy-link').onclick = copyLink;
  el('share').onclick = () => {
    if (directLink()) return copyLink();
    line.checked = false;
    share.showModal();
  };
  return (disabled, moves) => {
    el('line-option').hidden = !moves;
    el('share').disabled = disabled;
  };
}
