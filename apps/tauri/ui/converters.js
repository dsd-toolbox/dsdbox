'use strict';
// The two converter cards of the Measure page, as HTML text: those the core finds, and those the user added.
(function (root, factory) {
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.convertersUi = api;
})(typeof window !== 'undefined' ? window : this, function () {
  function convertersCard({ found, finding, findError, helpOpen }, esc) {
    const row = c => {
      const what = !c.installed ? `<span class="muted">${esc(c.problem || 'Not found')}</span>`
        : `${esc(c.version ? 'Version ' + c.version : 'Version unknown')}, ${c.reads_dsf === 'yes' ? 'reads DSF' : `<strong>${esc(c.problem || 'DSF check without an answer')}</strong>`}
          <br><span class="muted" style="overflow-wrap:anywhere">${esc(c.path)}</span>`;
      return `<dt>${esc(c.name)}</dt><dd>${what}</dd>`;
    };
    const help = found && found.help.length ? `<details id="mhelp" ${helpOpen ? 'open' : ''}><summary>How to install a converter</summary>
      <dl class="kv" style="margin-top:8px">${found.help.map(h => `<dt>${esc(h.text)}</dt><dd><code style="user-select:text">${esc(h.command)}</code></dd>`).join('')}</dl>
      <p class="muted" style="margin:8px 0 0">Then press Check again.</p></details>` : '';
    const body = findError ? `<p>Could not look for converters: ${esc(findError)}</p>`
      : found ? `<dl class="kv">${found.converters.map(row).join('')}</dl>${found.note ? `<p class="muted">${esc(found.note)}</p>` : ''}${help ? `<div style="margin-top:12px">${help}</div>` : ''}`
        : '<p class="muted">Looking…</p>';
    return `<div class="card"><div class="row"><h2 style="margin:0;font-size:16px">Converters on this computer</h2><span class="spacer"></span>
      <button class="btn" id="mfind" ${finding ? 'disabled' : ''}>${finding ? 'Checking…' : 'Check again'}</button></div><div style="margin-top:10px">${body}</div></div>`;
  }
  // The user allows a program here before it first runs, and again when it has changed.
  function addedCard({ added, adding, addError, addKind, checks }, esc) {
    const off = adding ? 'disabled' : '';
    const texts = {
      new: 'Not run yet. <strong>dsdbox did not check where this program comes from.</strong> It runs with your rights: it can read, change and send your files. Allow it only if you trust it.',
      changed: '<strong>This program has changed since you allowed it,</strong> so dsdbox does not start it. An update does this. If you did not update it, do not allow it.',
      missing: 'The program is not there any more.',
    };
    const row = c => {
      const r = checks[c.id];
      const kind = (added.kinds.find(k => k.kind === c.kind) || { text: c.kind }).text;
      const text = c.state !== 'ready' ? texts[c.state] || ''
        : !r ? 'Allowed. Not checked in this session.' : r.reads_dsf === 'yes' ? 'Reads DSF.' : `<strong>${esc(r.problem || 'DSF check without an answer')}</strong>`;
      const run = c.state === 'missing' ? ''
        : `<button class="btn small" id="acheck${esc(c.id)}" data-added="${c.state === 'ready' ? 'check' : 'allow'}" data-id="${esc(c.id)}" ${off} aria-label="${c.state === 'ready' ? 'Check' : 'Allow and check'} ${esc(c.name)}">${c.state === 'ready' ? 'Check' : 'Allow and check'}</button> `;
      return `<dt style="overflow-wrap:anywhere">${esc(c.name)}</dt><dd>${text}<br><span class="muted">Started as: ${esc(kind)}${c.sha256 ? `. ${esc((c.size / 1e6).toFixed(1))} MB, SHA-256 <span title="${esc(c.sha256)}">${esc(c.sha256.slice(0, 16))}…</span>` : ''}</span>
        <div style="margin:6px 0 10px">${run}<button class="btn small" id="aremove${esc(c.id)}" data-added="remove" data-id="${esc(c.id)}" ${off} aria-label="Remove ${esc(c.name)} from the list">Remove</button></div></dd>`;
    };
    const list = !added ? (addError ? '' : '<p class="muted">Looking…</p>')
      : added.converters.length ? `<dl class="kv">${added.converters.map(row).join('')}</dl>` : '';
    const add = !added ? '' : added.note ? `<p class="muted">${esc(added.note)}</p>`
      : `<div class="row"><label for="akind">How it is started</label><select id="akind" ${off}>${added.kinds.map(k => `<option value="${esc(k.kind)}" ${k.kind === addKind ? 'selected' : ''}>${esc(k.text)}</option>`).join('')}</select>
        <button class="btn" id="aadd" ${off}>Choose a program…</button></div>`;
    return `<div class="card"><h2 style="margin:0 0 10px;font-size:16px">Converters you added</h2>
      ${addError ? `<p role="alert"><strong>${esc(addError)}</strong></p>` : ''}${list}${add}</div>`;
  }
  return { convertersCard, addedCard };
});
