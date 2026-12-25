'use strict';
// The Copy a disc page draws the app model's view and sends intents. The views are those of the script that both shells'
// adapters are held to (crates/app/tests/parity/copy.json), so a field that is renamed there fails here.
const assert = require('node:assert/strict');
const test = require('node:test');
const { parity, start, settle } = require('./page.js');

// The view after each step of the script, by the name of the intent (of the answer, for a reply).
function views() {
  const all = {};
  let view = parity.start;
  for (const { intent, changes } of parity.steps) {
    view = { ...view, ...changes };
    const name = intent.type === 'reply' ? intent.data.type : intent.type;
    (all[name] ||= []).push(view);
  }
  return all;
}
const V = views();
async function open() {
  const p = await start();
  p.go('Copy a disc');
  return p;
}
const texts = (p, sel) => p.all(sel).map(e => e.textContent.trim());
const last = p => p.of('dispatch').at(-1);

test('every view of the script can be drawn', async () => {
  const p = await open();
  assert.equal(p.$('h1').textContent, 'Copy a disc');
  assert.equal(p.$('#copy').disabled, true);
  assert.ok(p.$('#drop'));
  for (const view of Object.values(V).flat()) {
    p.on.copy(view);
    assert.equal(!p.$('#copy').disabled, view.can_copy);
    assert.equal(!!p.$('#stop'), view.can_cancel);
    assert.equal(!!p.$('#ask').open, !!view.prompt);
    assert.equal(!!p.$('#copyprog'), !!(view.progress || view.result));
  }
});

test('a listed disc shows its text, areas and tracks', async () => {
  const p = await open();
  p.on.copy(V.load_iso[0]);
  assert.equal(p.$('#hint').textContent, 'Reading the disc…');
  p.on.copy(V.probed[0]);
  assert.deepEqual(texts(p, 'strong'), ['Test Album']);
  assert.equal(p.$('#lkstatus').textContent, 'Looking up on MusicBrainz…');
  assert.deepEqual(texts(p, 'td.t'), ['Opening', 'Track 2', '2 tracks']);
  assert.deepEqual(texts(p, 'td.d'), ['4:05', '1:00', '5:05']);
  assert.ok(!p.$('#copy').disabled);
  p.on.copy(V.set_area[0]);
  assert.deepEqual(texts(p, 'caption'), ['Stereo', 'Multichannel']);
});

test('lookup news and progress leave the lists on the page alone', async () => {
  const p = await open();
  p.on.copy(V.probed[0]);
  const area = p.$('#area');
  p.on.copy(V.lookup[0]);
  assert.equal(p.$('#area'), area);
  assert.deepEqual(texts(p, 'strong'), ['Real Title']);
  assert.equal(p.$('.cover').src, 'data:image/jpeg;base64,AA==');
  p.on.copy(V.submitted[0]);
  const format = p.$('#fmt');
  p.on.progress(V.job[0].progress);
  assert.equal(p.$('#fmt'), format);
  assert.deepEqual(p.states(), ['42%']);
  assert.equal(p.$('.line').textContent, 'Track 1 of 2: about 3 min left');
  // drawn again from the start, the page still knows it
  p.go('Copy a disc');
  assert.deepEqual(p.states(), ['42%']);
});

test('each control sends its intent and decides nothing itself', async () => {
  const p = await open();
  await p.drop('/in/a.txt', '/in/a.iso');
  assert.deepEqual(last(p), { type: 'load_iso', data: '/in/a.iso' });
  p.on.copy(V.probed[0]);
  p.$('#fmt').onchange({ target: { value: 'dff' } });
  p.$('#area').onchange({ target: { value: 'both' } });
  p.$('#lookup').onchange({ target: { checked: false } });
  await p.click('#copy');
  p.on.copy(V.submitted[0]);
  await p.click('#stop');
  p.all('.tab')[1].onclick();
  await p.click('#outbtn');
  assert.deepEqual(p.of('dispatch').slice(1), [
    { type: 'set_format', data: 'dff' }, { type: 'set_area', data: 'both' }, { type: 'set_lookup', data: false }, { type: 'copy' },
    { type: 'cancel_copy' }, { type: 'choose_source', data: 'ps3' }, { type: 'set_out_dir', data: '/other' },
  ]);
  assert.deepEqual(p.of('submit'), []);
});

test('a track is played and stopped by its own button, which says so in words', async () => {
  const p = await open();
  p.on.copy(V.lookup[0]);
  const [first, second] = [p.$('#play-stereo-1'), p.$('#play-stereo-2')];
  assert.deepEqual([second.textContent, second['aria-label'], second.disabled], ['▶ Play', 'Play track 2: Track 2', false]);
  await p.click('#play-stereo-2');
  assert.deepEqual(last(p), { type: 'play', data: { area: 'stereo', track: 2 } });
  p.on.copy(V.play[0]);
  assert.equal(p.$('#play-stereo-2-s').textContent, 'Starting…');
  p.on.copy(V.play[1]);
  assert.equal(p.$('#play-stereo-2-s').textContent, 'Playing');
  assert.deepEqual([p.$('#play-stereo-2'), p.$('#play-stereo-1')], [second, first], 'the list is not drawn again: focus and place stay');
  assert.deepEqual([second.textContent, second['aria-label'], first.textContent], ['■ Stop', 'Stop track 2: Track 2', '▶ Play']);
  await p.click('#play-stereo-2');
  assert.deepEqual(last(p), { type: 'stop' });
  p.on.copy(V.stop[0]);
  assert.deepEqual([second.textContent, p.$('#play-stereo-2-s').textContent], ['▶ Play', '']);
  // no button where the model offers none; one that waits for the copy is off
  p.on.copy(V.set_area[0]);
  assert.ok(p.$('#play-stereo-1') && !p.$('#play-multichannel-1'));
  const { disc } = V.lookup[0];
  const tracks = disc.shown[0].tracks.map(t => ({ ...t, play: { ...t.play, enabled: false } }));
  p.on.copy({ ...V.lookup[0], disc: { ...disc, shown: [{ ...disc.shown[0], tracks }] } });
  assert.equal(p.$('#play-stereo-1').disabled, true);
});

test('existing files: the question and its answers are the model\'s', async () => {
  const p = await open();
  const asked = V.checked[0];
  p.on.copy(asked);
  assert.equal(p.$('#ask-t').textContent, asked.prompt.title);
  assert.equal(p.$('#ask-msg').textContent, '3 of 4 files already exist in /other/Real Title.');
  const buttons = p.$('#ask-choices').all();
  assert.deepEqual(buttons.map(b => [b.textContent, b.value]), [['Cancel', ''], ['Skip existing', 'skip'], ['Replace', 'replace'], ['Keep both', 'keep_both']]);
  assert.deepEqual(buttons.filter(b => b.classes.has('primary')).map(b => b.value), ['skip']);
  p.$('#ask').choose('keep_both');
  assert.deepEqual(last(p), { type: 'answer_existing', data: 'keep_both' });
  p.on.copy(V.answer_existing[0]);
  p.on.copy(asked);
  p.$('#ask').choose('');
  assert.deepEqual(last(p), { type: 'cancel_copy' });
});

test('a finished copy says how it ended and opens its folder', async () => {
  const opened = [];
  const p = await start({ showFolder: async dir => { opened.push(dir); } });
  p.go('Copy a disc');
  p.on.copy(V.finished[0]);
  assert.deepEqual(p.states(), ['Cancelled']);
  assert.equal(p.$('.summary').textContent, 'Disc copy cancelled');
  await p.click('#opencopy');
  assert.deepEqual(opened, ['/other/Real Title']);
});

test('the PS3 address is sent as typed, and typing outlives a redraw', async () => {
  const p = await open();
  p.on.copy(V.choose_source[0]);
  assert.equal(p.$('.empty').textContent, 'Connect to the PS3 to list its disc.');
  p.$('#host').oninput({ target: { value: ' ps3' } });
  p.go('Copy a disc');
  assert.equal(p.$('#host').value, ' ps3');
  await p.click('#conn');
  assert.deepEqual(last(p), { type: 'connect', data: { host: ' ps3', port: '2002' } });
  const [refused, connecting] = V.connect;
  p.on.copy(refused);
  assert.equal(p.$('#hint').textContent, 'The port must be a number from 1 to 65535.');
  p.on.copy(connecting);
  assert.equal(p.$('#conn').disabled, true);
});

test('text from the disc and the network is escaped', async () => {
  const p = await open();
  const x = '<b class="x">"';
  const { disc } = V.lookup[0];
  p.on.copy({ ...V.lookup[0], iso_name: x, disc: { ...disc, title: x, artist: x, cover: x, lookup: x, note: x, areas: x, shown: [{ name: x, tracks: [{ number: 1, title: x, length: x }], count: x, length: x }] } });
  assert.equal(p.all('.x').length, 0);
});
