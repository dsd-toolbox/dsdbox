'use strict';
// The page as the user meets it, for the tests: ui/app.js runs against a stub core and a document that knows only what
// the page uses (elements found by id, class, tag or data attribute in the HTML the page writes).
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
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
  close() { this.open = false; }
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

const parity = JSON.parse(fs.readFileSync(path.join(__dirname, '../../../crates/app/tests/parity/copy.json'), 'utf8'));

// The Library page as crates/app/src/library.rs shows it, before it has looked for sacdfs.
const library = (more = {}) => ({ title: 'Library', subtitle: 'With sacdfs.', check_label: 'Check again', can_check: true, ready: false,
  status: 'Looking for sacdfs…', note: '', path: '', install_title: '', install: [], install_note: '', fields: [], mount: null, ...more });

const settle = () => new Promise(r => setImmediate(r));

// Starts the page. `core` replaces functions of the stub shell.
async function start(core = {}) {
  const root = new El('html');
  root.innerHTML = read('index.html');
  root.getElementById = id => root.querySelector('#' + id);
  root.addEventListener = () => {};
  const on = {}, calls = [];
  let next = 1, copy = { ...parity.start, out_dir: '/out' };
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
    runs: async () => ({ runs: [], keep: 50, choices: [50, 0], over: 0, over_text: '', problem: '', welcomed: true }),
    takeOpenFile: async () => null, demoFiles: async () => [], notify: async () => {},
    // The app model is tested in Rust; here it only takes note of intents and moves the output folder.
    copyView: async () => copy,
    dispatch: async intent => {
      calls.push(['dispatch', plain(intent)]);
      if (intent.type === 'set_out_dir') on.copy(copy = { ...copy, out_dir: intent.data });
    },
    async onCopyView(f) { on.copy = f; }, async onCopyProgress(f) { on.progress = f; }, async onNotice(f) { on.notice = f; },
    libraryView: async () => library(), libraryDispatch: async intent => { calls.push(['libraryDispatch', plain(intent)]); },
    async onLibraryView(f) { on.library = f; },
    copyText: async text => { calls.push(['copyText', text]); },
    onStopped() {}, async onOpenFile(f) { on.openFile = f; }, onMenu() {}, onRemoved() {},
    onJob(f) { on.job = f; }, onResult(f) { on.result = f; }, onDrop(f) { on.drop = f; },
    ...core,
  };
  const window = { shell, openFolderUi: require('../ui/open-folder.js') };
  const context = vm.createContext({ window, document: root, console, setTimeout: () => 0 });
  vm.runInContext(read('converters.js'), context); // the Measure page draws its cards
  vm.runInContext(read('results.js'), context);
  vm.runInContext(read('app.js') + '\nwindow.go = go;', context);
  await settle();
  window.go('Convert');
  const $ = sel => root.querySelector(sel);
  const page = {
    $, on, calls, go: p => window.go(p), all: sel => root.querySelectorAll(sel),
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

module.exports = { library, parity, start, settle };
