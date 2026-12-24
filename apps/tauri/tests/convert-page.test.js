'use strict';
// The Convert page as the user meets it: ui/app.js runs against a stub core and a document that knows only what
// the page uses (elements found by id, class, tag or data attribute in the HTML the page writes).
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const read = p => fs.readFileSync(path.join(__dirname, '..', 'ui', p), 'utf8');
const plain = v => JSON.parse(JSON.stringify(v)); // values made inside the vm have other prototypes

class El {
  constructor(tag, attrs = '', text = '') {
    this.tagName = tag.toUpperCase();
    this.dataset = {}; this.classes = new Set(); this.kids = []; this.textContent = text; this.value = '';
    for (const [, name, value] of attrs.matchAll(/([\w-]+)(?:="([^"]*)")?/g)) {
      if (name === 'class') value.split(' ').filter(Boolean).forEach(c => this.classes.add(c));
      else if (name.startsWith('data-')) this.dataset[name.slice(5)] = value;
      else this[name] = value ?? true;
    }
    this.classList = {
      add: c => this.classes.add(c), remove: c => this.classes.delete(c),
      toggle: (c, on) => (on ? this.classes.add(c) : this.classes.delete(c)),
    };
  }
  set className(v) { this.classes = new Set(v.split(' ').filter(Boolean)); }
  set innerHTML(html) {
    this.kids = [];
    const open = [this];
    for (const [, end, tag, attrs, self, text] of html.matchAll(/<(\/?)([a-z][a-z0-9]*)((?:\s+[\w-]+(?:="[^"]*")?)*)\s*(\/?)>([^<]*)/g)) {
      if (end) { open.pop(); continue; }
      const el = new El(tag, attrs, text);
      open.at(-1).kids.push(el);
      if (!self && !['input', 'meta', 'link', 'br'].includes(tag)) open.push(el);
    }
  }
  setAttribute(name, value) { this[name] = value; }
  removeAttribute(name) { delete this[name]; }
  addEventListener() {}
  focus() {}
  showModal() { this.open = true; }
  // As the browser does it: the dialog closes with the value of the button.
  choose(value) { this.open = false; this.returnValue = value; this.onclose(); }
  all() { return this.kids.flatMap(k => [k, ...k.all()]); }
  querySelectorAll(sel) {
    const [, tag, id, cls, data] = sel.match(/^([a-z0-9]*)(?:#([\w-]+))?(?:\.([\w-]+))?(?:\[data-([\w-]+)\])?$/) || [];
    return this.all().filter(e => (!tag || e.tagName === tag.toUpperCase()) && (!id || e.id === id)
      && (!cls || e.classes.has(cls)) && (!data || data in e.dataset) && (tag || id || cls || data));
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
}

const settle = () => new Promise(r => setImmediate(r));

// Starts the page. `core` replaces functions of the stub shell.
async function start(core = {}) {
  const root = new El('html');
  root.innerHTML = read('index.html');
  root.getElementById = id => root.querySelector('#' + id);
  root.addEventListener = () => {};
  const on = {}, calls = [];
  let next = 1;
  const shell = {
    submit: async spec => { calls.push(['submit', plain(spec)]); return next++; },
    retry: async id => { calls.push(['retry', id]); return next++; },
    cancel: async id => { calls.push(['cancel', id]); },
    removeJob: async id => { calls.push(['removeJob', id]); },
    checkStart: async specs => { calls.push(['checkStart', plain(specs)]); return { enough: true, text: `${specs.length} checked` }; },
    checkExisting: async specs => ({ total: specs.length, existing: 0, folder: '/out' }),
    estimate: async () => null,
    openFiles: async exts => { calls.push(['openFiles', plain(exts)]); return ['/in/picked.dsf']; },
    openFolder: async () => '/other', defaultOutput: async () => '/out', fileSize: async () => 1000,
    snapshot: async () => ({ jobs: [], results: [] }), measureStatus: async () => ({}),
    findConverters: async () => ({ note: '', help: [], converters: [] }),
    addedConverters: async () => ({ note: '', kinds: [], converters: [] }),
    takeOpenFile: async () => null, demoFiles: async () => [], notify: async () => {},
    onStopped() {}, onLookup() {}, onOpenFile() {}, onMenu() {}, onRemoved() {},
    onJob(f) { on.job = f; }, onResult(f) { on.result = f; }, onDrop(f) { on.drop = f; },
    ...core,
  };
  const window = { shell, openFolderUi: { createOpenFolderHandler: () => ({ open() {} }) } };
  const context = vm.createContext({ window, document: root, console, setTimeout: () => 0 });
  vm.runInContext(read('converters.js'), context); // the Measure page draws its cards
  vm.runInContext(read('app.js') + '\nwindow.go = go;', context);
  await settle();
  window.go('Convert');
  const $ = sel => root.querySelector(sel);
  const page = {
    $, on, calls, all: sel => root.querySelectorAll(sel),
    of: name => calls.filter(c => c[0] === name).map(c => c[1]),
    drop: async (...paths) => { on.drop('drop', paths); await settle(); },
    click: async sel => { assert.ok($(sel), `no ${sel} on the page`); assert.ok(!$(sel).disabled, `${sel} is disabled`); $(sel).onclick(); await settle(); },
    states: () => root.querySelectorAll('.state').map(e => e.textContent),
    job: (id, state, more = {}) => on.job({ id, state, pct: 0, message: '', name: `job ${id}`, spec: page.of('submit')[id - 1], ...more }),
    done: (id, outputs) => {
      on.result({ id, name: `job ${id}`, outcome: 'done', outputs, out_dir: '/out', data: { written: outputs.length, skipped: 0, replaced: 0, failed: 0 } });
      page.job(id, 'done', { pct: 100 });
    },
  };
  return page;
}

test('files come in by drop and by the chooser, DSF and DFF only, each once', async () => {
  const p = await start();
  assert.equal(p.$('#start').disabled, true);
  await p.drop('/in/a.dsf', '/in/B.DFF', '/in/c.flac', '/in/a.dsf');
  assert.deepEqual(p.all('.name').map(e => e.textContent), ['a.dsf', 'B.DFF']);
  await p.click('#add');
  assert.deepEqual(p.of('openFiles'), [['dsf', 'dff']]);
  assert.deepEqual(p.all('.name').map(e => e.textContent), ['a.dsf', 'B.DFF', 'picked.dsf']);
  assert.ok(!p.$('#start').disabled);
});

test('every preset is a fixed set of options the core accepts, and there is no free text field', async () => {
  const p = await start();
  await p.drop('/in/a.dsf');
  const names = p.all('option').map(e => e.textContent);
  assert.equal(names.length, 27);
  for (const name of names) {
    p.$('#preset').onchange({ target: { value: name } });
    await settle();
    const [spec] = p.of('checkStart').at(-1);
    assert.deepEqual(Object.keys(spec).sort(), ['bits', 'format', 'input', 'kind', 'out_dir', 'rate_hz'], name);
    assert.ok(['wav', 'flac', 'ogg_flac', 'aiff', 'alac'].includes(spec.format), name);
    assert.ok([88200, 176400, 352800].includes(spec.rate_hz), name);
    assert.ok((spec.format === 'alac' ? [16] : [16, 24]).includes(spec.bits), name);
    assert.ok(name.includes(`${spec.bits}-bit / ${spec.rate_hz / 1000} kHz`), name);
  }
  assert.deepEqual([...p.all('input'), ...p.all('textarea')], []);
});

test('the space and time check is shown before the start, for the folder chosen now', async () => {
  const p = await start({ checkStart: async specs => ({ enough: specs[0].out_dir === '/other', text: `checked ${specs[0].out_dir}` }) });
  await p.drop('/in/a.dsf');
  assert.equal(p.$('#space').textContent, 'checked /out');
  assert.ok(p.$('#space').classes.has('warn'));
  await p.click('#outbtn');
  assert.equal(p.$('#space').textContent, 'checked /other');
  assert.ok(!p.$('#space').classes.has('warn'));
});

test('Start sends one job per file; progress, the time left and the result reach the page', async () => {
  const p = await start();
  await p.drop('/in/a.dsf', '/in/b.dsf');
  await p.click('#start');
  assert.deepEqual(p.of('submit'), ['/in/a.dsf', '/in/b.dsf'].map(input => ({ kind: 'convert', input, out_dir: '/out', rate_hz: 88200, format: 'wav', bits: 24, existing: 'skip' })));
  p.job(1, 'queued'); p.job(2, 'queued');
  p.job(1, 'running', { pct: 41.6, message: 'Converting a.dsf', left: '2 min left' });
  assert.deepEqual(p.states(), ['42%', 'Queued']);
  assert.equal(p.$('#now').textContent, 'Converting a.dsf: 2 min left');
  assert.equal(p.$('#start').disabled, true);
  p.done(1, ['/out/a-88200.wav']);
  assert.deepEqual(p.states(), ['Done', 'Queued']);
  p.done(2, ['/out/b-88200.wav']);
  assert.match(p.$('.summary').textContent, /^2 written, 0 skipped/);
});

test('nothing is replaced unless the user says so', async () => {
  const p = await start({ checkExisting: async specs => ({ total: specs.length, existing: 1, folder: '/out' }) });
  await p.drop('/in/a.dsf');
  await p.click('#start');
  assert.ok(p.$('#exists').open);
  assert.equal(p.$('#exists-msg').textContent, '1 of 1 file already exists in /out.');
  p.$('#exists').choose('');
  await settle();
  assert.deepEqual(p.of('submit'), []);
  await p.click('#start');
  p.$('#exists').choose('keep_both');
  await settle();
  assert.deepEqual(p.of('submit').map(s => s.existing), ['keep_both']);
});

test('Cancel stops the unfinished files, Retry runs them again, in the new folder when it was changed', async () => {
  const p = await start();
  await p.drop('/in/a.dsf', '/in/b.dsf');
  await p.click('#start');
  p.done(1, ['/out/a-88200.wav']);
  p.job(2, 'running');
  await p.click('#cancel');
  assert.deepEqual(p.of('cancel'), [2]);
  p.job(2, 'cancelled');
  await p.click('#retry');
  assert.deepEqual(p.of('retry'), [2]);
  p.job(3, 'failed', { message: 'Not enough free space', spec: p.of('submit')[1] });
  assert.ok(p.all('.warn').some(e => /b\.dsf: Not enough free space/.test(e.textContent)));
  await p.click('#outbtn');
  await p.click('#retry');
  assert.equal(p.of('submit').at(-1).input, '/in/b.dsf');
  assert.equal(p.of('submit').at(-1).out_dir, '/other');
  assert.deepEqual(p.of('removeJob'), [3]);
});

test('Measure this result runs the quick check on the written file and opens the Measure page', async () => {
  const p = await start();
  await p.drop('/in/a.dsf');
  await p.click('#start');
  assert.equal(p.all('[data-measure]').length, 0);
  p.done(1, ['/out/a-88200.wav']);
  assert.equal(p.all('[data-measure]').length, 1);
  await p.click('[data-measure]');
  const spec = p.of('submit').at(-1);
  assert.equal(spec.kind, 'analyse');
  assert.equal(spec.input, '/out/a-88200.wav');
  assert.equal(p.$('h1').textContent, 'Measure');
});
