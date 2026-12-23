'use strict';
// Every page and state of the app, by name: how to get there from a fresh start. A new state of a page belongs here.
const { setTimeout: sleep } = require('node:timers/promises');

const nav = name => async p => { await p.locator(`button[data-p="${name}"]`).click(); };
const set = (p, answers) => p.evaluate(a => Object.assign(window.fake.answers, a), answers);
const refuse = (p, cmd, text) => p.evaluate(([c, t]) => { window.fake.answers[c] = new Error(t); }, [cmd, text]);
const choose = (p, open) => p.evaluate(o => { window.fake.open = o; }, open);
const job = (p, id, change) => p.evaluate(([i, c]) => window.fake.job(i, c), [id, change]);
const finish = (p, id, outcome, result) => p.evaluate(a => window.fake.finish(...a), [id, outcome, result]);
const emit = (p, name, data) => p.evaluate(([n, d]) => window.fake.emit(n, d), [name, data]);

const M = '/home/user/Music/';
const tracks = n => Array.from({ length: n }, (_, i) => ({ number: i + 1, title: `Movement ${i + 1}: Allegro ma non troppo`, seconds: 200 + i }));
const DISC = { title: 'Test Album', artist: 'Example Quartet', areas: [{ area: 'stereo', channels: 2, tracks: tracks(12) }, { area: 'multichannel', channels: 6, tracks: tracks(12) }] };
const COVER = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const COUNTS = { written: 1, skipped: 0, replaced: 0, failed: 0 };

async function iso(p, disc = DISC) {
  await set(p, { probe_iso: disc });
  await choose(p, M + 'album.iso');
  await p.locator('#isopick').click();
  await p.locator('.tracks').first().waitFor();
}
async function copying(p) {
  await iso(p);
  await p.locator('#copy').click();
  await p.locator('#stop').waitFor();
}
const queue = (page, files) => async p => {
  await nav(page)(p);
  await choose(p, files);
  await p.locator('#add').click();
  await p.locator('#row' + (files.length - 1)).waitFor();
};
const convertTwo = queue('Convert', [M + 'one.dsf', M + 'a file with a long name that does not fit in its column.dff']);
const upsampleTwo = queue('Upsample', [M + 'one.dsf', M + 'two.flac']);
const start = async p => { await p.locator('#start').click(); await p.locator('#now').waitFor(); };
async function measured(p, data) {
  await nav('Measure')(p);
  await choose(p, [M + 'one.dsf']);
  await p.locator('#mfile').click();
  await p.locator('#mrun').click();
  await p.locator('progress').waitFor();
  if (data) await finish(p, 1, 'done', { output: M + 'dsdbox/one.json', outputs: [M + 'dsdbox/one.json'], data });
}
const LEVELS = { level_overall: { peak_dbfs: -1.5, rms_dbfs: -18.25, peak_db_sacd: 4.5, rms_db_sacd: -12.25 }, levels: [{ crest_db: 16.7 }, { crest_db: 16.2 }], dr: { dr: 12 }, sha256: 'a1'.repeat(32) };
const DSD = { ...LEVELS, name: 'one.dsf', file: { format: 'DSF', rate: 2822400, channels: 2, seconds: 200 }, bands: [{ band: '20 Hz to 20 kHz', db: [-20.1, -20.4] }, { band: '20 to 50 kHz', db: [-60, -61] }], spectrum: { f: [20, 200, 2000, 20000, 200000], db: [[-60, -50, -70, -120, -40], [-62, -52, -71, -118, -41]] } };
const PCM = { ...LEVELS, kind: 'pcm_file', name: 'one.flac', file: { format: 'FLAC', rate: 88200, channels: 2, seconds: 200 } };
async function results(p) {
  await convertTwo(p);
  await start(p);
  await finish(p, 1, 'done', { output: M + 'dsdbox/one.wav', outputs: [M + 'dsdbox/one.wav'], data: COUNTS });
  await finish(p, 2, 'failed', { error: 'The disk is full.' });
}

module.exports = {
  helpers: { nav, set, refuse, choose, job, finish, emit, sleep, convertTwo, start, iso },
  states: {
    'disc: no file': async () => {},
    'disc: file refused': async p => { await refuse(p, 'probe_iso', 'This is not an SACD image.'); await choose(p, M + 'x.iso'); await p.locator('#isopick').click(); await p.getByText('not an SACD image').waitFor(); },
    'disc: listed, lookup running': p => iso(p),
    'disc: matched with cover': async p => { await iso(p); await emit(p, 'lookup', { key: `iso:${M}album.iso`, status: 'matched', title: 'Test Album', artist: 'Example Quartet', year: 2003, cover: COVER }); await p.locator('.cover').waitFor(); },
    'disc: lookup failed, both areas': async p => { await iso(p); await emit(p, 'lookup', { key: `iso:${M}album.iso`, status: 'failed' }); await p.locator('#area').selectOption('both'); await p.locator('caption').first().waitFor(); },
    'disc: copy starting': copying,
    'disc: copy running': async p => { await copying(p); await job(p, 1, { state: 'running', pct: 42, message: 'Track 5 of 12' }); await p.getByText('42%').waitFor(); },
    'disc: copy done': async p => { await copying(p); await finish(p, 1, 'done', { data: { ...COUNTS, written: 12 } }); await p.locator('#opencopy').waitFor(); },
    'disc: copy failed': async p => { await copying(p); await finish(p, 1, 'failed', { error: 'The image ends too early.' }); await p.locator('.state.failed').waitFor(); },
    'PS3: not connected': async p => { await p.locator('[data-t=ps3]').click(); },
    'PS3: no address': async p => { await p.locator('[data-t=ps3]').click(); await p.locator('#conn').click(); await p.getByText('Enter the PS3 address').waitFor(); },
    'PS3: listed': async p => { await set(p, { probe_ps3: DISC }); await p.locator('[data-t=ps3]').click(); await p.locator('#host').fill('192.0.2.7'); await p.locator('#conn').click(); await p.locator('.tracks').first().waitFor(); },
    'convert: empty': nav('Convert'),
    'convert: queued': convertTwo,
    'convert: disk too small': async p => { await set(p, { check_start: { enough: false, text: 'Needs about 9 GB; only 2 GB free.' } }); await convertTwo(p); await p.locator('#space.warn').waitFor(); },
    'convert: running': async p => { await convertTwo(p); await start(p); await job(p, 1, { state: 'running', pct: 50, left: 'about 1 min left' }); await p.getByText('about 1 min left').waitFor(); },
    'convert: done and failed': async p => { await results(p); await p.locator('[data-measure]').waitFor(); await p.locator('#openq').waitFor(); },
    'convert: cancelled': async p => { await convertTwo(p); await start(p); await finish(p, 1, 'cancelled'); await finish(p, 2, 'cancelled'); await p.locator('.state.cancelled').first().waitFor(); },
    'convert: many files': queue('Convert', Array.from({ length: 40 }, (_, i) => `${M}track ${i + 1}.dsf`)),
    'upsample: empty': nav('Upsample'),
    'upsample: queued': async p => { await upsampleTwo(p); await p.getByText('Estimated output').waitFor(); },
    'upsample: to PCM, does not fit': async p => { await set(p, { estimate: { files: [{ known: false }, { known: true, bytes: 9e12, seconds: 9000 }], bytes: 9e12, seconds: 9000, free: 1e9, fits: false, large: true } }); await upsampleTwo(p); await p.locator('#preset').selectOption('PCM 176.4 kHz'); await p.locator('strong.bad').waitFor(); },
    'upsample: done with limiter counts': async p => { await upsampleTwo(p); await start(p); await finish(p, 1, 'done', { output: M + 'dsdbox/one.dsf', outputs: [M + 'dsdbox/one.dsf'], data: { ...COUNTS, limited: 12, clipped: 0 } }); await p.getByText('12 limited').waitFor(); },
    'measure: no file': nav('Measure'),
    'measure: running': async p => { await measured(p); await job(p, 1, { state: 'running', pct: 30, message: 'Reading' }); await p.getByText('30%').waitFor(); },
    'measure: DSD result': async p => { await measured(p, DSD); await p.locator('main svg').waitFor(); },
    'measure: PCM result': async p => { await measured(p, PCM); await p.getByText('88.2 kHz').waitFor(); },
    'measure: failed': async p => { await measured(p); await finish(p, 1, 'failed', { error: 'The file cannot be read.' }); await p.locator('main').getByText('cannot be read').waitFor(); },
    'measure: cancelled': async p => { await measured(p); await finish(p, 1, 'cancelled'); await p.getByText('Cancelled.').waitFor(); },
    'results: empty': nav('Results'),
    'results: rows': async p => { await results(p); await nav('Results')(p); await p.locator('main tbody tr').nth(1).waitFor(); },
    'badge: a new result on another page': async p => { await results(p); await nav('Measure')(p); await p.locator('#badge:not([hidden])').waitFor(); },
    'dialog: about': async p => { await p.locator('#aboutbtn').click(); await p.locator('#about[open]').waitFor(); },
    'dialog: quit': async p => { await convertTwo(p); await start(p); await p.locator('#quitbtn').click(); await p.locator('#quit[open]').waitFor(); },
    'dialog: files exist': async p => { await set(p, { check_existing: { total: 2, existing: 1, folder: M + 'dsdbox' } }); await convertTwo(p); await p.locator('#start').click(); await p.locator('#exists[open]').waitFor(); },
    'banner: folder cannot be opened': async p => { await refuse(p, 'open_folder', 'refused'); await results(p); await p.locator('#openq').click(); await p.locator('#open-err:not([hidden])').waitFor(); },
    'page: the core has stopped': async p => { await emit(p, 'stopped'); await p.locator('#stopquit').waitFor(); },
  },
};
