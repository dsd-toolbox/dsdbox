'use strict';
// The Results page as HTML text: the runs that are kept, one run in full, and the words for times.
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.resultsUi = api;
})(typeof window !== 'undefined' ? window : this, function () {
  const KIND = { analyse: 'Measure', convert: 'Convert', upsample: 'Upsample', disc_iso: 'Copy a disc', disc_ps3: 'Copy a disc (PS3)', measure: 'Measure' };
  const OUTCOME = { done: 'Done', failed: 'Failed', cancelled: 'Cancelled' };
  const base = p => String(p).split(/[\\/]/).pop();
  const title = r => r.name || r.result.name;
  const some = (n, one, more) => `${n} ${n === 1 ? one : more}`;

  // How long something took: "12 seconds", "3 min 5 s", "2 h 10 min".
  function took(ms) {
    const s = Math.round(ms / 1000);
    if (s < 1) return 'less than a second';
    if (s < 60) return some(s, 'second', 'seconds');
    const m = Math.floor(s / 60);
    if (m < 60) return s % 60 ? `${m} min ${s % 60} s` : `${m} min`;
    return m % 60 ? `${Math.floor(m / 60)} h ${m % 60} min` : `${Math.floor(m / 60)} h`;
  }
  // An estimate, so no more exact than it is.
  function about(seconds) {
    if (seconds < 60) return 'less than a minute';
    const m = Math.round(seconds / 60);
    if (m < 60) return `about ${some(m, 'minute', 'minutes')}`;
    const h = Math.floor(m / 60), rest = Math.round(m % 60 / 10) * 10;
    if (rest === 60) return `about ${some(h + 1, 'hour', 'hours')}`;
    return rest ? `about ${h} h ${rest} min` : `about ${some(h, 'hour', 'hours')}`;
  }
  const when = r => new Date(r.ended * 1000).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
  const why = r => (r.result.outcome === 'failed' ? r.result.error || r.result.detail : r.result.detail) || '';

  function resultsPage({ list, error, busy, now }, esc) {
    const head = '<h1>Results</h1><p class="sub">Every finished job, kept until you remove it.</p>';
    if (error) return `${head}<div class="card"><p class="bad" role="alert">The saved runs could not be loaded: ${esc(error)}</p></div>`;
    if (!list) return `${head}<div class="card"><p class="muted">Loading…</p></div>`;
    const row = r => `<tr><td class="run"><button class="linkbtn" id="run${esc(r.id)}" data-run="${esc(r.id)}" title="${esc(r.result.input)}">${esc(title(r))}</button>${r.name ? `<br><span class="muted">${esc(r.result.name)}</span>` : ''}</td>
      <td>${esc(KIND[r.result.kind] || r.result.kind)}</td><td>${esc(r.result.preset)}</td><td>${esc(when(r))}</td><td>${took(r.result.duration_ms)}</td>
      <td><span class="state ${esc(r.result.outcome)}" title="${esc(why(r))}">${OUTCOME[r.result.outcome] || ''}</span></td>
      <td class="acts"><button class="btn small" id="ropen${esc(r.id)}" data-openrun="${esc(r.id)}" aria-label="Open folder for ${esc(title(r))}">Open folder</button> <button class="btn small" id="ragain${esc(r.id)}" data-again="${esc(r.id)}" ${busy ? 'disabled' : ''} aria-label="Run again: ${esc(title(r))}">Run again</button></td></tr>`;
    const choice = n => `<option value="${n}" ${n === list.keep ? 'selected' : ''}>${n ? `The last ${n}` : 'All of them'}</option>`;
    const over = list.over ? `<div class="row" id="over" role="status"><span class="warn">${esc(list.over_text)} Name a run to keep it for good.</span><button class="btn small" id="trim">Remove the ${list.over === 1 ? 'oldest run' : `${list.over} oldest runs`}…</button></div>` : '';
    return `${head}
      <div class="card top"><div class="row"><label class="f">Runs to keep<select id="keep">${list.choices.map(choice).join('')}</select></label><span class="muted">Runs you name are always kept and do not count.</span></div>${over}
      ${list.problem ? `<p class="warn" role="alert">${esc(list.problem)}</p>` : ''}</div>
      <p class="muted" id="running" role="status">${esc(now)}</p>
      <div class="card grow"><div class="list" id="runs">${list.runs.length ? `<table><thead><tr><th>Run</th><th>Job</th><th>Settings</th><th>Finished</th><th>Took</th><th>Outcome</th><th><span class="sr">Actions</span></th></tr></thead><tbody>${list.runs.map(row).join('')}</tbody></table>`
      : '<div class="empty">Nothing yet. When a job finishes, it shows up here: what it did, how long it took and where the files are.</div>'}</div></div>`;
  }

  const LOW_PASS = { auto: 'recommended', low: 'flat to 30 kHz', standard: 'flat to 40 kHz', wide: 'flat to 80 kHz' };
  const EXISTING = { skip: 'left alone', replace: 'replaced', keep_both: 'kept, the new file gets a number' };
  const AREA = { stereo: 'Stereo', multichannel: 'Multichannel', both: 'Both' };
  // The settings of a run, as [name, value]; what a spec does not have is left out.
  function settings(s) {
    const db = v => `${v > 0 ? '+' : ''}${v} dB`;
    const yes = v => (v ? 'Yes' : 'No');
    return [
      ['PCM rate', s.rate_hz && `${s.rate_hz / 1000} kHz`], ['DSD rate', s.mult && `DSD${s.mult}`],
      ['Format', s.format ? { ogg_flac: 'Ogg FLAC' }[s.format] || s.format.toUpperCase() : s.container && s.container.toUpperCase()],
      ['Bits', s.bits], ['Cutoff', s.low_pass && (LOW_PASS[s.low_pass] || s.low_pass)], ['Gain', s.gain_db !== undefined && db(s.gain_db)],
      ['Noise shaping', s.order && `order ${s.order}`], ['Area', s.area && (AREA[s.area] || s.area)],
      ['Tracks', s.tracks && (s.tracks.length ? s.tracks.join(', ') : 'all')],
      ['Names and cover looked up', s.lookup !== undefined && yes(s.lookup)], ['Spectrum', s.spectrum !== undefined && yes(s.spectrum)],
      ['Files already there', s.existing && (EXISTING[s.existing] || s.existing)],
    ].filter(([, v]) => v !== undefined && v !== null && v !== false && v !== 0 && v !== '');
  }

  // One run, in the dialog: the name can be changed, everything else is for reading.
  function runDetails(r, busy, esc) {
    const res = r.result;
    const files = res.outputs.slice(0, 20).map(f => `<li title="${esc(f)}">${esc(base(f))}</li>`).join('') + (res.outputs.length > 20 ? `<li>and ${res.outputs.length - 20} more</li>` : '');
    const kv = (k, v) => `<dt>${esc(k)}</dt><dd>${v}</dd>`;
    return `<h2 id="run-t">${esc(title(r))}</h2>
      <div class="row"><label class="f" for="run-name">Name<input type="text" id="run-name" maxlength="80" value="${esc(r.name)}" placeholder="Give this run a name"></label><button class="btn" id="run-save" style="align-self:flex-end">Save name</button></div>
      <dl class="kv" id="run-info">${kv('Job', esc(KIND[res.kind] || res.kind))}${kv('Input', esc(res.input))}
        ${kv('Outcome', `<span class="state ${esc(res.outcome)}">${OUTCOME[res.outcome] || ''}</span>${why(r) ? `<br>${esc(why(r))}` : ''}`)}
        ${kv('Finished', `${esc(when(r))}, took ${took(res.duration_ms)}`)}${kv('Folder', esc(res.out_dir))}
        ${files ? kv('Files', `<ul>${files}</ul>`) : ''}${settings(r.spec).map(([k, v]) => kv(k, esc(v))).join('')}</dl>
      <div class="row"><button class="btn" id="run-open">Open folder</button><button class="btn" id="run-again" ${busy ? 'disabled' : ''}>Run again</button>
        ${res.kind === 'analyse' && res.outcome === 'done' ? '<button class="btn" id="run-show">Show the result</button>' : ''}<span class="spacer"></span>
        <button class="btn" id="run-delete">Remove from the list…</button><button class="btn primary" id="run-close">Close</button></div>`;
  }
  return { took, about, title, resultsPage, runDetails, settings };
});
