'use strict';
// The three files that must agree by name: app.js calls window.shell, shell.js invokes Tauri commands,
// main.rs registers them; and back, events go from Rust through shell.js to app.js. A name missing on one side is
// otherwise found only when the user clicks. That both apps handle every effect: crates/app/tests/effects.rs.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const read = p => fs.readFileSync(path.join(__dirname, '..', p), 'utf8');
const appJs = read('ui/app.js');
const shellJs = read('ui/shell.js');
const mainRs = read('src-tauri/src/main.rs');
const pagesRs = read('src-tauri/src/copy_page.rs') + read('src-tauri/src/library_page.rs');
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

test('every command of main.rs is registered, and shell.js invokes each of them and no other', () => {
  const invoked = names(shellJs, /\binvoke\('(\w+)'/g);
  assert.ok(invoked.length > 10, `found only ${invoked.length} commands in shell.js`);
  const handler = mainRs.match(/generate_handler!\[([^\]]*)\]/);
  assert.ok(handler, 'no generate_handler! in main.rs');
  const registered = names(handler[1], /(\w+)\s*(?:,|$)/g);
  const defined = names(mainRs, /#\[tauri::command\]\s*(?:async )?fn (\w+)/g);
  assert.deepEqual(registered.toSorted(), defined.toSorted(), 'registered, and marked as a command');
  assert.deepEqual(invoked.toSorted(), registered.toSorted(), 'invoked by shell.js, and registered');
});

test('every event Rust sends is listened to, and app.js takes each of them', () => {
  const rust = mainRs + pagesRs;
  // The engine's events are sent as emit(name, ev), with the name from a match: Event::Job(_) => Some("job").
  const sent = [...names(rust, /\bemit\(\s*"([\w-]+)"/g), ...names(mainRs, /\bEvent::\w+\(_\) => Some\("([\w-]+)"\)/g)];
  const heard = [...shellJs.matchAll(/\b(on\w+)(?::| *\()[^\n]*\blisten\('([\w-]+)'/g)];
  assert.ok(sent.length > 5, `found only ${sent.length} events in Rust`);
  assert.deepEqual(heard.map(m => m[2]).toSorted(), sent.toSorted());
  const used = names(appJs, /\bshell\.(\w+)/g);
  assert.deepEqual(heard.map(m => m[1]).filter(n => !used.includes(n)), [], 'not used by app.js');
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
