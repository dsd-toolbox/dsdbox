'use strict';
// The Convert page as the user meets it, in the stub page of page.js.
const assert = require('node:assert/strict');
const test = require('node:test');
const { start, settle } = require('./page.js');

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
