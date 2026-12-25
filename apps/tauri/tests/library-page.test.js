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

const choices = (value, ...all) => all.map(v => ({ value: v, label: v.toUpperCase(), selected: value.split(',').includes(v) }));
const field = (id, kind, value, more = {}) => ({ id, kind, label: id, hint: '', value, choices: [], disabled: false, error: '', ...more });
const form = (more = {}) => library({
  ready: true,
  fields: [field('source', 'folder', '/iso'), field('format', 'one', 'dsf', { choices: choices('dsf', 'dsf', 'wav') }),
    field('pcm-gain', 'text', '0'), field('upsample', 'many', 'dsd256', { choices: choices('dsd256', 'dsd128', 'dsd256') })].map(f => ({ ...f, ...more[f.id] })),
});
async function open() {
  const p = await start();
  p.go('Library');
  p.on.library(form());
  return p;
}

test('the form shows every field and sends what was changed', async () => {
  const p = await open();
  assert.deepEqual(['source', 'format', 'pcm-gain'].map(id => p.$(`#lib-${id}`).value), ['/iso', 'dsf', '0']);
  assert.deepEqual([0, 1].map(i => p.$(`#lib-upsample-${i}`).checked), [false, true]);
  const change = (sel, value) => { p.$(sel).value = value; p.$(sel).onchange({ target: p.$(sel) }); return p.of('libraryDispatch').at(-1); };
  assert.deepEqual(change('#lib-pcm-gain', '-6'), { type: 'set', data: { field: 'pcm-gain', value: '-6' } });
  assert.deepEqual(change('#lib-format', 'wav'), { type: 'set', data: { field: 'format', value: 'wav' } });
  p.$('#lib-upsample-0').checked = true;
  p.$('#lib-upsample-0').onchange();
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'set', data: { field: 'upsample', value: 'dsd128,dsd256' } });
  await p.click('#lib-source-pick');
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'set', data: { field: 'source', value: '/other' } });
});

test('an answer is drawn into the same fields', async () => {
  const p = await open();
  const gain = p.$('#lib-pcm-gain');
  p.on.library(form({ 'pcm-gain': { value: 'loud', error: 'Write a number.' }, format: { disabled: true } }));
  assert.equal(p.$('#lib-pcm-gain'), gain, 'not replaced');
  assert.deepEqual([gain.value, gain['aria-invalid'], p.$('#lib-pcm-gain-error').textContent], ['loud', 'true', 'Write a number.']);
  assert.ok(p.$('#lib-format').disabled);
  p.on.library(library({ status: 'sacdfs is not installed.' }));
  assert.equal(p.$('#libform'), null);
});

const mount = (more = {}) => ({ status: 'Not mounted.', note: '', failed: false, button: 'Mount', can_press: true, running: false, log: [], ...more });

test('the button mounts, then unmounts, and the log is drawn in place', async () => {
  const p = await start();
  p.go('Library');
  const show = m => p.on.library({ ...form({ source: { disabled: !!m.running } }), mount: mount(m) });
  show({});
  const button = p.$('#mountbtn');
  assert.deepEqual([p.$('#mountstatus').textContent, button.textContent, p.$('#mountlogbox').hidden], ['Not mounted.', 'Mount', true]);
  await p.click('#mountbtn');
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'mount' });
  show({ status: 'Mounted.', note: 'In /tracks.', button: 'Unmount', running: true, log: ['one', 'two <b>'] });
  assert.equal(p.$('#mountbtn'), button, 'not replaced');
  assert.deepEqual([p.$('#mountstatus').textContent, p.$('#mountnote').textContent, p.$('#mountlog').textContent], ['Mounted.', 'In /tracks.', 'one\ntwo <b>']);
  assert.ok(p.$('#lib-source').disabled && p.$('#lib-source-pick').disabled);
  await p.click('#mountbtn');
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'unmount' });
  show({ status: 'Unmounting…', button: 'Unmount', can_press: false, running: true });
  assert.ok(button.disabled);
  show({ status: 'sacdfs could not mount the folder.', failed: true, log: ['why'] });
  assert.ok(p.$('#mountstatus').classes.has('bad'));
  p.on.library(library({ status: 'sacdfs is not installed.' }));
  assert.equal(p.$('#libmount'), null);
});

test('the option to mount at login shows what is set, not what was clicked', async () => {
  const p = await start();
  p.go('Library');
  const login = (more = {}) => ({ label: 'Mount at login', on: false, can_change: true, note: '', error: '', ...more });
  const show = more => p.on.library({ ...form(), login: login(more) });
  show();
  const box = p.$('#loginbox');
  box.checked = true;
  box.onchange({ target: box });
  assert.deepEqual(p.of('libraryDispatch').at(-1), { type: 'at_login', data: true });
  assert.equal(box.checked, false, 'not set yet');
  show({ can_change: false });
  assert.ok(box.disabled);
  show({ on: true, note: 'In /tracks.' });
  assert.equal(p.$('#loginbox'), box, 'not replaced');
  assert.deepEqual([box.checked, box.disabled, p.$('#loginnote').textContent], [true, false, 'In /tracks.']);
  show({ on: true, error: 'permission denied' });
  assert.equal(p.$('#loginerror').textContent, 'permission denied');
  p.on.library(library());
  assert.equal(p.$('#liblogin'), null);
});
