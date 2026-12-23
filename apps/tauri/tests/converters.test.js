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
