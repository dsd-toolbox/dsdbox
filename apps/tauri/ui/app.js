// dsdbox. GPL-3.0-or-later. The engines are the core's; this file only shows them.
const shell = window.shell;
const $ = (s, r = document) => r.querySelector(s);
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const base = p => p.split(/[\\/]/).pop();
const fmtSize = n => n >= 1e9 ? (n / 1e9).toFixed(1) + ' GB' : n > 1e6 ? (n / 1e6).toFixed(1) + ' MB' : Math.round(n / 1e3) + ' kB';

const ICONS = {
  Measure: '<path d="M3 17l5-5 4 4 8-9"/><path d="M3 21h18"/>',
  Convert: '<path d="M4 8h13l-3-3M20 16H7l3 3"/>',
  Upsample: '<path d="M4 20V10M10 20V4M16 20v-7M22 20V8"/>',
  'Copy a disc': '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>',
  Library: '<path d="M4 4v16M8 4v16M12 4v16M16 5l4 15"/>',
  Results: '<path d="M5 4h14v16H5zM9 9h6M9 13h6M9 17h3"/>',
};
const PAGES = ['Copy a disc', 'Convert', 'Upsample', 'Measure', 'Library'];
// Results sits alone at the bottom of the sidebar, so it does not compete with the main functions.
const BOTTOM = ['Results'];
const CONVERT_PRESETS = [];
for (const [fmt, label] of [['wav', 'WAV'], ['flac', 'FLAC'], ['ogg_flac', 'Ogg FLAC'], ['aiff', 'AIFF'], ['alac', 'ALAC (m4a)']])
  for (const [hz, khz] of [[88200, '88.2'], [176400, '176.4'], [352800, '352.8']])
    for (const bits of fmt === 'alac' ? [16] : [24, 16]) {
      const ok = true;
      CONVERT_PRESETS.push([`${label} ${bits}-bit / ${khz} kHz`, ok, ok ? '' : 'FLAC output is limited to 88.2 kHz', { rate_hz: hz, format: fmt, bits }]);
    }
// What each choice is for, in words; shown under the preset.
const FORMAT_WORDS = {
  wav: 'WAV: uncompressed, no title or cover.', flac: 'FLAC: smaller than WAV with the same sound; keeps title, artist, album and cover.',
  ogg_flac: 'Ogg FLAC (.oga): FLAC in an Ogg container, for players that ask for it; keeps title, artist, album and cover.',
  aiff: 'AIFF: uncompressed, no title or cover.', alac: 'ALAC: for Apple players; keeps title, artist and album.',
};
const RATE_WORDS = {
  88200: '88.2 kHz: the smallest files.', 176400: '176.4 kHz: twice the size; check that your player takes this rate.',
  352800: '352.8 kHz: four times the size; check that your player takes this rate.',
};
const convertWords = v => `${FORMAT_WORDS[v.format]} ${RATE_WORDS[v.rate_hz]}${v.bits === 16 ? ' 16-bit output is dithered.' : ''}`;
// The Upsample page: a preset is a kind of output and a rate; the settings below it belong to the kind.
const UPSAMPLE_PRESETS = [
  ...[['DSD64 (PCM input only)', 64], ['DSD128', 128], ['DSD256', 256], ['DSD512', 512], ['DSD1024', 1024]].map(([n, mult]) => [n, true, '', { to: 'dsd', mult }]),
  ...[['PCM 88.2 kHz', 88200], ['PCM 176.4 kHz', 176400], ['PCM 352.8 kHz', 352800]].map(([n, rate_hz]) => [n, true, '', { to: 'pcm', rate_hz }]),
];
// Closed lists, [value, words, offered for this preset]. The core refuses anything else.
const all = () => true;
const UPSAMPLE_CHOICES = {
  dsd: {
    format: ['Format', [['dsf', 'DSF (keeps tags)', all], ['dff', 'DFF (no tags)', all]]],
    order: ['Noise shaping', [[5, 'Order 5: widest safety margin', all], [6, 'Order 6: recommended', all], [7, 'Order 7: lower noise, less margin', all], [8, 'Order 8: lowest noise, least margin', v => v.mult !== 128]]],
    low_pass: ['Cutoff (DSD64 input)', [['auto', 'Recommended: flat to 30 kHz, gentle', all], ['low', 'Flat to 30 kHz, steep', all], ['standard', 'Flat to 40 kHz', all], ['wide', 'Flat to 80 kHz, keeps more DSD noise', all]]],
    gain_db: ['Gain', [[-6, '-6 dB: recommended, headroom for peaks', all], [-3, '-3 dB: louder', all], [0, '0 dB: loudest, peaks may be limited', all]]],
  },
  pcm: {
    format: ['Format', [['flac', 'FLAC (keeps DSF tags)', all], ['wav', 'WAV (no tags)', all]]],
    low_pass: ['Cutoff', [['auto', 'Recommended: flat to 40 kHz', all], ['low', 'Flat to 30 kHz', all], ['wide', 'Flat to 80 kHz, keeps more DSD noise', v => v.rate_hz !== 88200]]],
    gain_db: ['Gain', [[0, '0 dB: recommended, same level', all], [3, '+3 dB: louder', all], [6, '+6 dB: loudest, peaks may be clipped', all]]],
  },
};
const upsampleTo = q => presetVal(UPSAMPLE_PRESETS, q.preset);
function upsampleSpec(q, f) {
  const v = upsampleTo(q), s = q.set[v.to];
  const common = { input: f.path, out_dir: st.outDir, low_pass: s.low_pass, gain_db: s.gain_db };
  return v.to === 'dsd'
    ? { kind: 'upsample', ...common, mult: v.mult, container: s.format, order: s.order }
    : { kind: 'convert', ...common, rate_hz: v.rate_hz, format: s.format, bits: 24 };
}
// "~/Music/dsdbox" (or an existing "~/Music/DSD Toolbox"), shortened from the left when long; the full path is the tooltip.
let HOME = '';
function shortPath(p) {
  if (!p) return 'Not chosen (default used)';
  let t = HOME && p.startsWith(HOME) ? '~' + p.slice(HOME.length) : p;
  if (t.length > 44) t = '…' + t.slice(-43);
  return t;
}
const saveTo = canOpen => `<span class="saveto">Save to: <span class="path" title="${esc(st.outDir)}">${esc(shortPath(st.outDir))}</span><button class="btn small" id="outbtn">Change…</button>${canOpen ? '<button class="linkbtn" id="openout">Open</button>' : ''}</span>`;
const LATER = 'Coming in a later beta';

const st = {
  page: 'Convert', results: [], jobs: {},
  // The Copy a disc page as the app model (crates/app) shows it; the output folder in it is every page's.
  copy: null,
  get outDir() { return this.copy ? this.copy.out_dir : ''; },
  library: null, // the Library page as the app model shows it
  addr: {}, // the PS3 address being typed: { host, port }
  runs: { list: null, error: '', busy: false, asked: 0 },
  convert: { files: [], preset: CONVERT_PRESETS[0][0] },
  upsample: { files: [], preset: 'DSD128', est: null, estKey: '', set: { dsd: { format: 'dsf', order: 6, low_pass: 'auto', gain_db: -6 }, pcm: { format: 'flac', low_pass: 'auto', gain_db: 0 } } },
  measure: { status: null, file: '', spectrum: true, jobId: null, kept: null, found: null, findError: '', finding: false, helpOpen: false, added: null, adding: false, addError: '', addKind: '', checks: {} },
};

function toast(msg) { const t = $('#toast'); t.textContent = msg; t.classList.add('show'); setTimeout(() => t.classList.remove('show'), 3500); }
const openFolderAction = window.openFolderUi.createOpenFolderHandler({
  showFolder: path => shell.showFolder(path),
  copyText: text => shell.copyText(text),
  ui: {
    banner: $('#open-err'),
    message: $('#open-err-msg'),
    path: $('#open-err-path'),
    copyBtn: $('#open-err-copy'),
    dismissBtn: $('#open-err-dismiss'),
  },
  notify: toast,
});
const openFolder = (path, show) => openFolderAction.open(path, show);

// ---- navigation
function buildNav() {
  $('#nav').innerHTML = PAGES.map((p, i) => `<li><button data-p="${p}" aria-keyshortcuts="Alt+${i + 1}"><svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[p]}</svg>${p}</button></li>`).join('');
  $('#navb').innerHTML = BOTTOM.map(p => `<li><button data-p="${p}"><svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[p]}</svg>${p}<span class="badge" id="badge" hidden></span></button></li>`).join('');
  for (const id of ['#nav', '#navb']) $(id).addEventListener('click', e => { const b = e.target.closest('button'); if (b) go(b.dataset.p); });
}
function updateBadge() {
  const b = $('#badge'); if (!b) return;
  b.hidden = !st.unseen; b.textContent = st.unseen;
  b.setAttribute('aria-label', `${st.unseen} new`);
}
function go(p) {
  st.page = p;
  if (p === 'Results') { st.unseen = 0; loadRuns(); }
  updateBadge();
  if (p === 'Measure' && !st.measure.found) findConverters();
  if (p === 'Measure') changeAdded();
  if (p === 'Library') shell.libraryDispatch({ type: 'open' }).catch(e => toast(String(e)));
  document.querySelectorAll('#nav button, #navb button').forEach(b => b.dataset.p === p ? b.setAttribute('aria-current', 'page') : b.removeAttribute('aria-current'));
  render();
}
// Add files and Choose output folder are also in the File menu (macOS); elsewhere these shortcuts are all there is.
async function addFilesHere() {
  if (st.page === 'Copy a disc') { const s = await shell.openIso(); if (s) await loadIso(s); return; }
  if (st.page !== 'Upsample') go('Convert');
  await pickFiles(activeList());
}
// ---- quit, the log file, and the page for a backend that has stopped
const unfinished = () => Object.values(st.jobs).some(j => j.state === 'queued' || j.state === 'running');
async function quit() {
  const d = $('#quit');
  if (d.open) return;
  if (!st.stopped && unfinished()) {
    d.returnValue = '';
    d.showModal();
    await new Promise(r => d.addEventListener('close', r, { once: true }));
    if (d.returnValue !== 'quit') return;
  }
  await shell.quit();
}
const showLog = () => shell.showLog().catch(e => toast(String(e)));
// The rest of the window is made inert: nothing behind it would answer.
function stopped(why) {
  if (st.stopped) return;
  st.stopped = true;
  document.querySelectorAll('dialog[open]').forEach(d => d.close());
  $('.sidebar').inert = true;
  const main = $('#main');
  main.className = 'scrolls';
  main.innerHTML = `<h1>dsdbox has stopped working</h1><p class="sub">Jobs that were running are not finished. Quit and start the app again.</p>${why ? `<p>${esc(why)}</p>` : ''}<p class="row"><button class="btn primary" id="stopquit">Quit</button><button class="btn" id="stoplog">Show the log file</button></p><p class="muted">If Quit does nothing, close the window.</p>`;
  $('#stopquit').onclick = () => shell.quit();
  $('#stoplog').onclick = showLog;
  $('#stopquit').focus();
}
document.addEventListener('keydown', e => {
  if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'q') { quit(); e.preventDefault(); return; }
  if (st.stopped) return;
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'o' && !e.altKey) { e.shiftKey ? pickOut() : addFilesHere(); e.preventDefault(); return; }
  if (e.altKey && e.key >= '1' && e.key <= String(PAGES.length)) { go(PAGES[+e.key - 1]); e.preventDefault(); }
});

// ---- dialogs
const EXTS = { Convert: ['dsf', 'dff'], Measure: ['dsf', 'dff', 'wav', 'flac', 'oga', 'aif', 'aiff', 'm4a'], Upsample: ['dsf', 'dff', 'wav', 'flac', 'aif', 'aiff', 'm4a', 'mp3', 'aac', 'ogg'] };
async function pickFiles(q) {
  const sel = await shell.openFiles(q === st.upsample ? EXTS.Upsample : EXTS.Convert);
  if (sel.length) await addFiles(q, sel);
}
async function pickOut() {
  const d = await shell.openFolder(st.outDir);
  if (d) await send({ type: 'set_out_dir', data: d });
}
async function addFiles(q, paths) {
  const exts = q === st.upsample ? EXTS.Upsample : EXTS.Convert;
  const re = new RegExp('\\.(' + exts.join('|') + ')$', 'i');
  for (const p of paths) {
    if (!re.test(p) || q.files.some(f => f.path === p)) continue;
    q.files.push({ path: p, name: base(p), size: await shell.fileSize(p), jobId: null });
  }
  render();
  if (q === st.convert) await refreshCheck(q, 'Convert');
}
function activeList() { return st.page === 'Upsample' ? st.upsample : st.convert; }

// ---- queue (the engine is the core's; this only shows it)
const jobOf = f => f.jobId && st.jobs[f.jobId];
const fstate = f => (jobOf(f) ? jobOf(f).state : 'queued');
const fpct = f => (jobOf(f) ? jobOf(f).pct : 0);
const busy = q => q.files.some(f => ['queued', 'running'].includes(fstate(f)) && f.jobId);
const presetVal = (list, name) => (list.find(p => p[0] === name) || list[0])[3];

// Files that are already there are never overwritten unless the user says so.
function askExisting(c) {
  return new Promise(resolve => {
    const dlg = $('#exists');
    const one = c.total === 1;
    $('#exists-msg').textContent = `${c.existing} of ${c.total} ${one ? 'file' : 'files'} already ${c.existing === 1 ? 'exists' : 'exist'} in ${c.folder}.`;
    dlg.returnValue = '';
    dlg.onclose = () => resolve(dlg.returnValue || null);
    dlg.showModal();
  });
}
// Returns the choice for the specs ('skip', 'replace', 'keep_both'), or null when the user cancels.
async function chooseExisting(specs) {
  let chk;
  try { chk = await shell.checkExisting(specs); } catch (e) { toast(String(e)); return null; }
  if (!chk.existing) return 'skip';
  return askExisting(chk);
}
const summaryText = s => `${s.written} written, ${s.skipped} skipped (already there), ${s.replaced} replaced, ${s.failed} failed`;
const resOf = f => f.jobId && st.results.find(r => r.id === f.jobId);

// ---- what the waiting files will take (Upsample page)
const fmtLong = window.resultsUi.about;
const freshOf = q => q.files.filter(f => !f.jobId);
// Asks the core for the figures when the files, the settings or the folder changed. Files that exist are counted
// as if they were replaced; Start asks again with the user's choice.
async function refreshEstimate(q) {
  const specs = freshOf(q).map(f => ({ ...upsampleSpec(q, f), existing: 'replace' }));
  const key = JSON.stringify(specs) + st.results.length;
  if (key === q.estKey) return;
  q.estKey = key;
  let est = null;
  if (specs.length) try { est = await shell.estimate(specs); } catch (e) { est = null; }
  if (key !== q.estKey) return;  // changed again meanwhile
  q.est = est;
  if (st.page === 'Upsample') render();
}
function estimateLine(q) {
  const e = q.est;
  if (!e || !freshOf(q).length) return '';
  const unknown = e.files.filter(f => !f.known).length;
  const parts = [`Estimated output: ${fmtSize(e.bytes)}, ${fmtLong(e.seconds)}`];
  if (e.free !== null) parts.push(`${fmtSize(e.free)} free`);
  if (unknown) parts.push(`${unknown} ${unknown === 1 ? 'file' : 'files'} of unknown length not counted`);
  const warn = !e.fits ? 'This does not fit on the disk. Choose another folder, a lower rate or fewer files.'
    : e.large ? 'This is more than 20 GB.' : '';
  return `<p class="muted" role="status" style="margin:8px 0 0">${esc(parts.join('; '))}.${warn ? ` <strong class="${e.fits ? 'warn' : 'bad'}">${warn}</strong>` : ''}</p>`;
}
function upsampleSettings(q) {
  const v = upsampleTo(q), s = q.set[v.to];
  return Object.entries(UPSAMPLE_CHOICES[v.to]).map(([key, [label, list]]) => {
    const offered = list.filter(c => c[2](v));
    if (!offered.some(c => c[0] === s[key])) s[key] = key === 'order' ? 6 : offered[0][0];
    return `<label class="f">${label}<select class="set" id="set-${key}" data-key="${key}">${offered.map(c => `<option value="${c[0]}" ${c[0] === s[key] ? 'selected' : ''}>${esc(c[1])}</option>`).join('')}</select></label>`;
  }).join('');
}
function wireUpsample(q) {
  wireQueue(q, 'Upsample');
  document.querySelectorAll('select.set').forEach(el => el.onchange = () => {
    const v = upsampleTo(q);
    q.set[v.to][el.dataset.key] = UPSAMPLE_CHOICES[v.to][el.dataset.key][1].find(c => String(c[0]) === el.value)[0];
    render();
  });
  refreshEstimate(q);
}
// A finished row of the Upsample page: what the limiter did.
function limiterCounts(f) {
  const r = resOf(f), d = r && r.outcome === 'done' && r.data;
  if (!d || d.clipped === undefined || !r.outputs.length) return '';
  const counts = [d.limited === undefined ? '' : `${d.limited} limited`, `${d.clipped} clipped`].filter(Boolean).join(', ');
  return `<span class="muted" title="Samples that were too loud: limited before the conversion, or clipped in it. If there are many, choose a lower gain.">${counts}</span>`;
}

// The jobs for the files that have not been started.
function freshSpecs(q, kind) {
  return freshOf(q).map(f => kind === 'Convert'
    ? { kind: 'convert', input: f.path, out_dir: st.outDir, ...presetVal(CONVERT_PRESETS, q.preset) }
    : upsampleSpec(q, f));
}
// Convert page: disk space and time for those jobs, in the core's words. Asked again whenever the answer may have changed; only
// the newest answer counts.
async function refreshCheck(q, kind) {
  const n = q.checkNo = (q.checkNo || 0) + 1;
  const specs = freshSpecs(q, kind);
  let c = null;
  if (specs.length) { try { c = await shell.checkStart(specs); } catch (e) { console.warn(e); } }
  if (n !== q.checkNo) return;
  q.check = c;
  showCheck(q);
}
function showCheck(q) {
  const el = $('#space');
  if (!el || activeList() !== q) return;
  el.textContent = q.check ? q.check.text : '';
  el.classList.toggle('warn', !!q.check && !q.check.enough);
}

async function startQueue(q, kind) {
  const fresh = freshOf(q);
  const specs = freshSpecs(q, kind);
  q.checking = true; render();
  const choice = await chooseExisting(specs);
  if (choice && kind === 'Upsample') {
    // refuse what does not fit, now that it is known which files are written
    let est = null;
    try { est = await shell.estimate(specs.map(s => ({ ...s, existing: choice }))); } catch (e) { /* the core checks each file again */ }
    if (est && !est.fits) { q.checking = false; toast(`Not enough disk space: about ${fmtSize(est.bytes)} needed, ${fmtSize(est.free)} free.`); render(); return; }
  }
  q.checking = false;
  if (!choice) { render(); return; }
  for (let i = 0; i < fresh.length; i++) fresh[i].jobId = await shell.submit({ ...specs[i], existing: choice });
  q.checkNo = (q.checkNo || 0) + 1; q.check = null;
  render();
}
async function cancelQueue(q) {
  for (const f of q.files) if (f.jobId && ['queued', 'running'].includes(fstate(f))) await shell.cancel(f.jobId);
}
// Failed and cancelled files run again, in the folder that is chosen now: a full disk is a reason to pick another.
async function retryQueue(q) {
  const again = q.files.filter(f => f.jobId && ['failed', 'cancelled'].includes(fstate(f)));
  const moved = again.filter(f => jobOf(f).spec.out_dir !== st.outDir);
  let specs = moved.map(f => ({ ...jobOf(f).spec, out_dir: st.outDir }));
  if (moved.length) {
    // what the user chose about existing files was about the other folder
    const existing = await chooseExisting(specs);
    if (!existing) return;
    specs = specs.map(s => ({ ...s, existing }));
  }
  for (const f of again) {
    const i = moved.indexOf(f), old = f.jobId;
    const n = i < 0 ? await shell.retry(old) : await shell.submit(specs[i]);
    if (n) f.jobId = n;
    if (i >= 0) await shell.removeJob(old);
  }
  render();
}
function updateRows(q) {
  q.files.forEach((f, i) => {
    const r = document.getElementById('row' + i); if (!r) return;
    const p = $('progress', r); if (p) { p.value = fpct(f); p.setAttribute('aria-label', `Progress ${Math.round(fpct(f))}%`); }
    const s = $('.state', r); s.textContent = stateText(f); s.className = 'state ' + fstate(f);
    r.title = jobOf(f) && jobOf(f).message || '';
  });
  const now = $('#now'); if (now) now.textContent = nowText(q);
}
// The running file and its time left.
function nowText(q) {
  const f = q.files.find(x => x.jobId && fstate(x) === 'running');
  if (!f) return 'Waiting for another job to finish…';
  const j = jobOf(f);
  return `${j.message || f.name}${j.left ? `: ${j.left}` : ''}`;
}
// The one file a finished job wrote, or '' (skipped, failed, still running).
const madeBy = f => { const r = resOf(f); return r && r.outcome === 'done' && r.outputs && r.outputs.length === 1 ? r.outputs[0] : ''; };
async function measureResult(r) {
  const m = st.measure;
  m.file = r.outputs[0]; m.kept = null;
  // the spectrum of a DSD256 file needs too much memory for now
  if (/\.(dsf|dff)$/i.test(m.file)) m.spectrum = false;
  m.jobId = await shell.submit({ kind: 'analyse', input: m.file, out_dir: r.out_dir, spectrum: m.spectrum });
  go('Measure');
}
const stateText = f => {
  if (fstate(f) === 'running') return Math.round(fpct(f)) + '%';
  const r = resOf(f), s = r && r.data;
  if (fstate(f) === 'done' && s && s.skipped && !s.written && !s.replaced) return 'Skipped';
  return fstate(f)[0].toUpperCase() + fstate(f).slice(1);
};

function queueCard(q, kind, presets) {
  const up = kind === 'Upsample';
  // before a file starts, its row says what it will take
  const plan = f => {
    const e = up && q.est && !f.jobId && q.est.files[freshOf(q).indexOf(f)];
    return e && e.known ? `${q.preset}: ${fmtSize(e.bytes)}, ${fmtLong(e.seconds)}` : q.preset;
  };
  const rows = q.files.map((f, i) => `<li class="q" id="row${i}" title="${esc((jobOf(f) && jobOf(f).message) || '')}"><span class="name" title="${esc(f.path)}">${esc(f.name)}</span><span class="muted">${fmtSize(f.size)}</span><span class="muted">${esc(plan(f))}</span>${madeBy(f) ? `<span class="after">${up ? limiterCounts(f) : ''}<button class="btn small" data-measure="${i}" aria-label="Measure this result: ${esc(f.name)}">Measure this result</button></span>` : `<progress max="100" value="${fpct(f)}" aria-label="Progress ${Math.round(fpct(f))}%"></progress>`}<span class="state ${fstate(f)}">${stateText(f)}</span></li>`).join('');
  const has = s => q.files.some(f => f.jobId && fstate(f) === s);
  const fresh = q.files.some(f => !f.jobId);
  const note = kind === 'Convert' ? `${convertWords(presetVal(presets, q.preset))} Input must be DSD64.` : (upsampleTo(q).to === 'pcm' ? 'PCM output is 24-bit and needs a DSD64 input (DSF or DFF).' : 'DSD input goes to DSD128 and up; DSD64 output needs a PCM input (WAV, FLAC, AIFF, ALAC, MP3, AAC or Ogg Vorbis).');
  const rs = q.files.map(resOf).filter(Boolean);
  const sum = rs.reduce((a, r) => { const x = r.data; if (x && x.written !== undefined) { a.written += x.written; a.skipped += x.skipped; a.replaced += x.replaced; a.failed += x.failed; } else if (r.outcome === 'failed') a.failed++; return a; }, { written: 0, skipped: 0, replaced: 0, failed: 0 });
  const summary = rs.length && !busy(q) ? `<div class="row progline"><span class="summary" role="status">${esc(summaryText(sum))}</span><button class="btn small" id="openq">Open folder</button></div>` : '';
  const working = busy(q) ? `<div class="row progline"><span class="line" id="now">${esc(nowText(q))}</span></div>` : '';
  const bad = q.files.filter(f => f.jobId && fstate(f) === 'failed');
  const failures = bad.slice(0, 3).map(f => `<p class="warn">${esc(f.name)}: ${esc(jobOf(f).message)}</p>`).join('') + (bad.length > 3 ? `<p class="warn">and ${bad.length - 3} more; see Results.</p>` : '');
  const types = kind === 'Convert' ? 'DSF or DFF' : 'DSF, DFF, WAV, FLAC, AIFF, M4A, MP3, AAC or OGG';
  const empty = `<div class="cta"><button class="btn primary big" id="add">Add files…</button><p class="muted">or drop ${types} files here</p></div>`;
  return `
  <div class="card row top">
    <label class="f">Preset<select id="preset" aria-label="Preset">${presets.map(([n, en, tip]) => `<option ${en ? '' : 'disabled'} ${n === q.preset ? 'selected' : ''} ${tip ? `title="${esc(tip)}"` : ''}>${esc(n)}</option>`).join('')}</select></label>
    ${up ? upsampleSettings(q) : ''}
    <span class="spacer"></span>
    ${q.files.length ? '<button class="btn" id="add">Add more…</button>' : ''}
  </div>
  <div class="card grow">
    <div class="list ${q.files.length ? '' : 'drop'}" id="drop" role="group" ${q.files.length ? 'tabindex="0"' : ''} aria-label="Files to ${kind === 'Convert' ? 'convert' : 'upsample'}; drop files here">${q.files.length ? `<ul class="queue" aria-label="Queue">${rows}</ul>` : empty}</div>
    <p class="muted" style="margin:8px 0 0">${note}</p>
    ${up ? estimateLine(q) : `<p class="muted${q.check && !q.check.enough ? ' warn' : ''}" id="space" role="status">${esc(q.check ? q.check.text : '')}</p>`}
  </div>
  <div class="actions">
    <div class="row">
      <button class="btn primary" id="start" ${fresh && !q.checking ? '' : 'disabled'}>${q.checking ? 'Checking…' : 'Start'}</button>
      <button class="btn" id="cancel" ${busy(q) ? '' : 'disabled'}>Cancel</button>
      <button class="btn" id="retry" ${has('failed') || has('cancelled') ? '' : 'disabled'}>Retry</button>
      <button class="btn" id="clear" ${has('done') ? '' : 'disabled'}>Remove completed</button>
      <span class="spacer"></span>${saveTo(rs.length > 0)}
    </div>
    ${working}${failures}${summary}
  </div>`;
}
function wireQueue(q, kind) {
  $('#preset').onchange = e => { q.preset = e.target.value; render(); if (kind === 'Convert') refreshCheck(q, kind); };
  document.querySelectorAll('[data-measure]').forEach(b => b.onclick = () => measureResult(resOf(q.files[+b.dataset.measure])));
  $('#add').onclick = () => pickFiles(q);
  $('#outbtn').onclick = pickOut;
  if ($('#openout')) $('#openout').onclick = () => openFolder(st.outDir);
  $('#start').onclick = () => startQueue(q, kind);
  if ($('#openq')) $('#openq').onclick = () => { const r = q.files.map(resOf).filter(Boolean).pop(); openFolder(r ? r.out_dir : st.outDir); };
  $('#cancel').onclick = () => cancelQueue(q);
  $('#retry').onclick = () => retryQueue(q);
  $('#clear').onclick = async () => {
    for (const f of q.files) if (f.jobId && fstate(f) === 'done') await shell.removeJob(f.jobId);
    q.files = q.files.filter(f => !(f.jobId && fstate(f) === 'done')); render();
  };
}
function onJob(j) {
  st.jobs[j.id] = j;
  for (const q of [st.convert, st.upsample]) {
    if (!q.files.some(f => f.jobId === j.id)) continue;
    if (j.state === 'failed') toast(`${j.name}: ${j.message}`);
    if (j.state === 'done' && !busy(q)) shell.notify('dsdbox', `${q === st.convert ? 'Conversion' : 'Upsampling'} queue finished`).catch(() => {});
  }
  if (st.page === 'Convert' || st.page === 'Upsample') {
    const q = activeList(); updateRows(q);
    const prev = q._busy; q._busy = busy(q);
    if (prev !== q._busy || j.state !== 'running') render();
    if (prev && !q._busy && q === st.convert) refreshCheck(q, 'Convert');
  } else if (st.page === 'Measure' && st.measure.jobId === j.id) render();
  else if (st.page === 'Results' && $('#running')) $('#running').textContent = runningText();
}

// ---- pages
function spectrumSvg(sp) {
  const W = 640, H = 200, f = sp.f, lo = Math.log10(f[0]), hi = Math.log10(f[f.length - 1]);
  const all = sp.db.flat(), top = Math.ceil(Math.max(...all) / 10) * 10, bot = Math.max(top - 120, Math.floor(Math.min(...all) / 10) * 10);
  const x = v => (Math.log10(v) - lo) / (hi - lo) * W, y = v => (top - Math.max(v, bot)) / (top - bot) * H;
  const lines = sp.db.map((ch, i) => `<polyline fill="none" stroke="${i ? '#e08a2c' : 'var(--accent)'}" stroke-width="1.4" points="${ch.map((v, k) => x(f[k]).toFixed(1) + ',' + y(v).toFixed(1)).join(' ')}"/>`).join('');
  return `<svg viewBox="0 0 ${W} ${H + 20}" role="img" aria-label="Spectrum, ${bot} to ${top} dB, ${f[0].toFixed(0)} Hz to ${(f[f.length - 1] / 1000).toFixed(0)} kHz" style="width:100%;max-width:${W}px;margin-top:12px"><rect width="${W}" height="${H}" fill="none" stroke="currentColor" opacity=".25"/>${lines}<text x="2" y="${H + 14}" font-size="11" fill="currentColor">${f[0].toFixed(0)} Hz</text><text x="${W - 2}" y="${H + 14}" font-size="11" text-anchor="end" fill="currentColor">${(f[f.length - 1] / 1000).toFixed(0)} kHz (log)</text><text x="4" y="12" font-size="11" fill="currentColor">${top} dB</text><text x="4" y="${H - 4}" font-size="11" fill="currentColor">${bot} dB</text></svg>`;
}

// ---- Copy a disc: the app model (crates/app) decides and words everything; this side draws its view and sends intents
const send = intent => shell.dispatch(intent).catch(e => toast(String(e)));
async function loadIso(path) {
  go('Copy a disc');
  await send({ type: 'load_iso', data: path });
}
// The view without what a lookup and listening change.
const sameList = v => JSON.stringify({ ...v, disc: { ...v.disc, title: '', artist: '', cover: null, lookup: '', note: '', shown: v.disc.shown.map(a => ({ ...a, tracks: a.tracks.map(t => ({ ...t, play: !!t.play })) })) } });
function showCopy(v) {
  const old = st.copy;
  st.copy = v;
  if (st.stopped) return;
  const moved = !!old && old.out_dir !== v.out_dir;
  if (st.page === 'Copy a disc') {
    // Lookup news comes at any time: it must not close a list the user has just opened. Nor may a press on Play move the
    // tracks or the focus.
    if (old && old.disc && v.disc && sameList(old) === sameList(v)) {
      if (discHead(old.disc) !== discHead(v.disc)) $('#dischead').innerHTML = discHead(v.disc);
      drawPlay(v.disc);
    }
    else render();
  } else if (moved) render();
  if (moved) refreshCheck(st.convert, 'Convert');
  askCopy(v.prompt);
}
function showCopyProgress(p) {
  st.copy = { ...st.copy, progress: p };
  const el = $('#copyprog');
  if (el) el.innerHTML = copyProgress(p);
}
// The model's question, over whatever page is open. Esc and Cancel drop the copy.
function askCopy(p) {
  const dlg = $('#ask');
  if (!p) { if (dlg.open) dlg.close(); return; }
  if (dlg.open) return;
  $('#ask-t').textContent = p.title; $('#ask-msg').textContent = p.text; $('#ask-hint').textContent = p.hint;
  $('#ask-choices').innerHTML = `<button class="btn" value="">${esc(p.cancel)}</button>${p.choices.map(c => `<button class="btn ${c.selected ? 'primary' : ''}" value="${esc(c.value)}" ${c.selected ? 'autofocus' : ''}>${esc(c.label)}</button>`).join('')}`;
  dlg.returnValue = '';
  dlg.onclose = () => {
    if (st.stopped || !st.copy.prompt) return;
    send(dlg.returnValue ? { type: 'answer_existing', data: dlg.returnValue } : { type: 'cancel_copy' });
  };
  dlg.showModal();
}
const discHead = d => `${d.cover ? `<img class="cover" src="${esc(d.cover)}" alt="Cover art" width="72" height="72">` : ''}<div><strong>${esc(d.title)}</strong>${d.artist ? ` <span class="muted">· ${esc(d.artist)}</span>` : ''}
          <div class="muted" id="lkstatus" role="status" style="margin-top:2px">${esc([d.lookup, d.note].filter(Boolean).join(' '))}</div></div>`;
// Listening: the cells of a track, and what a press on its button sends. The model words the button; `label` is its accessible name.
const playId = (a, t) => `play-${a.area}-${t.number}`;
const playCells = (a, t) => t.play ? `<td class="p"><button class="btn small" id="${esc(playId(a, t))}"></button></td><td class="s muted" id="${esc(playId(a, t))}-s"></td>` : '';
const eachPlay = (d, f) => d.shown.forEach(a => a.tracks.forEach(t => { if (t.play) f(a, t, $('#' + playId(a, t))); }));
function drawPlay(d) {
  eachPlay(d, (a, t, b) => {
    b.textContent = `${t.play.playing ? '■' : '▶'} ${t.play.button}`;
    b.setAttribute('aria-label', t.play.label);
    b.disabled = !t.play.enabled;
    $(`#${playId(a, t)}-s`).textContent = t.play.status;
  });
}
function wirePlay(d) {
  eachPlay(d, (a, t, b) => b.onclick = () => {
    const now = st.copy.disc.shown.find(x => x.area === a.area).tracks.find(x => x.number === t.number).play;
    return send(now.playing ? { type: 'stop' } : { type: 'play', data: { area: a.area, track: t.number } });
  });
  drawPlay(d);
}
const copyProgress = p => `<progress max="100" ${p.pct === null ? '' : `value="${p.pct}"`} aria-label="Copy progress"></progress> <span class="state running">${esc(p.label)}</span><span class="muted line">${esc(p.message)}</span>`;
const options = choices => choices.map(c => `<option value="${esc(c.value)}" ${c.selected ? 'selected' : ''}>${esc(c.label)}</option>`).join('');

// The converters on this computer: looked for when the Measure page is opened first, and on "Check again".
async function findConverters() {
  const m = st.measure;
  if (m.finding) return;
  m.finding = true; m.findError = '';
  if (st.page === 'Measure') render();
  try { m.found = await shell.findConverters(); } catch (e) { m.findError = String(e); }
  m.finding = false;
  if (st.page === 'Measure') render();
}

// The converters the user added. `act` changes the list or starts a program; the list is read again after it, also when
// it was refused: the program may have changed.
async function changeAdded(act) {
  const m = st.measure;
  if (m.adding) return;
  m.adding = true; m.addError = '';
  if (act && st.page === 'Measure') render();
  if (act) try { await act(); } catch (e) { m.addError = String(e); }
  try { m.added = await shell.addedConverters(); } catch (e) { m.added = null; m.addError = String(e); }
  m.adding = false;
  if (st.page === 'Measure') render();
}
function onAdded(what, id) {
  const m = st.measure;
  const c = m.added.converters.find(x => x.id === id);
  if (!c) return;
  delete m.checks[id];
  if (what === 'remove') changeAdded(() => shell.removeConverter(id));
  else changeAdded(async () => {
    if (what === 'allow') await shell.allowConverter(id, c.sha256);
    m.checks[id] = await shell.checkConverter(id);
  });
}

// ---- the form of the Library page; crates/app/src/library.rs has the fields and checks them
const setLib = (field, value) => shell.libraryDispatch({ type: 'set', data: { field, value } }).catch(e => toast(String(e)));
function libField(f) {
  const id = 'lib-' + f.id, about = `aria-describedby="${id}-hint ${id}-error"`;
  const notes = `<p class="muted" id="${id}-hint">${esc(f.hint)}</p><p class="bad" id="${id}-error" role="alert"></p>`;
  if (f.kind === 'many') return `<fieldset id="${id}" ${about}><legend>${esc(f.label)}</legend><div class="row">${f.choices.map((c, i) => `<label class="row"><input type="checkbox" id="${id}-${i}"> ${esc(c.label)}</label>`).join('')}</div>${notes}</fieldset>`;
  const control = f.kind === 'one' ? `<select id="${id}" ${about}>${options(f.choices)}</select>` : `<input type="text" id="${id}" ${about} spellcheck="false" autocomplete="off">`;
  const pick = f.kind === 'folder' ? `<button class="btn" id="${id}-pick" aria-label="Choose: ${esc(f.label)}">Choose…</button>` : '';
  return `<div><label for="${id}">${esc(f.label)}</label><div class="row">${control}${pick}</div>${notes}</div>`;
}
// What can change while the fields stay the same.
function drawLibField(f) {
  const id = '#lib-' + f.id, control = $(id);
  if (f.kind === 'many') f.choices.forEach((c, i) => { $(`${id}-${i}`).checked = c.selected; });
  else { control.value = f.value; control.setAttribute('aria-invalid', String(!!f.error)); }
  control.disabled = f.disabled;
  if (f.kind === 'folder') $(id + '-pick').disabled = f.disabled;
  $(id + '-error').textContent = f.error;
}
function wireLibField(f) {
  const id = '#lib-' + f.id;
  if (f.kind === 'many') f.choices.forEach((c, i) => { $(`${id}-${i}`).onchange = () => setLib(f.id, f.choices.filter((_, k) => $(`${id}-${k}`).checked).map(x => x.value).join(',')); });
  else $(id).onchange = e => setLib(f.id, e.target.value);
  if (f.kind === 'folder') $(id + '-pick').onclick = async () => { const d = await shell.openFolder($(id).value || undefined); if (d) await setLib(f.id, d); };
  drawLibField(f);
}
// Mounting: the button is drawn once, the rest changes in place while sacdfs runs.
function drawMount(m) {
  $('#mountstatus').textContent = m.status;
  $('#mountstatus').classList.toggle('bad', m.failed);
  $('#mountnote').textContent = m.note;
  $('#mountbtn').textContent = m.button;
  $('#mountbtn').disabled = !m.can_press;
  const log = $('#mountlog'), text = m.log.join('\n');
  $('#mountlogbox').hidden = !text;
  if (log.textContent === text) return;
  const atEnd = log.scrollTop + log.clientHeight >= log.scrollHeight - 4;
  log.textContent = text;
  if (atEnd) log.scrollTop = log.scrollHeight;  // not while the user reads further up
}
function drawLogin(l) {
  const box = $('#loginbox');
  box.checked = l.on;
  box.disabled = !l.can_change;
  $('#loginnote').textContent = l.note;
  $('#loginerror').textContent = l.error;
}
// A field that was changed is redrawn in place: the click that ended the typing would otherwise miss its button.
function showLibrary(v) {
  const frame = x => JSON.stringify({ ...x, mount: !!x.mount, login: !!x.login, fields: x.fields.map(f => [f.id, f.kind, f.choices.map(c => c.value)]) });
  const same = st.library && frame(st.library) === frame(v);
  st.library = v;
  if (st.page !== 'Library') return;
  if (!same) { render(); return; }
  v.fields.forEach(drawLibField);
  if (v.mount) drawMount(v.mount);
  if (v.login) drawLogin(v.login);
}

const pages = {
  Library() {
    const v = st.library;
    const step = (s, i) => `<dt>${esc(s.text)}</dt><dd class="row"><code class="cmd">${esc(s.command)}</code><button class="btn small" id="libcopy${i}" data-copy="${i}" aria-label="Copy: ${esc(s.text)}">Copy</button></dd>`;
    return [`<h1>${esc(v.title)}</h1><p class="sub">${esc(v.subtitle)}</p>
    <div class="card"><div class="row"><h2 id="libstatus" role="status" style="margin:0;font-size:16px">${esc(v.status)}</h2><span class="spacer"></span>
      <button class="btn" id="libcheck" ${v.can_check ? '' : 'disabled'}>${esc(v.check_label)}</button></div>
      ${v.note ? `<p id="libnote" style="margin:8px 0 0">${esc(v.note)}</p>` : ''}${v.path ? `<p class="muted" id="libpath" style="margin:8px 0 0;overflow-wrap:anywhere">${esc(v.path)}</p>` : ''}</div>
    ${v.install.length ? `<div class="card" id="libinstall"><h2 style="margin:0 0 10px;font-size:16px">${esc(v.install_title)}</h2>
      <dl class="kv">${v.install.map(step).join('')}</dl><p class="muted" style="margin:10px 0 0">${esc(v.install_note)}</p></div>` : ''}
    ${v.fields.length ? `<div class="card form" id="libform">${v.fields.map(libField).join('')}</div>` : ''}
    ${v.mount ? `<div class="card" id="libmount"><div class="row"><div class="grow"><h2 id="mountstatus" role="status" style="margin:0;font-size:16px"></h2><p id="mountnote" style="margin:4px 0 0;overflow-wrap:anywhere"></p></div>
      <button class="btn primary" id="mountbtn"></button></div>
      <div id="mountlogbox"><h3 id="mountlogname" class="muted">Log of sacdfs</h3><pre class="log" id="mountlog" tabindex="0" role="region" aria-labelledby="mountlogname"></pre></div></div>` : ''}
    ${v.login ? `<div class="card" id="liblogin"><label class="row"><input type="checkbox" id="loginbox" aria-describedby="loginnote loginerror"> ${esc(v.login.label)}</label>
      <p class="muted" id="loginnote" style="margin:4px 0 0;overflow-wrap:anywhere"></p><p class="bad" id="loginerror" role="alert" style="margin:4px 0 0"></p></div>` : ''}`, () => {
      v.fields.forEach(wireLibField);
      if (v.mount) {
        $('#mountbtn').onclick = () => shell.libraryDispatch({ type: st.library.mount.running ? 'unmount' : 'mount' }).catch(e => toast(String(e)));
        drawMount(v.mount);
      }
      if (v.login) {
        // the box shows what is set, so it goes back until the model says otherwise
        $('#loginbox').onchange = e => { const on = e.target.checked; drawLogin(st.library.login); shell.libraryDispatch({ type: 'at_login', data: on }).catch(err => toast(String(err))); };
        drawLogin(v.login);
      }
      $('#libcheck').onclick = () => shell.libraryDispatch({ type: 'check_again' }).catch(e => toast(String(e)));
      document.querySelectorAll('[data-copy]').forEach(b => b.onclick = async () => {
        try { await shell.copyText(v.install[+b.dataset.copy].command); toast('Copied'); } catch (e) { toast('Could not copy. Select the text instead.'); }
      });
    }];
  },
  Convert() {
    const q = st.convert;
    return [`<h1>Convert</h1><p class="sub">Turn DSF and DFF files into PCM.</p>` + queueCard(q, 'Convert', CONVERT_PRESETS), () => wireQueue(q, 'Convert')];
  },
  Upsample() {
    const q = st.upsample;
    return [`<h1>Upsample</h1><p class="sub">Raise DSD or PCM files to a higher DSD rate, or turn DSD64 into high-rate PCM.</p>` + queueCard(q, 'Upsample', UPSAMPLE_PRESETS), () => wireUpsample(q)];
  },
  Measure() {
    const m = st.measure;
    const job = m.jobId && st.jobs[m.jobId];
    const res = m.kept || (m.jobId && st.results.find(r => r.id === m.jobId));
    const running = job && ['queued', 'running'].includes(job.state);
    const d = res && res.outcome === 'done' && res.data;
    const pcm = d && d.kind === 'pcm_file';
    const sacd = v => (v === undefined ? '' : ` (${Number(v).toFixed(2)} dB SACD)`);
    const full = pcm ? 'This is the quick check: levels and dynamic range. The full check reads a DSD bitstream, so it does not apply to a PCM file.'
      : d && d.file.rate >= 11289600 ? 'This is the quick check. The full check of files at DSD256 and above is not available in this version.' : '';
    const db = v => (v === null || v === undefined ? 'n/a' : Number(v).toFixed(2));
    const per = a => (a || []).map(db).join(' / ');
    let out = '';
    if (job && running) out = `<div class="card"><progress max="100" value="${job.pct}" aria-label="Analysis progress"></progress> <span class="state running">${Math.round(job.pct)}%</span><p class="muted" style="margin:6px 0 0">${esc(job.state === 'queued' ? 'Waiting for another job to finish…' : job.message)}</p></div>`;
    else if (job && job.state === 'failed') out = `<div class="card"><p style="color:var(--err)">${esc(job.message)}</p></div>`;
    else if (job && job.state === 'cancelled') out = '<div class="card"><p class="muted">Cancelled.</p></div>';
    else if (d) out = `<div class="card"><h2 style="margin-top:0;font-size:16px">${esc(d.name || res.name)}</h2>
      <dl class="kv"><dt>Format</dt><dd>${esc(d.file.format)}, ${pcm ? d.file.rate / 1000 + ' kHz' : (d.file.rate / 1e6).toFixed(4) + ' MHz'}, ${d.file.channels} ch, ${d.file.seconds} s</dd>
      <dt>Peak</dt><dd>${db(d.level_overall.peak_dbfs)} dBFS${sacd(d.level_overall.peak_db_sacd)}</dd>
      <dt>RMS</dt><dd>${db(d.level_overall.rms_dbfs)} dBFS${sacd(d.level_overall.rms_db_sacd)}</dd>
      <dt>Crest factor</dt><dd>${per((d.levels || []).map(l => l.crest_db))} dB (per channel)</dd>
      <dt>Dynamic range</dt><dd>${d.dr ? esc(typeof d.dr.dr === 'number' ? 'DR' + d.dr.dr : JSON.stringify(d.dr.dr)) : esc((d.not_run && d.not_run.dr) || 'n/a')}</dd>
      ${d.bands ? `<dt>Bitstream power</dt><dd>${d.bands.map(b => `${esc(b.band)}: ${per(b.db)} dB`).join('<br>')}</dd>` : ''}
      <dt>SHA-256</dt><dd><code style="word-break:break-all">${esc(d.sha256)}</code></dd></dl>
      ${d.spectrum ? spectrumSvg(d.spectrum) : ''}
      ${full ? `<p class="muted" style="margin:8px 0 0">${full}</p>` : ''}
      <p class="muted" style="margin:8px 0 0">Saved as ${esc(res.output)}</p></div>`;
    return [`<h1>Measure</h1><p class="sub">Check what a converter does to your files.</p>
    <div class="card row"><span class="path" style="max-width:60ch" title="${esc(m.file)}">${esc(m.file || 'No file chosen')}</span><button class="btn" id="mfile">Choose a file…</button>
      <label class="row" style="gap:6px"><input type="checkbox" id="mspec" ${m.spectrum ? 'checked' : ''}> Include the spectrum (DSF and DFF)</label>
      <span class="spacer"></span>${running ? '<button class="btn" id="mstop">Cancel</button>' : ''}<button class="btn primary" id="mrun" ${m.file && !running ? '' : 'disabled'}>Analyse</button></div>
    ${out}
    ${window.convertersUi.convertersCard(m, esc)}
    ${window.convertersUi.addedCard(m, esc)}
    <div class="card"><div class="empty">Measuring a converter (tone, noise, linearity, null test) is coming in a later beta.</div></div>`,
    () => {
      $('#mfile').onclick = async () => { const sel = await shell.openFiles(EXTS.Measure); if (sel.length) { m.file = sel[0]; m.jobId = null; m.kept = null; render(); } };
      $('#mspec').onchange = e => { m.spectrum = e.target.checked; };
      $('#mfind').onclick = findConverters;
      if ($('#akind')) $('#akind').onchange = e => { m.addKind = e.target.value; };
      if ($('#aadd')) $('#aadd').onclick = () => { const kind = $('#akind').value; changeAdded(() => shell.addConverter(kind)); };
      document.querySelectorAll('[data-added]').forEach(b => b.onclick = () => onAdded(b.dataset.added, +b.dataset.id));
      if ($('#mhelp')) $('#mhelp').ontoggle = e => { m.helpOpen = e.target.open; };
      if ($('#mstop')) $('#mstop').onclick = () => shell.cancel(m.jobId);
      $('#mrun').onclick = async () => { m.kept = null; m.jobId = await shell.submit({ kind: 'analyse', input: m.file, out_dir: st.outDir, spectrum: m.spectrum }); render(); };
    }];
  },
  'Copy a disc'() {
    const v = st.copy, d = v.disc, r = v.result;
    const iso = v.sources.some(s => s.selected && s.value === 'iso');
    const area = a => `<table class="tracks">${d.shown.length > 1 ? `<caption class="muted" style="text-align:left">${esc(a.name)}</caption>` : ''}<tbody>${a.tracks.map(t => `<tr><td class="n">${t.number}</td><td class="t">${esc(t.title)}</td><td class="d">${esc(t.length)}</td>${playCells(a, t)}</tr>`).join('')}</tbody><tfoot><tr><td></td><td class="t muted">${esc(a.count)}</td><td class="d">${esc(a.length)}</td>${a.tracks.some(t => t.play) ? '<td colspan="2"></td>' : ''}</tr></tfoot></table>`;
    const listing = d ? `<div class="card grow" style="background:var(--bg)">
          <div class="disc-head" id="dischead">${discHead(d)}</div>
          <div class="muted" style="margin:6px 0">${esc(d.areas)}${d.area_choices.length ? `<label class="f" style="display:inline-flex;margin-left:14px">Area <select id="area">${options(d.area_choices)}</select></label>` : ''}</div>
          ${d.shown.length ? `<div class="list" id="tracks" role="group" tabindex="0" aria-label="Tracks">${d.shown.map(area).join('')}</div>` : ''}</div>`
      : iso ? '<div class="card grow"><div class="list drop" id="drop"><div class="cta"><button class="btn primary big" id="isopick">Choose ISO…</button><p class="muted">or drop an SACD ISO here</p></div></div></div>'
        : v.failed ? '' : `<div class="card grow"><div class="empty">${esc(v.hint)}</div></div>`;
    // An error stands beside what was chosen; other hints of the PS3 side stand in place of the disc.
    const hint = v.failed ? `<p class="bad" id="hint" role="alert" style="margin:8px 0 0">${esc(v.hint)}</p>` : iso && v.loading ? `<p class="muted" id="hint" role="status" style="margin:8px 0 0">${esc(v.hint)}</p>` : '';
    const { host = v.host, port = v.port } = st.addr;
    const source = iso
      ? (v.iso_path ? `<div class="row"><span class="path" style="max-width:60ch" title="${esc(v.iso_path)}">${esc(v.iso_name)}</span>${d ? '<button class="btn" id="isopick">Choose another…</button>' : ''}</div>` : '')
      : `<div class="row"><label class="f">Address<input type="text" id="host" value="${esc(host)}" placeholder="PS3 address"></label><label class="f">Port<input type="number" id="port" value="${esc(port)}" style="min-width:90px;width:90px"></label><button class="btn primary" id="conn" style="align-self:flex-end" ${v.loading ? 'disabled' : ''}>${v.loading ? 'Connecting…' : 'Connect'}</button></div><p class="muted" style="margin:8px 0 0">${esc(v.ps3_note)}</p>`;
    const prog = v.progress ? copyProgress(v.progress)
      : r ? `<span class="state ${esc(r.state)}">${esc(r.label)}</span><span class="summary" role="status">${esc(r.text)}</span>${r.folder ? '<button class="btn small" id="opencopy">Open folder</button>' : ''}` : '';
    return [`<h1>${esc(v.title)}</h1><p class="sub">${esc(v.subtitle)}</p>
    <div class="card top"><div class="tabs" role="tablist">${v.sources.map(s => `<button class="tab" role="tab" data-t="${esc(s.value)}" aria-selected="${s.selected}">${esc(s.label)}</button>`).join('')}</div>${source}${hint}</div>
    ${listing}
    <div class="actions">
    <div class="row"><label class="f">Format<select id="fmt">${options(v.formats)}</select></label>
      <label class="row" style="gap:6px"><input type="checkbox" id="lookup" ${v.lookup ? 'checked' : ''}> ${esc(v.lookup_label)}</label></div>
    <div class="row"><button class="btn primary" id="copy" ${v.can_copy ? '' : 'disabled'}>Copy</button>${v.can_cancel ? '<button class="btn" id="stop">Cancel</button>' : ''}<span class="spacer"></span>${saveTo(!!r)}</div>
    ${prog ? `<div class="row progline" id="copyprog">${prog}</div>` : ''}</div>`,
    () => {
      document.querySelectorAll('.tab').forEach(t => t.onclick = () => send({ type: 'choose_source', data: t.dataset.t }));
      $('#fmt').onchange = e => send({ type: 'set_format', data: e.target.value });
      $('#lookup').onchange = e => send({ type: 'set_lookup', data: e.target.checked });
      if (d) wirePlay(d);
      if ($('#area')) $('#area').onchange = e => send({ type: 'set_area', data: e.target.value });
      $('#outbtn').onclick = pickOut;
      if ($('#openout')) $('#openout').onclick = () => openFolder(st.outDir);
      if ($('#opencopy')) $('#opencopy').onclick = () => openFolder(r.folder);
      if ($('#isopick')) $('#isopick').onclick = async () => { const s = await shell.openIso(); if (s) await loadIso(s); };
      if ($('#conn')) {
        // what is typed outlives a redraw
        $('#host').oninput = e => { st.addr.host = e.target.value; };
        $('#port').oninput = e => { st.addr.port = e.target.value; };
        $('#conn').onclick = () => { st.addr = {}; return send({ type: 'connect', data: { host: $('#host').value, port: $('#port').value } }); };
      }
      $('#copy').onclick = () => send({ type: 'copy' });
      if ($('#stop')) $('#stop').onclick = () => send({ type: 'cancel_copy' });
    }];
  },
  Results() {
    const v = st.runs;
    return [window.resultsUi.resultsPage({ ...v, now: runningText() }, esc), () => {
      if (!v.list) return;
      const by = name => id => v.list.runs.find(r => r.id === +id[name]);
      const wire = (sel, key, act) => document.querySelectorAll(sel).forEach(b => b.onclick = () => { const r = by(key)(b.dataset); if (r) act(r); });
      wire('[data-run]', 'run', showRun);
      wire('[data-openrun]', 'openrun', openRun);
      wire('[data-again]', 'again', runAgain);
      if ($('#keep')) $('#keep').onchange = e => changeRuns(() => shell.setKeepRuns(+e.target.value));
      if ($('#trim')) $('#trim').onclick = trimRuns;
    }];
  },
};

// ---- the kept runs
// The jobs that are not finished yet: they come into the list when they are.
function runningText() {
  const jobs = Object.values(st.jobs), j = jobs.find(x => x.state === 'running'), waiting = jobs.filter(x => x.state === 'queued').length;
  if (!j) return waiting ? `${waiting} waiting to start.` : '';
  return `Running now: ${j.name}, ${Math.round(j.pct)}%${j.left ? `, ${j.left}` : ''}.${waiting ? ` ${waiting} more waiting.` : ''}`;
}
// Asked again whenever the list may have changed; only the newest answer counts.
async function loadRuns() {
  const v = st.runs, n = ++v.asked;
  let list = null, error = '';
  try { list = await shell.runs(); } catch (e) { error = String(e); }
  if (n !== v.asked) return;
  v.list = list; v.error = error;
  showRuns();
}
// Draws the page again where the user had scrolled to.
function showRuns() {
  if (st.page !== 'Results') return;
  const at = $('#runs') ? $('#runs').scrollTop : 0;
  render();
  if ($('#runs')) $('#runs').scrollTop = at;
}
async function changeRuns(act) {
  try { await act(); } catch (e) { toast(String(e)); }
  await loadRuns();
}
const openRun = r => openFolder(r.result.out_dir, () => shell.openRunFolder(r.id));
// Asks before something goes away. True: yes.
function sure(title, text, yes) {
  return new Promise(resolve => {
    const dlg = $('#sure');
    $('#sure-t').textContent = title; $('#sure-msg').textContent = text; $('#sure-yes').textContent = yes;
    dlg.returnValue = '';
    dlg.onclose = () => resolve(dlg.returnValue === 'yes');
    dlg.showModal();
  });
}
async function trimRuns() {
  const n = st.runs.list.over;
  const what = n === 1 ? 'the oldest run' : `the ${n} oldest runs`;
  if (await sure(`Remove ${what}?`, `This takes ${what} without a name off the list. The files they made stay where they are.`, 'Remove')) await changeRuns(() => shell.removeOldRuns(n));
}
// The same settings again. Files that are there are asked about as for a new job.
async function runAgain(r) {
  const v = st.runs;
  if (v.busy) return;
  v.busy = true; showRuns();
  try {
    const existing = r.spec.kind === 'analyse' ? undefined : await chooseExisting([r.spec]);
    if (existing !== null) {
      await shell.submit(existing ? { ...r.spec, existing } : r.spec);
      toast(`Started again: ${window.resultsUi.title(r)}. It comes into this list when it has finished.`);
    }
  } catch (e) { toast(String(e)); }
  v.busy = false; showRuns();
}
function showRun(r) {
  const dlg = $('#run');
  $('#run-body').innerHTML = window.resultsUi.runDetails(r, st.runs.busy, esc);
  $('#run-close').onclick = () => dlg.close();
  $('#run-open').onclick = () => { dlg.close(); openRun(r); };  // an error would sit behind the dialog
  $('#run-again').onclick = () => { dlg.close(); runAgain(r); };
  const save = async () => { const name = $('#run-name').value; dlg.close(); await changeRuns(() => shell.renameRun(r.id, name)); };
  $('#run-save').onclick = save;
  $('#run-name').onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); save(); } };
  $('#run-delete').onclick = async () => {
    dlg.close();
    if (await sure(`Remove “${window.resultsUi.title(r)}”?`, 'This takes the run off the list. The files it made stay where they are.', 'Remove')) await changeRuns(() => shell.removeRun(r.id));
  };
  if ($('#run-show')) $('#run-show').onclick = async () => {
    dlg.close();
    try {
      const full = await shell.run(r.id);
      Object.assign(st.measure, { kept: full.result, jobId: null, file: full.result.input });
      go('Measure');
    } catch (e) { toast(String(e)); }
  };
  dlg.showModal();
}

// ---- first steps: shown once by itself, later from the sidebar
function firstSteps() {
  const dlg = $('#first');
  $('#first-dir').textContent = shortPath(st.outDir);
  document.querySelectorAll('[data-first]').forEach(b => b.onclick = () => { dlg.close(); go(b.dataset.first); });
  if (!dlg.open) dlg.showModal();
}

function render() {
  if (st.stopped) return;
  const [html, wire] = pages[st.page]();
  const main = $('#main');
  const keep = document.activeElement && document.activeElement.id;
  main.className = ['Measure', 'Library'].includes(st.page) ? 'scrolls' : '';
  main.innerHTML = html; wire();
  if (keep && document.getElementById(keep) && !document.getElementById(keep).disabled) document.getElementById(keep).focus();
}

// ---- boot
(async function () {
  buildNav();
  $('#quitbtn').onclick = quit;
  $('#logbtn').onclick = () => { $('#about').close(); showLog(); };  // an error toast would sit behind the dialog
  $('#firstbtn').onclick = firstSteps;
  shell.onStopped(() => stopped());
  await shell.onCopyView(showCopy);
  await shell.onCopyProgress(showCopyProgress);
  await shell.onNotice(toast);
  st.copy = await shell.copyView();
  await shell.onLibraryView(showLibrary);
  st.library = await shell.libraryView();
  HOME = (await shell.defaultOutput()).replace(/[\\/]Music[\\/](?:dsdbox|DSD Toolbox)$/, '');
  const about = $('#aboutbtn'); if (about) about.onclick = () => $('#about').showModal();
  const snap = await shell.snapshot();
  snap.jobs.forEach(j => st.jobs[j.id] = j); st.results = snap.results;
  st.measure.status = await shell.measureStatus();
  go(PAGES[0]);
  askCopy(st.copy.prompt);
  shell.onJob(onJob);
  shell.onResult(r => { st.results.push(r); if (st.page !== 'Results') { st.unseen = (st.unseen || 0) + 1; updateBadge(); } else loadRuns(); if (['Measure', 'Convert', 'Upsample'].includes(st.page)) render(); });
  // the file manager's "Open With": a file on the command line, or handed over by a second launch
  let opened = false;
  const openFile = async () => {
    // several files opened together are one start each: take all that wait
    for (let f; (f = await shell.takeOpenFile().catch(() => null));) {
      opened = true;
      $('#first').close();
      if (/\.iso$/i.test(f)) await loadIso(f).catch(e => toast(String(e)));
      else if (/\.(dsf|dff)$/i.test(f)) { go('Convert'); await addFiles(st.convert, [f]); }
      else toast('dsdbox opens disc images (.iso), DSF and DFF files this way.');
    }
  };
  await shell.onOpenFile(openFile);
  await openFile();
  shell.onRemoved(id => { delete st.jobs[id]; });
  shell.onDrop((type, paths) => {
    const el = $('#drop');
    if (type === 'over' && el) el.classList.add('over');
    else if (type === 'leave' && el) el.classList.remove('over');
    else if (type === 'drop') {
      if (el) el.classList.remove('over');
      if (st.page === 'Convert' || st.page === 'Upsample') addFiles(activeList(), paths);
      else if (st.page === 'Copy a disc') { const iso = paths.find(p => /\.iso$/i.test(p)); if (iso) loadIso(iso); }
    }
  });
  shell.onMenu(async id => {
    if (id === 'add') await addFilesHere();
    else if (id === 'out') pickOut();
    else if (id === 'about') $('#about').showModal();
  });
  const demo = await shell.demoFiles();
  if (demo.length) { await addFiles(st.convert, demo); await addFiles(st.upsample, demo); }
  // not in front of a file the user has just opened
  if (opened || demo.length) return;
  const kept = await shell.runs().catch(() => null);
  // when the list cannot be saved, neither can it be noted that the window was shown: it would come up at every start
  if (!opened && kept && !kept.welcomed && !kept.problem) { firstSteps(); shell.setWelcomed().catch(e => console.warn(e)); }
})().catch(e => stopped(String(e)));
