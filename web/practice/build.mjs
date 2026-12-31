// Build the static site, refresh offline replies, or package a generator run.
import assert from 'node:assert/strict';
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { practiceOrder } from './plan.mjs';
import { catalog, checkOpenings, compileReplies, replayCollection, reviewRun } from './collection.mjs';

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8');
const json = data => JSON.stringify(data).replaceAll('<', '\\u003c');
const escape = text => text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;');

const [arg, target, output] = process.argv.slice(2);
const site = arg === '--site';

// Share the board, controls and dialogs across the solver and practice builds.
const playControls = read('../browser/play-controls.html');
function boardPage(template, about = '') {
  for (const name of ['board-frame', 'reader', 'mobile-panel', 'share-dialog']) {
    const marker = '<!-- ' + name + ' -->';
    assert(template.includes(marker), 'Missing ' + name);
    const fragment = name === 'share-dialog' && !site ? '' : read('../browser/' + name + '.html').trimEnd();
    template = template.replace(marker, () => fragment);
  }
  const controls = /<!-- play-controls -->(?:([\s\S]*?)<!-- \/play-controls -->)?/;
  assert(controls.test(template), 'Missing play controls');
  template = template.replace(controls, (_, tools = '') => playControls.trimEnd()
    .replace(/ *<!-- practice-tools -->\n/, () => tools ? tools.trimEnd() + '\n' : ''));

  const help = /<!-- HELP -->([\s\S]*?)<!-- \/HELP -->/;
  assert(help.test(template), 'Missing help content');
  return template.replace(help, (_, controls) => helpDialog
    .replace('<!-- CONTROLS -->', () => controls.trim())
    .replace(/ *<!-- ABOUT -->\n/, () => about ? '      ' + about + '\n' : ''));
}

function page(collection, positions, retired = []) {
  // Keep the ordering data offline.
  const ordered = practiceOrder(positions).map(({plan, ...puzzle}) =>
    ({...puzzle, plan: {spec_version: wasm.spec_version(), value: plan.value, book: plan.book}}));
  let html = boardPage(read('practice.html'));
  if (positions.length) {
    html = html.replace(/<dt class="target-key"[\s\S]*?<\/dd>/, read('rules.html').trim());
  }
  return html
    .replace('/* SITE */',String(site))
    .replace('/* SPEC */',json(wasm.spec_version()))
    .replace('/* RETIRED */',()=>json(retired))
    .replaceAll('TITLE_JA',()=>escape(collection.title.ja))
    .replaceAll('TITLE_EN',()=>escape(collection.title.en))
    .replace('/* PLAY */', () => read('play.js'))
    .replace('/* WIDTH */',String(collection.width))
    .replace('/* HEIGHT */',String(collection.height ?? collection.width))
    .replace('/* SETUPS */',()=>json(ordered));
}

function buildSite(wasm, root) {
  const header = read('../browser/site-header.html').trimEnd();
  const withHeader = (template, home) => template.replace('<!-- SITE HEADER -->', () => header.replace('HOME_URL', home));
  writeFileSync(join(root,'index.html'),withHeader(read('../browser/index.html'), './'));
  mkdirSync(join(root,'solver'), {recursive:true});
  writeFileSync(join(root,'solver/index.html'), boardPage(versioned('../browser/solver/index.html'),
    '<a href="./help.html" data-en="About the solver">ソルバについて</a>'));
  const out = join(root,'practice');
  const cards = [];
  mkdirSync(out,{recursive:true});
  mkdirSync(join(runtime,'practice'),{recursive:true});
  copyFileSync(new URL('practice.css',import.meta.url),join(out,'practice.css'));
  for (const name of ['worker.js','analysis.js']) copyFileSync(new URL(name,import.meta.url),join(runtime,'practice',name));
  for (const name of ['practice-reply.js','practice-evaluation.js']) {
    copyFileSync(new URL('../browser/'+name,import.meta.url),join(runtime,name));
  }
  mkdirSync(join(out,'play'),{recursive:true});
  writeFileSync(join(out,'play/index.html'),page({
    title:{ja:'練習', en:'Practice'}, width:0,
  }, []));
  for (const collection of catalog()) {
    const {id,title} = collection;
    assert.notEqual(id, 'play');
    const puzzles = replayCollection(wasm, collection);
    mkdirSync(join(out,id),{recursive:true});
    const archive = new URL('../../collections/'+id+'/retired.json', import.meta.url);
    const retired = existsSync(archive) ? JSON.parse(readFileSync(archive, 'utf8')) : [];
    const ids = new Set(puzzles.map(p => p.id));
    for (const {id, sgf} of retired) {
      assert(!ids.has(id), id);
      ids.add(id);
      wasm.preview_sgf(sgf, undefined, false);
    }
    writeFileSync(join(out,id,'index.html'),page(collection,puzzles,retired));
    cards.push(`<a class="collection" href="./${id}/"><strong data-en="${escape(title.en)}">${escape(title.ja)}</strong><span data-en="${puzzles.length} problems">${puzzles.length}問</span></a>`);
    console.log(`Replayed ${puzzles.length} ${id} reply tables in Wasm`);
  }
  writeFileSync(join(out,'index.html'),withHeader(read('index.html'), './../').replace('<!-- COLLECTIONS -->',()=>cards.join('\n')));
}

// Single-file review embeds the worker, Wasm, styles and notices for file://.
function buildReview(binary, {collection, positions}, target) {
  const worker = [
    read('../dist-static/v3/wasm/tsumego_wasm.js').split('async function __wbg_init(')[0],
    read('../browser/initial-values.js'),read('../browser/practice-reply.js'),
    read('../browser/move-evaluation.js'),read('analysis.js'),read('../browser/practice-evaluation.js'),read('worker.js'),
  ].join('\n').replace(/^import .* from .*;$/gm,'').replace(/^export /gm,'')
    .replace('init({memory})',()=>`initSync({module:Uint8Array.from(atob('${binary.toString('base64')}'),c=>c.charCodeAt(0)),memory})`);
  const notices = read('../dist-static/third-party-licenses.html').split('<main')[1].split('</main>')[0];
  const html = page(collection, positions)
    .replace(/<link rel="stylesheet".*$/gm,'')
    .replace('</head>',()=>`<style>${read('../browser/style.css')}\n${read('practice.css')}</style></head>`)
    .replace('<a href="./../../">golver</a>', 'golver')
    .replace('id="mobile-home" href="./../../"', 'id="mobile-home" hidden')
    .replace('<script type="module">',()=>`<template id="license-notices"><pre>${escape(read('../../LICENSE'))}</pre>${notices.slice(notices.indexOf('>')+1)}</template><script>`)
    .replace("import { t } from '../../v3/i18n.js';",()=>read('../browser/i18n.js').replace(/^export /gm,'')
      .replace("navigator.language.startsWith('ja') ? 'ja' : 'en'", "'ja'")
      .replace("history.replaceState(null, '', url);", "if (location.protocol.startsWith('http')) window.history.replaceState(null, '', url);"))
    .replace("import '../../v3/icons.js';", () => read('../browser/icons.js'))
    .replace("import { boardCoordinate } from '../../v3/setup.js';", () => read('../browser/setup.js').replace(/^export /gm,''))
    .replace(/^import .* from '..\/..\/v3\/analysis-ui.js';$/m, () => [read('../browser/ko-display.js'), read('../browser/analysis-ui.js')].join('\n')
      .replace(/^import .*;$/gm,'').replace(/^export /gm,''))
    .replace("import { analysisLine } from '../../v3/practice/analysis.js';", () => read('analysis.js').replace(/^export /gm,''))
    .replace("import { bindMobileLayout } from '../../v3/mobile.js';", () => read('../browser/mobile.js').replace(/^export /gm,''))
    .replace("new Worker('../../v3/practice/worker.js', {type:'module'})", "new Worker(workerUrl)")
    .replace('const puzzles =',()=>`const workerUrl = URL.createObjectURL(new Blob([${json(worker)}],{type:'text/javascript'}));\nconst puzzles =`);
  writeFileSync(target,html);
}

const check = arg === '--check-openings' || arg === '--check-replies';
if ((!target && !check) || (arg === '--offline' && !output)) {
  throw new Error('Usage: build.mjs --check-openings [COLLECTION] | --check-replies [COLLECTION] | --site STATIC_DIR | --plans COLLECTION | --offline COLLECTION OUTPUT.html | CORNER_RUN OUTPUT.html');
}
const root = resolve(site ? target : 'web/dist-static');
const runtime = join(root, 'v3');
const wasm = await import(pathToFileURL(join(runtime, 'wasm/tsumego_wasm.js')));
const binary = readFileSync(join(runtime, 'wasm/tsumego_wasm_bg.wasm'));
const memory = check ? new WebAssembly.Memory({initial: 544, maximum: 4096}) : undefined;
await wasm.default({module_or_path: binary, memory});

// Use the actual Wasm build for both the hosted UI and offline review.
const golverVersion = escape(wasm.golver_version());
const specVersion = escape(wasm.spec_version());
const versioned = file => read(file)
  .replaceAll('{{GOLVER_VERSION}}', golverVersion)
  .replaceAll('{{SPEC_VERSION}}', specVersion);
const helpDialog = versioned('../browser/help-dialog.html');

if (site) {
  writeFileSync(join(root, 'help.html'), versioned('../browser/help.html'));
  buildSite(wasm, root);
} else if (check) {
  wasm.set_memory_stop(Math.floor(4096 * 0.85));
  const selected = catalog().filter(c => !target || c.id === target);
  assert(selected.length, 'Unknown collection '+target);
  for (const collection of selected) {
    if (arg === '--check-replies') {
      const positions = replayCollection(wasm, collection, true);
      console.log('Verified all stored choices for', positions.length, collection.id, 'problems');
    } else {
      console.log('Checked', checkOpenings(wasm, collection), collection.id, 'openings');
    }
  }
} else if (arg === '--plans' || arg === '--offline') {
  const collection = catalog().find(c => c.id === target);
  assert(collection, 'Unknown collection '+target);
  if (arg === '--plans') {
    console.log('Planned', compileReplies(wasm, collection), target, 'problems');
  } else {
    const positions = replayCollection(wasm, collection);
    buildReview(binary, {collection, positions}, output);
    console.log('Packaged', positions.length, target, 'problems');
  }
} else {
  buildReview(binary, reviewRun(wasm, arg), target);
}
