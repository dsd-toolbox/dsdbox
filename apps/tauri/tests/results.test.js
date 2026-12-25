'use strict';
// The Results page: the kept runs, what can be done with them, and the first-steps window.
const assert = require('node:assert/strict');
const test = require('node:test');
const { start, settle } = require('./page.js');
const { took, about, resultsPage, runDetails, settings } = require('../ui/results.js');

const esc = s => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const run = (id, more = {}, result = {}) => ({
  id, name: '', ended: 1766570000, spec: { kind: 'convert', input: `/in/${id}.dsf`, out_dir: '/out', rate_hz: 88200, format: 'flac', bits: 24, existing: 'skip', low_pass: 'auto', gain_db: 0 }, ...more,
  result: { id: 1, kind: 'convert', name: `${id}.dsf`, input: `/in/${id}.dsf`, preset: 'FLAC 24-bit / 88.2 kHz', output: `/out/${id}.flac`, outputs: [`/out/${id}.flac`], out_dir: `/out/${id}`, duration_ms: 65000, outcome: 'done', detail: '1 written', ...result },
});
const listOf = (runs, more = {}) => ({ runs, keep: 50, choices: [50, 200, 0], over: 0, over_text: '', problem: '', welcomed: true, ...more });

// A page whose core keeps `list` and notes what it is asked to do.
async function results(list, core = {}) {
  const asked = [];
  const note = name => async (...args) => { asked.push([name, ...args]); };
  const p = await start({
    runs: async () => list,
    ...Object.fromEntries(['renameRun', 'removeRun', 'setKeepRuns', 'removeOldRuns', 'openRunFolder', 'setWelcomed'].map(n => [n, note(n)])),
    ...core,
  });
  p.go('Results');
  await settle();
  return Object.assign(p, { asked });
}

test('times are words', () => {
  assert.deepEqual([400, 1000, 12300, 59600, 65000, 3600000, 7800000].map(took), ['less than a second', '1 second', '12 seconds', '1 min', '1 min 5 s', '1 h', '2 h 10 min']);
  assert.deepEqual([10, 60, 600, 3590, 5400, 7100].map(about), ['less than a minute', 'about 1 minute', 'about 10 minutes', 'about 1 hour', 'about 1 h 30 min', 'about 2 hours']);
});

test('the list shows each run with its name, or its file when it has none', async () => {
  const p = await results(listOf([run(2, { name: 'My album' }), run(1, {}, { outcome: 'failed', error: 'The disk is full.' })]));
  assert.deepEqual(p.all('[data-run]').map(e => e.textContent), ['My album', '1.dsf']);
  assert.deepEqual(p.states(), ['Done', 'Failed']);
  assert.equal(p.all('.state')[1].title, 'The disk is full.');
});

test('a run can be named and removed, the second only after a question', async () => {
  const p = await results(listOf([run(1)]));
  await p.click('[data-run]');
  assert.ok(p.$('#run').open);
  p.$('#run-name').value = 'Mine';
  await p.click('#run-save');
  assert.ok(!p.$('#run').open);
  await p.click('[data-run]');
  await p.click('#run-delete');
  assert.match(p.$('#sure-msg').textContent, /files it made stay/);
  p.$('#sure').choose('');
  await settle();
  assert.deepEqual(p.asked, [['renameRun', 1, 'Mine']]);
  await p.click('[data-run]');
  await p.click('#run-delete');
  p.$('#sure').choose('yes');
  await settle();
  assert.deepEqual(p.asked.at(-1), ['removeRun', 1]);
});

test('Run again sends the same settings and asks about files that are there', async () => {
  const p = await results(listOf([run(1)]), { checkExisting: async () => ({ total: 1, existing: 1, folder: '/out' }) });
  await p.click('[data-again]');
  assert.ok(p.$('#exists').open);
  p.$('#exists').choose('');
  await settle();
  assert.deepEqual(p.of('submit'), []);
  assert.ok(!p.$('[data-again]').disabled);
  await p.click('[data-again]');
  p.$('#exists').choose('keep_both');
  await settle();
  assert.deepEqual(p.of('submit'), [{ ...run(1).spec, existing: 'keep_both' }]);
  p.on.job({ id: 1, state: 'running', pct: 40, name: '1.dsf', left: 'about 2 min left', message: '', spec: run(1).spec });
  assert.equal(p.$('#running').textContent, 'Running now: 1.dsf, 40%, about 2 min left.');
});

test('the folder is opened by the number of the run', async () => {
  const p = await results(listOf([run(7)]));
  await p.click('[data-openrun]');
  assert.deepEqual(p.asked, [['openRunFolder', 7]]);
});

test('runs above the limit stay until the user confirms, and as many go as were named', async () => {
  const p = await results(listOf([run(1)], { over: 3, over_text: 'There are 3 more runs.' }));
  await p.click('#trim');
  assert.equal(p.$('#sure-t').textContent, 'Remove the 3 oldest runs?');
  p.$('#sure').choose('');
  await settle();
  assert.deepEqual(p.asked, []);
  await p.click('#trim');
  p.$('#sure').choose('yes');
  await settle();
  assert.deepEqual(p.asked, [['removeOldRuns', 3]]);
  p.$('#keep').onchange({ target: { value: '0' } });
  await settle();
  assert.deepEqual(p.asked.at(-1), ['setKeepRuns', 0]);
});

test('a kept measurement opens on the Measure page again', async () => {
  const data = { name: 'a.wav', kind: 'pcm_file', file: { format: 'WAV', rate: 88200, channels: 2, seconds: 3 }, level_overall: { peak_dbfs: -1, rms_dbfs: -20 }, sha256: 'ab' };
  const r = run(1, { spec: { kind: 'analyse', input: '/in/a.wav', out_dir: '/out', spectrum: false } }, { kind: 'analyse' });
  const p = await results(listOf([r]), { run: async () => ({ ...r, result: { ...r.result, data } }) });
  await p.click('[data-run]');
  await p.click('#run-show');
  assert.equal(p.$('h1').textContent, 'Measure');
  assert.ok(p.all('dd').some(e => e.textContent === '-1.00 dBFS'));
});

test('the first steps come up once, and not in front of a file that was opened', async () => {
  const fresh = { runs: async () => listOf([], { welcomed: false }) };
  const p = await results(null, fresh);
  assert.ok(p.$('#first').open);
  assert.deepEqual(p.asked, [['setWelcomed']]);
  await p.click('[data-first]');
  assert.ok(!p.$('#first').open);
  assert.equal(p.$('h1').textContent, 'Convert');
  const held = ['/in/a.iso']; // the shell gives each file once
  assert.ok(!(await results(null, { ...fresh, takeOpenFile: async () => held.shift() || null })).$('#first').open);
  assert.ok(!(await results(listOf([]))).$('#first').open);
  // a list that cannot be saved would bring them up at every start
  assert.ok(!(await results(null, { runs: async () => listOf([], { welcomed: false, problem: 'No.' }) })).$('#first').open);
});

test('names, paths and errors are escaped', () => {
  const x = '<img src=x>"';
  const r = run(1, { name: x }, { name: x, input: x, preset: x, detail: x, error: x, outcome: 'failed', out_dir: x, outputs: [x] });
  assert.ok(!resultsPage({ list: listOf([r], { over: 1, over_text: x, problem: x }), error: '', busy: false, now: x }, esc).includes('<img'));
  assert.ok(!resultsPage({ list: null, error: x }, esc).includes('<img'));
  const html = runDetails(r, false, esc);
  assert.ok(!html.includes('<img') && html.includes('value="&lt;img src=x&gt;&quot;"'));
});

test('the settings of a run are listed in words, without those it does not have', () => {
  assert.deepEqual(settings(run(1).spec), [['PCM rate', '88.2 kHz'], ['Format', 'FLAC'], ['Bits', 24], ['Cutoff', 'recommended'], ['Gain', '0 dB'], ['Files already there', 'left alone']]);
  const disc = settings({ kind: 'disc_iso', iso: '/a.iso', out_dir: '/out', area: null, tracks: [], container: 'dsf', lookup: false, existing: 'replace' });
  assert.deepEqual(disc, [['Format', 'DSF'], ['Tracks', 'all'], ['Names and cover looked up', 'No'], ['Files already there', 'replaced']]);
});
