'use strict';
// A file named by a start of the app ("Open With" in the file manager): by the first start, or by a second one that hands
// it to the open window. The shell keeps the path until the page takes it; the event only says that there is one.
const assert = require('node:assert/strict');
const test = require('node:test');
const { start, settle } = require('./page.js');

// The page, with `file` as the path the shell holds. `hand` does what a second start does.
async function open(file = null, core = {}) {
  let held = file;
  const p = await start({ takeOpenFile: async () => { const f = held; held = null; return f; }, ...core });
  return Object.assign(p, { hand: async f => { held = f; p.on.openFile(); await settle(); } });
}
const loads = p => p.of('dispatch').filter(i => i.type === 'load_iso').map(i => i.data);

test('a disc image named at the start is loaded, once', async () => {
  const p = await open('/in/a.iso');
  assert.deepEqual(loads(p), ['/in/a.iso']);
  p.on.openFile();
  await settle();
  assert.deepEqual(loads(p), ['/in/a.iso']);
});

test('a disc image handed over by a second start opens on Copy a disc, from any page', async () => {
  const p = await open();
  assert.deepEqual(loads(p), []);
  assert.equal(p.$('h1').textContent, 'Convert');
  await p.hand('/run/user/1000/doc/1a2b/Disc.ISO');
  assert.equal(p.$('h1').textContent, 'Copy a disc');
  assert.deepEqual(loads(p), ['/run/user/1000/doc/1a2b/Disc.ISO']);
});

test('the first steps do not stay in front of a file handed over', async () => {
  const p = await open(null, { runs: async () => ({ runs: [], welcomed: false, problem: '' }), setWelcomed: async () => {} });
  assert.ok(p.$('#first').open);
  await p.hand('/in/a.iso');
  assert.ok(!p.$('#first').open);
});

test('another kind of file is named as such and leaves the page alone', async () => {
  const p = await open();
  await p.hand('/in/a.txt');
  assert.deepEqual(loads(p), []);
  assert.equal(p.$('h1').textContent, 'Convert');
  assert.match(p.$('#toast').textContent, /opens disc images/);
});
