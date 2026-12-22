// Publish initial diagrams only. Solve each root with the shipped Wasm before publication.
import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { bestMoves } from '../browser/practice-reply.js';
import { initialValueText } from '../browser/initial-values.js';

const read = file => readFileSync(new URL(file, import.meta.url), 'utf8');
const json = data => JSON.stringify(data).replaceAll('<', '\\u003c');
const escape = text => text.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;');
const [arg, target] = process.argv.slice(2);
const site = arg === '--site';
if (!target) throw new Error('Usage: build.mjs --site STATIC_DIR | build.mjs CORNER4_RUN OUTPUT.html');
const root = resolve(site ? target : 'web/dist-static');
const wasm = await import(pathToFileURL(join(root, 'wasm/tsumego_wasm.js')));
const binary = readFileSync(join(root,'wasm/tsumego_wasm_bg.wasm'));
await wasm.default({module_or_path:binary});

function prepare(puzzles, width, expected) {
  const ids = new Set(), seen = new Set();
  const answers = new Map(expected.map(row=>[row.id,row]));
  assert(puzzles.length && puzzles.length===expected.length && answers.size===expected.length);
  assert(Number.isInteger(width) && width>=2 && width<9);
  return puzzles.map(({id,sgf})=>{
    assert(typeof id==='string' && /^[a-zA-Z0-9-]+$/.test(id) && answers.has(id) && !ids.has(id) && !seen.has(sgf), id);
    ids.add(id);
    seen.add(sgf);
    const {board,size,turn,targets,move_points} = JSON.parse(wasm.preview_sgf(sgf,undefined,false));
    const [x,y] = [...targets[0]].map(c=>c.charCodeAt(0)-97);
    assert(size===9 && targets.length===1 && x<width && y<width && board[y*size+x]?.color==='B', id);
    assert(move_points.every(p=>[...p].every(c=>c.charCodeAt(0)-97<width)), id);
    const setup = JSON.stringify({board,size,turn,targets,move_points});
    const state = JSON.parse(wasm.preview_continuation(setup,'[]','initial-values'));
    const answer = answers.get(id);
    assert.equal(initialValueText(state), answer.value, id);
    assert.deepEqual(bestMoves(state), [answer.first], id);
    // Render immediately while the module worker starts. Never include answer data.
    const stones = board.map(p=>p?.color ?? '.').join('');
    return {id,sgf,turn,target:targets[0],stones};
  });
}

const withRules = file => read(file).replace('<!-- RULES -->', () => read('rules.html'));

function page(collection, positions) {
  return withRules('practice.html')
    .replaceAll('TITLE_JA',()=>escape(collection.title.ja))
    .replaceAll('TITLE_EN',()=>escape(collection.title.en))
    .replace('/* WIDTH */',String(collection.width))
    .replace('/* SETUPS */',()=>json(positions));
}

if (site) {
  const out = join(root,'practice');
  const catalog = JSON.parse(read('../../collections/index.json'));
  const cards = [];
  const slugs = new Set();
  mkdirSync(out,{recursive:true});
  for (const name of ['worker.js','practice.css']) copyFileSync(new URL(name,import.meta.url),join(out,name));
  copyFileSync(new URL('../browser/practice-reply.js',import.meta.url),join(root,'practice-reply.js'));
  for (const collection of catalog) {
    const {id,title,width} = collection;
    assert(typeof id==='string' && /^[a-z0-9-]+$/.test(id) && !slugs.has(id), id);
    slugs.add(id);
    const load = name=>JSON.parse(read(`../../collections/${id}/${name}.json`));
    const puzzles = prepare(load('puzzles'),width,load('expected'));
    mkdirSync(join(out,id),{recursive:true});
    writeFileSync(join(out,id,'index.html'),page(collection,puzzles));
    cards.push(`<a class="collection" href="./${id}/"><strong data-en="${escape(title.en)}">${escape(title.ja)}</strong><span data-en="${puzzles.length} problems">${puzzles.length}問</span></a>`);
    console.log(`Verified ${puzzles.length} ${id} problems in Wasm`);
  }
  assert(cards.length);
  writeFileSync(join(out,'index.html'),withRules('index.html').replace('<!-- COLLECTIONS -->',()=>cards.join('\n')));
} else {
  // Keep the single-file review copy available for generated runs before publication.
  const records = readFileSync(join(arg,'puzzles.jsonl'),'utf8').trim().split('\n').map((line,i)=>{
    const {sgf,value,solution} = JSON.parse(line);
    return {id:String(i+1),sgf,value,first:solution[0]};
  });
  const collection = JSON.parse(read('../../collections/index.json')).find(c=>c.id==='corner4');
  const worker = [
    read('../dist-static/wasm/tsumego_wasm.js').split('async function __wbg_init(')[0],
    read('../browser/initial-values.js'),read('../browser/practice-reply.js'),read('worker.js'),
  ].join('\n').replace(/^import .* from .*;$/gm,'').replace(/^export /gm,'')
    .replace('init({memory})',()=>`initSync({module:Uint8Array.from(atob('${binary.toString('base64')}'),c=>c.charCodeAt(0)),memory})`);
  const notices = read('../dist-static/third-party-licenses.html').split('<main')[1].split('</main>')[0];
  const html = page(collection,prepare(records,4,records))
    .replace(/<link rel="stylesheet".*$/gm,'')
    .replace('</head>',()=>`<style>${read('../browser/style.css')}\n${read('practice.css')}</style></head>`)
    .replace(/<a class="spec-link".*<\/a>/g,'')
    .replace(/<a href="\.\/\.\.\/\.\.\/"[^>]*>golver<\/a>/,'golver')
    .replace('<script type="module">',()=>`<template id="license-notices"><pre>${escape(read('../../LICENSE'))}</pre>${notices.slice(notices.indexOf('>')+1)}</template><script>`)
    .replace("import { t } from '../../i18n.js';",()=>read('../browser/i18n.js').replace(/^export /gm,'')
      .replace("navigator.language.startsWith('ja') ? 'ja' : 'en'", "'ja'")
      .replace("history.replaceState(null, '', url);", "if (location.protocol.startsWith('http')) window.history.replaceState(null, '', url);"))
    .replace("new Worker('../worker.js', {type:'module'})", "new Worker(workerUrl)")
    .replace('const puzzles =',()=>`const workerUrl = URL.createObjectURL(new Blob([${json(worker)}],{type:'text/javascript'}));\nconst puzzles =`);
  writeFileSync(target,html);
}
