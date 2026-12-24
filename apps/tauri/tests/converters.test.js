'use strict';
const assert = require('node:assert/strict');
const test = require('node:test');

const { convertersCard } = require('../ui/converters.js');
const esc = s => String(s).replace(/</g, '&lt;').replace(/"/g, '&quot;');
const state = more => ({ found: null, finding: false, findError: '', helpOpen: false, ...more });
const found = (converters, note = '') => ({ converters, note, help: [{ text: 'With Homebrew', command: 'brew install ffmpeg' }] });

test('a missing converter says so and the install help is there', () => {
  const html = convertersCard(state({ found: found([{ name: 'SoX', installed: false, path: '', version: '', reads_dsf: 'unknown', problem: 'Not found' }]) }), esc);
  assert.match(html, /SoX<\/dt><dd><span class="muted">Not found/);
  assert.match(html, /brew install ffmpeg/);
});

test('version, path and the DSF check are shown', () => {
  const html = convertersCard(state({ found: found([
    { name: 'FFmpeg', installed: true, path: '/a/ffmpeg', version: '7.1', reads_dsf: 'yes', problem: '' },
    { name: 'SoX', installed: true, path: '/a/sox', version: '', reads_dsf: 'no', problem: 'This build cannot read DSF files' },
  ]) }), esc);
  assert.match(html, /Version 7\.1, reads DSF/);
  assert.match(html, /\/a\/ffmpeg/);
  assert.match(html, /Version unknown, <strong>This build cannot read DSF files/);
});

test('text from programs and folders is escaped', () => {
  const x = '<img src=x>';
  const html = convertersCard(state({ found: found([{ name: 'a', installed: true, path: x, version: x, reads_dsf: 'no', problem: x }], x) }), esc);
  assert.ok(!html.includes(x));
  assert.ok(!convertersCard(state({ findError: x }), esc).includes(x));
});

test('the button is off while a check runs', () => {
  assert.match(convertersCard(state({ finding: true }), esc), /id="mfind" disabled/);
  assert.match(convertersCard(state({}), esc), /id="mfind" >Check again/);
});

// ---- the converters the user added

const { addedCard } = require('../ui/converters.js');
const one = more => ({ id: 7, name: 'tool', kind: 'in_out', state: 'ready', size: 2e6, sha256: 'ab'.repeat(32), ...more });
const addedState = (converters, more) => ({ added: { note: '', kinds: [{ kind: 'ffmpeg', text: 'FFmpeg' }, { kind: 'in_out', text: 'IN OUT' }], converters }, adding: false, addError: '', addKind: 'in_out', checks: {}, ...more });

test('a new program comes with a warning and is not offered a plain check', () => {
  const html = addedCard(addedState([one({ state: 'new' })]), esc);
  assert.match(html, /with your rights/);
  assert.match(html, /data-added="allow" data-id="7"/);
  assert.ok(!html.includes('data-added="check"'));
});

test('a changed program asks again, a missing one can only be removed', () => {
  const changed = addedCard(addedState([one({ state: 'changed' })], { checks: { 7: { reads_dsf: 'yes', problem: '' } } }), esc);
  assert.match(changed, /has changed since you allowed it/);
  assert.match(changed, /data-added="allow"/);
  assert.ok(!changed.includes('Reads DSF'));
  const missing = addedCard(addedState([one({ state: 'missing', size: 0, sha256: '' })]), esc);
  assert.match(missing, /data-added="remove"/);
  assert.ok(!/data-added="(allow|check)"/.test(missing));
});

test('an allowed program shows the result of its check', () => {
  assert.match(addedCard(addedState([one()]), esc), /data-added="check"/);
  assert.match(addedCard(addedState([one()], { checks: { 7: { reads_dsf: 'yes', problem: '' } } }), esc), /Reads DSF/);
  assert.match(addedCard(addedState([one()], { checks: { 7: { reads_dsf: 'no', problem: 'It ended' } } }), esc), /<strong>It ended/);
});

test('names, notes and errors are escaped, and a note takes the place of the button', () => {
  const x = '<img src=x>';
  const s = addedState([one({ name: x })], { addError: x, checks: { 7: { reads_dsf: 'no', problem: x } } });
  assert.ok(!addedCard(s, esc).includes(x));
  assert.match(addedCard(s, esc), /id="aadd"/);
  s.added.note = x;
  assert.ok(!addedCard(s, esc).includes(x) && !addedCard(s, esc).includes('id="aadd"'));
});
