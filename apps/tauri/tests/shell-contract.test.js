'use strict';
// The three files that must agree by name: app.js calls window.shell, shell.js invokes Tauri commands,
// main.rs registers them. A name missing on one side is otherwise found only when the user clicks.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const read = p => fs.readFileSync(path.join(__dirname, '..', p), 'utf8');
const appJs = read('ui/app.js');
const shellJs = read('ui/shell.js');
const mainRs = read('src-tauri/src/main.rs');
const names = (text, re) => [...new Set([...text.matchAll(re)].map(m => m[1]))];

// Runs shell.js as the page does and returns window.shell.
function loadShell(tauri) {
  const window = { __TAURI__: tauri };
  vm.runInNewContext(shellJs, { window, console, setInterval, clearInterval });
  return window.shell;
}
const tauriStub = () => ({ core: { invoke: async () => null } });

test('every shell function app.js uses exists in the app and in the browser preview', () => {
  const used = names(appJs, /\bshell\.(\w+)/g);
  assert.ok(used.length > 10, `found only ${used.length} uses of shell in app.js`);
  for (const [kind, shell] of [['tauri', loadShell(tauriStub())], ['preview', loadShell(undefined)]]) {
    assert.equal(shell.name, kind);
    assert.deepEqual(used.filter(n => !(n in shell)), [], `missing in the ${kind} shell`);
  }
});

test('every command shell.js invokes is registered in main.rs', () => {
  const invoked = names(shellJs, /\binvoke\('(\w+)'/g);
  assert.ok(invoked.length > 10, `found only ${invoked.length} commands in shell.js`);
  const handler = mainRs.match(/generate_handler!\[([^\]]*)\]/);
  assert.ok(handler, 'no generate_handler! in main.rs');
  const registered = names(handler[1], /(\w+)\s*(?:,|$)/g);
  assert.deepEqual(invoked.filter(n => !registered.includes(n)), []);
});

test('esc() leaves no character that can open a tag or end an attribute', () => {
  const line = appJs.match(/^const esc = .*$/m);
  assert.ok(line, 'no esc() in app.js');
  const esc = vm.runInNewContext(`${line[0]}\nesc`);
  assert.equal(esc('<img src=x onerror="a()"> & b'), '&lt;img src=x onerror=&quot;a()&quot;&gt; &amp; b');
  assert.equal(esc(7), '7');
});

test('the page sends no path for the converters the user adds', async () => {
  const calls = [];
  const shell = loadShell({ core: { invoke: async (cmd, args) => { calls.push([cmd, Object.keys(args || {})]); } } });
  await shell.addedConverters();
  await shell.addConverter('ffmpeg');
  await shell.allowConverter(1, 'ab');
  await shell.checkConverter(1);
  await shell.removeConverter(1);
  assert.deepEqual(calls, [['added_converters', []], ['add_converter', ['kind']], ['allow_converter', ['id', 'sha256']], ['check_converter', ['id']], ['remove_converter', ['id']]]);
  // The commands themselves take nothing else either.
  for (const [cmd, sent] of calls) {
    const sig = mainRs.match(new RegExp(`async fn ${cmd}\\(([^)]*)\\)`));
    assert.ok(sig, `no command ${cmd}`);
    const taken = names(sig[1], /(\w+): /g).filter(n => !['app', 'window'].includes(n));
    assert.deepEqual(taken, sent, cmd);
  }
});
