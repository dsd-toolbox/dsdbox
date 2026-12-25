'use strict';
// Every page and state of the app, by name: how to get there from a fresh start. A new state of a page belongs here.
const nav = name => async p => { await p.locator(`button[data-p="${name}"]`).click(); };
const set = (p, answers) => p.evaluate(a => Object.assign(window.fake.answers, a), answers);
const refuse = (p, cmd, text) => p.evaluate(([c, t]) => { window.fake.answers[c] = new Error(t); }, [cmd, text]);
const choose = (p, open) => p.evaluate(o => { window.fake.open = o; }, open);
const job = (p, id, change) => p.evaluate(([i, c]) => window.fake.job(i, c), [id, change]);
const finish = (p, id, outcome, result) => p.evaluate(a => window.fake.finish(...a), [id, outcome, result]);
const emit = (p, name, data) => p.evaluate(([n, d]) => window.fake.emit(n, d), [name, data]);

const M = '/home/user/Music/';
const COUNTS = { written: 1, skipped: 0, replaced: 0, failed: 0 };

// The Copy a disc page: the app model's views from the script that both shells are held to, by the intent (or the reply)
// they follow. `long` gives a disc more tracks than fit, so that the list has to scroll.
const parity = require('../../../crates/app/tests/parity/copy.json');
const V = {};
{
  let view = parity.start;
  for (const { intent, changes } of parity.steps) {
    view = { ...view, ...changes };
    (V[intent.type === 'reply' ? intent.data.type : intent.type] ||= []).push(view);
  }
}
const numbered = (play, n) => play && { ...play, label: `${play.button} track ${n}: Movement ${n}` };
const long = disc => ({ ...disc, shown: disc.shown.map(a => ({ ...a, tracks: Array.from({ length: 24 }, (_, i) => ({ number: i + 1, title: `Movement ${i + 1}: Allegro ma non troppo`, length: '3:20', play: numbered(a.tracks[i === 1 ? 1 : 0].play, i + 1) })) })) });
const COVER = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const show = (p, view) => p.evaluate(v => window.fake.show(v), view);
const disc = (view, sel, change = {}) => async p => {
  const d = view.disc && long(view.disc);
  if (d && d.cover) d.cover = COVER;  // the script's own is not a picture
  await show(p, { ...view, disc: d, ...change });
  await p.locator(sel).first().waitFor();
};
const queue = (page, files) => async p => {
  await nav(page)(p);
  await choose(p, files);
  await p.locator('#add').click();
  await p.locator('#row' + (files.length - 1)).waitFor();
};
const convertTwo = queue('Convert', [M + 'one.dsf', M + 'a file with a long name that does not fit in its column.dff']);
const upsampleTwo = queue('Upsample', [M + 'one.dsf', M + 'two.flac']);
// The stand-in core announces each job on a timer, and the news redraws the list: a later timer waits for all of it.
const start = async p => { await p.locator('#start').click(); await p.locator('#now').waitFor(); await p.evaluate(() => new Promise(r => setTimeout(r))); };
async function measured(p, data) {
  await nav('Measure')(p);
  await choose(p, [M + 'one.dsf']);
  await p.locator('#mfile').click();
  await p.locator('#mrun').click();
  await p.locator('main progress').waitFor();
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
const manyRuns = p => p.evaluate(() => {
  const spec = { kind: 'analyse', input: '/in/a.dsf', out_dir: '/out', spectrum: true };
  window.fake.kept = Array.from({ length: 60 }, (_, i) => ({
    id: 60 - i, name: i % 7 ? '' : `Named run ${i} with a long name that goes over the line`, ended: 1766570000 - i * 5000, spec,
    result: { id: i, kind: 'analyse', name: `track ${i}.dsf`, input: `/in/track ${i}.dsf`, preset: 'Quick check', outcome: ['done', 'failed', 'cancelled'][i % 3], error: 'The disk is full.', detail: '', output: '', outputs: ['/out/a.json'], out_dir: '/out', duration_ms: 65000 },
  }));
});
const added = (id, state) => ({ id, name: `converter-${id}`, kind: 'in_out', state, size: 1500000, sha256: '0123456789abcdef'.repeat(4) });
const LIBRARY = { ready: false, status: 'sacdfs is not installed.', install_title: 'Install sacdfs', install_note: 'Then press Check again.', install: [{ text: 'Fedora', command: 'sudo dnf copr enable example/sacdfs && sudo dnf install sacdfs' }, { text: 'Guide', command: 'https://example.org/guide' }] };
// The form as crates/app/src/library.rs shows it: one field of each kind, one with an error, one that is off.
const field = (id, kind, label, more) => ({ id, kind, label, hint: '', value: '', choices: [], disabled: false, error: '', ...more });
const picks = (value, all) => all.map(([v, label]) => ({ value: v, label, selected: v === value }));
const FIELDS = [
  field('source', 'folder', 'Folder with the disc images', { hint: 'Folders in it are searched too.', value: M + 'SACD images' }),
  field('mountpoint', 'folder', 'Folder where the tracks appear', { hint: 'Take an empty folder.', value: M, error: 'The disc images are in there. The tracks need a place of their own.' }),
  field('format', 'one', 'Show the tracks as', { value: 'dsf', choices: picks('dsf', [['dsf,wav', 'DSF and WAV'], ['dsf', 'DSF'], ['wav', 'WAV']]) }),
  field('pcm-cutoff', 'one', 'WAV low-pass', { value: '40', disabled: true, choices: picks('40', [['30', '30 kHz'], ['40', '40 kHz'], ['wide', 'Wide (about 80 kHz)']]) }),
  field('pcm-gain', 'text', 'WAV gain (dB)', { value: '0', hint: 'From -60 to 24. Samples that get too loud are clipped.' }),
  field('upsample', 'many', 'Also show the stereo tracks upsampled to', { value: 'dsd256', hint: 'A file is made when it is first played, and takes disk space.', choices: picks('dsd256', [['dsd128', 'DSD128'], ['dsd256', 'DSD256'], ['dsd512', 'DSD512']]) }),
];
const READY = { ready: true, status: 'sacdfs 0.12.3 is installed.', path: '/usr/bin/sacdfs', fields: FIELDS };
const mount = more => ({ status: 'Not mounted.', note: '', failed: false, button: 'Mount', can_press: true, running: false, log: [], ...more });
const LOG = ['[2026-12-25T10:00:00Z INFO  sacdfs] 120 image files', `[2026-12-25T10:00:01Z INFO  sacdfs] mounted ${M}SACD images on ${M}SACD`];
async function library(p, change) {
  await nav('Library')(p);
  await p.evaluate(c => { window.fake.library = c; window.fake.emit('library-view', { ...window.fake.answers.library_view, ...c }); }, change);
  await p.getByText(change.status).waitFor();
}

module.exports = {
  parity,
  helpers: { nav, set, refuse, choose, job, finish, emit, convertTwo, start },
  states: {
    'disc: no file': async () => {},
    'disc: reading': disc(V.load_iso[0], '#hint'),
    'disc: file refused': disc({ ...V.load_iso[0], loading: false, failed: true, hint: 'Could not read the disc: not an SACD image' }, '#hint.bad'),
    'disc: listed, lookup running': disc(V.probed[0], '#tracks'),
    'disc: matched with cover': disc(V.lookup[0], '.cover'),
    'disc: without sound': disc({ ...V.lookup[0], disc: { ...V.lookup[0].disc, shown: V.lookup[0].disc.shown.map(a => ({ ...a, tracks: a.tracks.map(t => ({ ...t, play: null })) })) } }, '#tracks'),
    'disc: a track plays': disc(V.play[1], '#play-stereo-2-s:text("Playing")'),
    'disc: both areas': disc(V.set_area[0], 'caption'),
    'disc: copy starting': disc(V.copy[0], '#stop'),
    'disc: files exist': disc(V.checked[0], '#ask[open]'),
    'disc: copy running': async p => {
      await disc(V.answer_existing[0], '#stop')(p);
      await emit(p, 'copy-progress', V.job[0].progress);
      await p.getByText('42%').waitFor();
    },
    'disc: copy done': disc(V.finished[0], '#opencopy', { result: { state: 'done', label: 'Done', text: '12 written, 0 skipped (already there), 0 replaced, 0 failed', folder: M + 'dsdbox/Real Title' } }),
    'disc: copy failed': disc(V.finished[0], '.state.failed', { result: { state: 'failed', label: 'Failed', text: 'The image ends too early.', folder: '' } }),
    'PS3: not connected': disc(V.choose_source[0], '#conn'),
    'PS3: bad port': disc(V.connect[0], '#hint.bad'),
    'PS3: connecting': disc(V.connect[1], '#conn[disabled]'),
    'PS3: listed': disc({ ...V.connect[1], loading: false, hint: '', can_copy: true, disc: V.probed[0].disc }, '#tracks'),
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
    'measure: converters added': async p => {
      await set(p, { added_converters: { note: '', kinds: [{ kind: 'in_out', text: 'program INPUT OUTPUT' }], converters: [added(1, 'new'), added(2, 'changed'), added(3, 'missing'), added(4, 'ready')] } });
      await nav('Measure')(p);
      await p.locator('#aremove4').waitFor();
      await p.locator('#mhelp summary').click();
    },
    'measure: converters not found out': async p => { await refuse(p, 'find_converters', 'refused'); await refuse(p, 'added_converters', 'refused'); await nav('Measure')(p); await p.locator('[role=alert]', { hasText: 'refused' }).waitFor(); },
    'library: not installed': p => library(p, LIBRARY),
    'library: ready': p => library(p, { ...READY, mount: mount() }),
    'library: mounted': p => library(p, { ...READY, fields: FIELDS.map(f => ({ ...f, disabled: true })), mount: mount({ status: 'Mounted.', note: `The tracks are in ${M}SACD until you unmount them or quit dsdbox.`, button: 'Unmount', running: true, log: LOG }) }),
    'library: mount failed': p => library(p, { ...READY, mount: mount({ status: 'sacdfs could not mount the folder.', note: 'Its last lines below say why.', failed: true, log: [`sacdfs: the folder to mount on, ${M}SACD, does not exist.`] }) }),
    'results: empty': async p => { await nav('Results')(p); await p.locator('.empty').waitFor(); },
    'results: many, above the limit': async p => {
      await manyRuns(p);
      await p.evaluate(() => { const runs = window.fake.answers.runs; window.fake.answers.runs = () => ({ ...runs(), over: 3, over_text: '53 runs without a name are kept, 3 more than you chose.', problem: 'The list cannot be saved.' }); });
      await nav('Results')(p);
      await p.locator('#trim').waitFor();
    },
    'results: cannot be loaded': async p => { await refuse(p, 'runs', 'refused'); await nav('Results')(p); await p.locator('main .bad').waitFor(); },
    'results: rows': async p => { await results(p); await nav('Results')(p); await p.locator('main tbody tr').nth(1).waitFor(); },
    'badge: a new result on another page': async p => { await results(p); await nav('Measure')(p); await p.locator('#badge:not([hidden])').waitFor(); },
    'dialog: about': async p => { await p.locator('#aboutbtn').click(); await p.locator('#about[open]').waitFor(); },
    'dialog: first steps': async p => { await p.locator('#firstbtn').click(); await p.locator('#first[open]').waitFor(); },
    'dialog: a run': async p => { await results(p); await nav('Results')(p); await p.locator('[data-run]').first().click(); await p.locator('#run[open]').waitFor(); },
    'dialog: remove a run': async p => { await results(p); await nav('Results')(p); await p.locator('[data-run]').first().click(); await p.locator('#run-delete').click(); await p.locator('#sure[open]').waitFor(); },
    'dialog: quit': async p => { await convertTwo(p); await start(p); await p.locator('#quitbtn').click(); await p.locator('#quit[open]').waitFor(); },
    'dialog: files exist': async p => { await set(p, { check_existing: { total: 2, existing: 1, folder: M + 'dsdbox' } }); await convertTwo(p); await p.locator('#start').click(); await p.locator('#exists[open]').waitFor(); },
    'banner: folder cannot be opened': async p => { await refuse(p, 'open_folder', 'refused'); await results(p); await p.locator('#openq').click(); await p.locator('#open-err:not([hidden])').waitFor(); },
    'page: the core has stopped': async p => { await emit(p, 'stopped'); await p.locator('#stopquit').waitFor(); },
  },
};
