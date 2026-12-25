'use strict';
// The desktop app's pages in a real browser engine: axe on every page and state (light, dark, forced colours), 200 percent
// zoom, the smallest window, the keyboard, and paths as each operating system writes them.
// UI_BROWSER picks the engine: chromium (default), msedge (the engine of WebView2) or webkit (the family of WKWebView).
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { after, before, describe, test } = require('node:test');
const playwright = require('playwright-core');
const { helpers, parity, states } = require('./states.js');

const UI = path.join(__dirname, '..', 'ui');
const CSP = require('../src-tauri/tauri.conf.json').app.security.csp;
const AXE = fs.readFileSync(require.resolve('axe-core/axe.min.js'), 'utf8');
const FAKE = path.join(__dirname, 'fake-tauri.js');
const ORIGIN = 'http://app.test/';
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.ico': 'image/x-icon' };
const ENGINE = process.env.UI_BROWSER || 'chromium';
const WINDOW = { width: 1100, height: 720 }, SMALLEST = { width: 960, height: 640 };
// 200 percent zoom of the default window: half the CSS pixels, each drawn double.
const ZOOM = { viewport: { width: WINDOW.width / 2, height: WINDOW.height / 2 }, deviceScaleFactor: 2 };

let browser;
before(async () => {
  browser = ENGINE === 'webkit' ? await playwright.webkit.launch()
    : await playwright.chromium.launch({ channel: ENGINE === 'chromium' ? undefined : ENGINE });
  console.log(`${ENGINE} ${browser.version()} on ${process.platform}`);
});
after(() => browser && browser.close());

// The Library page as crates/app/src/library.rs shows it before it has looked for sacdfs.
const LIBRARY = {
  title: 'Library', subtitle: 'Show your disc images as folders of tracks, with sacdfs.', check_label: 'Check again', can_check: true, ready: false,
  status: 'Looking for sacdfs…', note: '', path: '', install_title: '', install: [], install_note: '', fields: [], mount: null,
};

// Opens the app as the window does, runs `body`, and fails on any script error or blocked request.
async function withApp(options, body) {
  const context = await browser.newContext({ viewport: WINDOW, reducedMotion: 'reduce', ...options.context });
  try {
    const page = await context.newPage();
    page.setDefaultTimeout(5000);
    const errors = [];
    page.on('pageerror', e => errors.push(String(e)));
    page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
    await page.route('**/*', route => {
      const url = new URL(route.request().url());
      const file = path.join(UI, url.pathname === '/' ? 'index.html' : url.pathname.slice(1));
      if (url.origin + '/' !== ORIGIN || !fs.existsSync(file)) return route.abort();
      return route.fulfill({ body: fs.readFileSync(file), headers: { 'content-type': TYPES[path.extname(file)], 'content-security-policy': CSP } });
    });
    await page.addInitScript({ path: FAKE });
    const out = options.out || '/home/user/Music/dsdbox';
    await page.addInitScript(a => Object.assign(window.fake.answers, a), { default_output: out, copy_view: { ...parity.start, out_dir: out }, library_view: LIBRARY });
    await page.goto(ORIGIN);
    await page.locator('main h1').waitFor();
    await body(page);
    assert.deepEqual(errors, []);
  } finally {
    await context.close();
  }
}

// In forced colours the browser draws text in the user's colours, but axe reads the page's own for some elements (it reports
// #0b1220 on black for a button that is drawn white on black), so its contrast rule is off there and only there.
async function axe(page, look) {
  await page.evaluate(AXE);
  const rules = look === 'forced colours' ? { 'color-contrast': { enabled: false } } : {};
  const found = await page.evaluate(async r => (await window.axe.run(document, { resultTypes: ['violations'], rules: r })).violations
    .map(v => ({ id: v.id, impact: v.impact, nodes: v.nodes.map(n => `${n.target.join(' ')}: ${n.any.concat(n.all, n.none).map(c => c.message).join('; ')}`) })), rules);
  return found.filter(v => v.impact === 'serious' || v.impact === 'critical');
}

// Content that is cut off with no way to scroll to it, and controls that something else covers.
const unreachable = page => page.evaluate(() => {
  const bad = [];
  const name = e => e.tagName.toLowerCase() + (e.id ? '#' + e.id : e.className ? '.' + String(e.className).trim().split(/\s+/).join('.') : '');
  const top = document.querySelector('dialog[open]') || document.body;
  for (const e of [document.documentElement, document.body, ...top.querySelectorAll('*')]) {
    if (!e.getClientRects().length || e.closest('svg, progress, select, .sr')) continue;  // .sr: text for screen readers only
    const s = getComputedStyle(e);
    if (s.overflowY === 'hidden' && e.scrollHeight > e.clientHeight + 2 && s.textOverflow !== 'ellipsis') bad.push(`${name(e)} cuts off ${e.scrollHeight - e.clientHeight} px at the bottom`);
    if (s.overflowX === 'hidden' && e.scrollWidth > e.clientWidth + 2 && s.textOverflow !== 'ellipsis') bad.push(`${name(e)} cuts off ${e.scrollWidth - e.clientWidth} px at the right`);
  }
  for (const e of top.querySelectorAll('button, select, input')) {
    if (!e.getClientRects().length || e.disabled || e.closest('[inert]')) continue;
    e.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const t = e.closest('label') || e, r = t.getBoundingClientRect();
    const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
    if (!hit || !(t.contains(hit) || hit.contains(t))) bad.push(`${name(e)} is covered by ${hit ? name(hit) : 'the window edge'}`);
  }
  return bad;
});

const LOOKS = {
  light: { colorScheme: 'light' },
  dark: { colorScheme: 'dark' },
  ...(ENGINE === 'webkit' ? {} : { 'forced colours': { colorScheme: 'dark', forcedColors: 'active' } }),  // a Windows feature
};
// Each test has a browser context of its own, so they can run side by side.
describe('every page and state', { concurrency: Math.max(1, Math.min(6, os.availableParallelism() - 1)) }, () => {
for (const [name, reach] of Object.entries(states)) {
  for (const [look, context] of Object.entries(LOOKS))
    test(`axe, ${look}: ${name}`, () => withApp({ context }, async page => { await reach(page); assert.deepEqual(await axe(page, look), []); }));
  test(`200 percent zoom: ${name}`, () => withApp({ context: ZOOM }, async page => { await reach(page); assert.deepEqual(await unreachable(page), []); }));
  test(`smallest window: ${name}`, () => withApp({ context: { viewport: SMALLEST } }, async page => { await reach(page); assert.deepEqual(await unreachable(page), []); }));
}
});

test('forced colours: progress, the current page and the chosen tab can be told apart', { skip: ENGINE === 'webkit' }, () =>
  withApp({ context: LOOKS['forced colours'] }, async page => {
    const style = (sel, props) => page.locator(sel).first().evaluate((e, ps) => ps.map(p => getComputedStyle(e)[p]).join(' '), props);
    assert.notEqual(await style('#nav [aria-current]', ['backgroundColor', 'outlineStyle']), await style('#nav button:not([aria-current])', ['backgroundColor', 'outlineStyle']));
    assert.notEqual(await style('.tab[aria-selected=true]', ['borderBottomColor']), await style('.tab[aria-selected=false]', ['borderBottomColor']));
    await states['convert: running'](page);
    const shot = async value => {
      const bar = page.locator('#row0 progress');
      await bar.evaluate((b, v) => { b.value = v; }, value);
      return bar.screenshot();
    };
    assert.ok(!(await shot(0)).equals(await shot(60)), 'a progress bar looks the same at 0 and 60 percent');
  }));

// In WebKit, Tab skips buttons and links unless the user's system setting asks for them, so this one says nothing there.
test('keyboard: Tab reaches every control of the page and the focus is always visible', { skip: ENGINE === 'webkit' }, () =>
  withApp({}, async page => {
    await states['convert: queued'](page);
    const want = await page.evaluate(() => [...document.querySelectorAll('a, button, select, input')].filter(e => e.getClientRects().length && !e.disabled).length);
    await page.evaluate(() => document.activeElement.blur());
    const seen = new Set();
    for (let i = 0; i < want + 8; i++) {
      await page.keyboard.press('Tab');
      const at = await page.evaluate(() => {
        const e = document.activeElement, s = getComputedStyle(e);
        if (!e.matches('a, button, select, input')) return null;
        return { key: [...document.querySelectorAll('*')].indexOf(e), text: e.id || e.textContent, shown: s.outlineStyle !== 'none' || e.className === 'skip' };
      });
      if (!at) continue;
      assert.ok(at.shown, `no focus ring on ${at.text}`);
      seen.add(at.key);
    }
    assert.equal(seen.size, want);
  }));

test('keyboard: page keys, and a dialog takes the focus and gives it back', () =>
  withApp({}, async page => {
    await page.keyboard.press('Alt+3');
    assert.equal(await page.locator('h1').textContent(), 'Upsample');
    await page.locator('#aboutbtn').focus();
    await page.keyboard.press('Enter');
    assert.ok(await page.evaluate(() => document.querySelector('#about').contains(document.activeElement)));
    await page.keyboard.press('Escape');
    assert.equal(await page.evaluate(() => document.activeElement.id), 'aboutbtn');
  }));

test('Library form: the click that ends the typing is not lost, and the caret stays', () =>
  withApp({}, async page => {
    await states['library: ready'](page);
    await page.evaluate(() => {
      let view = { ...window.fake.answers.library_view, ...window.fake.library };
      window.fake.answers.library_dispatch = ({ intent: { type, data } }) => {
        if (type !== 'set') return;
        view = { ...view, fields: view.fields.map(f => (f.id === data.field ? { ...f, value: data.value } : f)) };
        window.fake.emit('library-view', view);
      };
      window.fake.open = '/picked';
    });
    await page.locator('#lib-source').fill('/typed');
    await page.locator('#lib-source-pick').hover();
    await page.mouse.down();
    await page.waitForTimeout(100);
    await page.mouse.up();
    await page.waitForFunction(() => document.querySelector('#lib-source').value === '/picked');
    const sent = await page.evaluate(() => window.fake.calls.filter(c => c[0] === 'library_dispatch' && c[1].intent.type === 'set').map(c => c[1].intent.data.value));
    assert.deepEqual(sent, ['/typed', '/picked']);
  }));

test('Library log: it follows the newest line, but not while the user reads further up', () =>
  withApp({}, async page => {
    await states['library: mounted'](page);
    const log = page.locator('#mountlog');
    const more = n => page.evaluate(k => {
      const v = { ...window.fake.answers.library_view, ...window.fake.library };
      window.fake.emit('library-view', { ...v, mount: { ...v.mount, log: Array.from({ length: k }, (_, i) => `line ${i}`) } });
    }, n);
    const toEnd = () => log.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop);
    await more(100);
    assert.ok(await toEnd() < 5);
    await log.evaluate(e => { e.scrollTop = 0; });
    await more(150);
    assert.equal(await log.evaluate(e => e.scrollTop), 0);
  }));

test('Cancel asks the core to cancel each unfinished job, and only those', () =>
  withApp({}, async page => {
    await helpers.convertTwo(page);
    await helpers.start(page);
    await helpers.finish(page, 1, 'done', { outputs: [] });
    await page.locator('#cancel').click();
    assert.deepEqual(await page.evaluate(() => window.fake.calls.filter(c => c[0] === 'cancel').map(c => c[1].id)), [2]);
  }));

for (const [system, home, sep] of [['Linux', '/home/user', '/'], ['macOS', '/Users/user', '/'], ['Windows', 'C:\\Users\\user', '\\']])
  test(`paths as ${system} writes them: short names, the data folder and the job`, () => {
    const out = [home, 'Music', 'dsdbox'].join(sep), file = [home, 'Music', 'one.dsf'].join(sep);
    return withApp({ out }, async page => {
      await helpers.nav('Convert')(page);
      await helpers.choose(page, [file]);
      await page.locator('#add').click();
      assert.equal(await page.locator('.q .name').textContent(), 'one.dsf');
      assert.equal(await page.locator('.saveto .path').textContent(), ['~', 'Music', 'dsdbox'].join(sep));
      await page.locator('#start').click();
      await page.locator('#now').waitFor();
      const spec = await page.evaluate(() => window.fake.calls.find(c => c[0] === 'submit')[1].spec);
      assert.equal(spec.input, file);
      assert.equal(spec.out_dir, out);
    });
  });
