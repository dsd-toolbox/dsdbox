'use strict';
// The Library page draws the app model's view (crates/app/src/library.rs) and sends what the user did.
const assert = require('node:assert/strict');
const test = require('node:test');
const { library, start, settle } = require('./page.js');

const install = [{ text: 'Fedora', command: 'sudo dnf install sacdfs' }, { text: 'Guide', command: 'https://example.org/guide' }];

test('opening the page asks the model to look, and each view is drawn', async () => {
  const p = await start();
  p.on.library(library());
  assert.equal(p.$('#libstatus'), null, 'another page is open');
  p.go('Library');
  assert.deepEqual(p.of('libraryDispatch'), [{ type: 'open' }]);
  assert.equal(p.$('#libstatus').textContent, 'Looking for sacdfs…');
  p.on.library(library({ can_check: false, check_label: 'Checking…' }));
  assert.ok(p.$('#libcheck').disabled);
  p.on.library(library({ ready: true, status: 'sacdfs 0.12.3 is installed.', path: '/usr/bin/sacdfs' }));
  assert.equal(p.$('#libpath').textContent, '/usr/bin/sacdfs');
  assert.equal(p.$('#libinstall'), null);
  await p.click('#libcheck');
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'check_again' });
});

test('each way to install has a button that copies it', async () => {
  const p = await start();
  p.go('Library');
  p.on.library(library({ status: 'sacdfs is not installed.', install_title: 'Install sacdfs', install, install_note: 'Then press Check again.' }));
  assert.deepEqual(p.all('.cmd').map(e => e.textContent), install.map(s => s.command));
  await p.click('#libcopy1');
  await p.click('#libcopy0');
  assert.deepEqual(p.of('copyText'), [install[1].command, install[0].command]);
  assert.equal(p.$('#toast').textContent, 'Copied');
});

test('a copy that fails is said', async () => {
  const p = await start({ copyText: async () => { throw new Error('no clipboard'); } });
  p.go('Library');
  p.on.library(library({ install }));
  await p.click('#libcopy0');
  await settle();
  assert.match(p.$('#toast').textContent, /Could not copy/);
});
