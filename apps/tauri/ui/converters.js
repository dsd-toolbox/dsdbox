'use strict';
// The "Converters on this computer" card of the Measure page, as HTML text. The core finds the converters.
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
  return { convertersCard };
});
