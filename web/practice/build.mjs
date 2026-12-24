// Build the static site, refresh offline replies, or package a generator run.
import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { practiceOrder } from './plan.mjs';
import { catalog, compileReplies, replayCollection, reviewRun } from './collection.mjs';

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8');
const json = data => JSON.stringify(data).replaceAll('<', '\\u003c');
const escape = text => text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;');

function page(collection, positions) {
  // Keep the ordering data offline.
  const ordered = practiceOrder(positions).map(({plan, ...puzzle}) =>
    ({...puzzle, plan: {value: plan.value, book: plan.book}}));
  return read('practice.html').replace('<!-- RULES -->', () => read('rules.html'))
    .replaceAll('TITLE_JA',()=>escape(collection.title.ja))
    .replaceAll('TITLE_EN',()=>escape(collection.title.en))
    .replace('/* PLAY */', () => read('play.js'))
    .replace('/* WIDTH */',String(collection.width))
    .replace('/* HEIGHT */',String(collection.height ?? collection.width))
    .replace('/* SETUPS */',()=>json(ordered));
}

function buildSite(wasm, root) {
  const out = join(root,'practice');
  const cards = [];
  mkdirSync(out,{recursive:true});
  for (const name of ['worker.js','practice.css']) copyFileSync(new URL(name,import.meta.url),join(out,name));
  copyFileSync(new URL('../browser/practice-reply.js',import.meta.url),join(root,'practice-reply.js'));
  for (const collection of catalog()) {
    const {id,title} = collection;
    const puzzles = replayCollection(wasm, collection);
    mkdirSync(join(out,id),{recursive:true});
    writeFileSync(join(out,id,'index.html'),page(collection,puzzles));
    cards.push(`<a class="collection" href="./${id}/"><strong data-en="${escape(title.en)}">${escape(title.ja)}</strong><span data-en="${puzzles.length} problems">${puzzles.length}問</span></a>`);
    console.log(`Replayed ${puzzles.length} ${id} reply tables in Wasm`);
  }
  writeFileSync(join(out,'index.html'),read('index.html').replace('<!-- COLLECTIONS -->',()=>cards.join('\n')));
}

// Single-file review embeds the worker, Wasm, styles and notices for file://.
function buildReview(wasm, binary, dir, target) {
  const {collection, positions} = reviewRun(wasm, dir);
  const worker = [
    read('../dist-static/wasm/tsumego_wasm.js').split('async function __wbg_init(')[0],
    read('../browser/initial-values.js'),read('../browser/practice-reply.js'),read('worker.js'),
  ].join('\n').replace(/^import .* from .*;$/gm,'').replace(/^export /gm,'')
    .replace('init({memory})',()=>`initSync({module:Uint8Array.from(atob('${binary.toString('base64')}'),c=>c.charCodeAt(0)),memory})`);
  const notices = read('../dist-static/third-party-licenses.html').split('<main')[1].split('</main>')[0];
  const html = page(collection, positions)
    .replace(/<link rel="stylesheet".*$/gm,'')
    .replace('</head>',()=>`<style>${read('../browser/style.css')}\n${read('practice.css')}</style></head>`)
    .replace(/<nav class="service-switch"[^>]*>[\s\S]*?<\/nav>/,'')
    .replace('<script type="module">',()=>`<template id="license-notices"><pre>${escape(read('../../LICENSE'))}</pre>${notices.slice(notices.indexOf('>')+1)}</template><script>`)
    .replace("import { t } from '../../i18n.js';",()=>read('../browser/i18n.js').replace(/^export /gm,'')
      .replace("navigator.language.startsWith('ja') ? 'ja' : 'en'", "'ja'")
      .replace("history.replaceState(null, '', url);", "if (location.protocol.startsWith('http')) window.history.replaceState(null, '', url);"))
    .replace("new Worker('../worker.js', {type:'module'})", "new Worker(workerUrl)")
    .replace('const puzzles =',()=>`const workerUrl = URL.createObjectURL(new Blob([${json(worker)}],{type:'text/javascript'}));\nconst puzzles =`);
  writeFileSync(target,html);
}

const [arg, target] = process.argv.slice(2);
if (!target) throw new Error('Usage: build.mjs --site STATIC_DIR | --plans COLLECTION | CORNER_RUN OUTPUT.html');
const root = resolve(arg === '--site' ? target : 'web/dist-static');
const wasm = await import(pathToFileURL(join(root, 'wasm/tsumego_wasm.js')));
const binary = readFileSync(join(root, 'wasm/tsumego_wasm_bg.wasm'));
await wasm.default({module_or_path: binary});

if (arg === '--site') {
  buildSite(wasm, root);
} else if (arg === '--plans') {
  const collection = catalog().find(c => c.id === target);
  assert(collection, 'Unknown collection '+target);
  console.log('Planned', compileReplies(wasm, collection), target, 'problems');
} else {
  buildReview(wasm, binary, arg, target);
}
