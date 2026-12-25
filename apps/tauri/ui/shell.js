// The only file that touches the Tauri API. An Electron wrapper would provide the same
// window.shell object (via preload) and leave index.html, style.css and app.js unchanged.
// Browser preview only: pretends to run jobs so the layout can be checked. Not used in the app.
function previewCore() {
  const L = { job: [], result: [], removed: [] }; let next = 1; const jobs = {}; let results = []; let added = []; let addedId = 0; let kept = []; let keep = 50;
  const emit = (t, d) => L[t].forEach(f => f(d));
  const base = p => p.split(/[\\/]/).pop();
  // The Copy a disc page: enough of the app model's view (crates/app/src/copy.rs) to look at the layout.
  const pick = (value, ...all) => all.map(([v, label]) => ({ value: v, label, selected: v === value }));
  const tracks = [{ number: 1, title: 'One', length: '3:20' }, { number: 2, title: 'Two', length: '3:00' }];
  const disc = area => ({ title: 'Test Album', artist: 'Example Quartet', cover: null, lookup: "No MusicBrainz match; using the disc's own text", note: '', areas: 'Stereo (2 ch, 2 tracks), Multichannel (6 ch, 2 tracks)',
    area_choices: pick(area, ['stereo', 'Stereo'], ['multichannel', 'Multichannel'], ['both', 'Both']),
    shown: [['stereo', 'Stereo'], ['multichannel', 'Multichannel']].filter(([v]) => area === v || area === 'both').map(([, name]) => ({ name, tracks, count: '2 tracks', length: '6:20' })) });
  const sources = s => pick(s, ['iso', 'ISO file'], ['ps3', 'PS3 / SACD Ripper']), formats = f => pick(f, ['dsf', 'DSF'], ['dff', 'DFF']);
  let copy = { title: 'Copy a disc', subtitle: 'Read a disc image, or a disc in a PS3 over the network.', sources: sources('iso'), iso_path: '', iso_name: '', host: '', port: '2002',
    ps3_note: 'Preview.', loading: false, hint: 'Choose an ISO to see the disc.', failed: false, disc: null, formats: formats('dsf'), lookup: true, lookup_label: 'Look up names and cover art (MusicBrainz)',
    out_dir: '/path/to/Music/dsdbox', can_copy: false, can_cancel: false, prompt: null, progress: null, result: null };
  let showCopy = () => {};
  const library = { title: 'Library', subtitle: 'Show your disc images as folders of tracks, with sacdfs.', check_label: 'Check again', can_check: true, ready: false,
    status: 'sacdfs is not installed.', note: 'Preview.', path: '', install_title: 'Install sacdfs', install_note: 'Then press Check again.',
    fields: [
      { id: 'source', kind: 'folder', label: 'Folder with the disc images', hint: 'Folders in it are searched too.', value: '', choices: [], disabled: false, error: '' },
      { id: 'pcm-rate', kind: 'one', label: 'WAV sample rate', hint: '', value: '176400', choices: pick('176400', ['88200', '88.2 kHz'], ['176400', '176.4 kHz']), disabled: false, error: '' },
      { id: 'pcm-gain', kind: 'text', label: 'WAV gain (dB)', hint: 'Preview.', value: '0', choices: [], disabled: false, error: '' },
      { id: 'upsample', kind: 'many', label: 'Also show the stereo tracks upsampled to', hint: '', value: '', choices: pick('', ['dsd128', 'DSD128'], ['dsd256', 'DSD256']), disabled: false, error: '' }],
    install: [{ text: 'Fedora (preview)', command: 'sudo dnf install sacdfs' }, { text: 'Guide (preview)', command: 'https://example.org/' }],
    mount: { status: 'Not mounted.', note: 'Preview.', failed: false, button: 'Mount', can_press: true, running: false, log: [] },
    login: { label: 'Mount at login', on: false, can_change: true, note: '', error: '' } };
  const does = {
    choose_source: s => ({ sources: sources(s), disc: null, can_copy: false, hint: s === 'iso' ? 'Choose an ISO to see the disc.' : 'Connect to the PS3 to list its disc.' }),
    load_iso: p => ({ sources: sources('iso'), iso_path: p, iso_name: base(p), hint: '', disc: disc('stereo'), can_copy: true, result: null }),
    connect: a => ({ ...a, hint: '', disc: disc('stereo'), can_copy: true, result: null }),
    set_format: f => ({ formats: formats(f) }), set_area: a => ({ disc: disc(a) }), set_out_dir: d => ({ out_dir: d }), set_lookup: on => ({ lookup: on }),
    copy: () => ({ prompt: { title: 'Files already exist', text: '1 of 2 files already exists (preview).', hint: 'Nothing is overwritten unless you choose Replace.', choices: pick('skip', ['skip', 'Skip existing'], ['replace', 'Replace'], ['keep_both', 'Keep both']), cancel: 'Cancel' } }),
    answer_existing: () => ({ prompt: null, result: { state: 'done', label: 'Done', text: 'Preview only', folder: copy.out_dir } }), cancel_copy: () => ({ prompt: null }),
  };
  return {
    copyView: async () => copy, dispatch: async i => { copy = { ...copy, ...does[i.type](i.data) }; showCopy(copy); },
    onCopyView: async f => { showCopy = f; }, onCopyProgress: async () => {}, onNotice: async () => {},
    libraryView: async () => library, libraryDispatch: async () => {}, onLibraryView: async () => {},
    snapshot: async () => ({ jobs: Object.values(jobs), results }),
    submit: async spec => {
      const id = next++; const name = base(spec.input || spec.iso || 'job');
      const j = jobs[id] = { id, kind: spec.kind, spec, name, input: spec.input || spec.iso || '', preset: 'preview', state: 'running', pct: 0, message: '', elapsed_ms: 0, left: '' };
      emit('job', { ...j });
      const iv = setInterval(() => {
        j.pct += 10; if (j.pct >= 100) { clearInterval(iv); j.state = 'done'; j.pct = 100;
          const r = { id, kind: spec.kind, name, input: j.input, preset: j.preset, output: '/path/to/Music/dsdbox/' + name + '.out', outputs: ['/path/to/Music/dsdbox/' + name + '.out'], out_dir: '/path/to/Music/dsdbox', duration_ms: 1000, outcome: 'done', detail: 'preview only' };
          results.push(r); kept.unshift({ id, name: '', ended: Math.floor(Date.now() / 1000), spec, result: r }); emit('result', r); }
        emit('job', { ...j });
      }, 200);
      return id;
    },
    cancel: async id => { if (jobs[id]) { jobs[id].state = 'cancelled'; emit('job', { ...jobs[id] }); } },
    cancelAll: async () => {}, removeJob: async id => { delete jobs[id]; emit('removed', id); }, retry: async () => null,
    checkExisting: async specs => ({ total: specs.length, existing: 0, folder: '' }),
    estimate: async specs => ({ files: specs.map(() => ({ known: true, bytes: 3.4e9, temp_bytes: 0, seconds: 105 })), bytes: 3.4e9 * specs.length, seconds: 105 * specs.length, free: 5e11, fits: true, large: 3.4e9 * specs.length > 2e10 }),
    checkStart: async specs => ({ need_bytes: 0, free_bytes: null, seconds: null, enough: true, text: `${specs.length} files (preview).` }),
    measureStatus: async () => ({ tool: { installed: false, problem: '' }, converters: [] }),
    findConverters: async () => ({ note: '', help: [{ text: 'FFmpeg (preview)', command: 'brew install ffmpeg' }], converters: [
      { name: 'FFmpeg', installed: true, path: '/usr/bin/ffmpeg', version: '7.1', reads_dsf: 'yes', problem: '' },
      { name: 'SoX', installed: true, path: '/usr/bin/sox', version: '14.4.2', reads_dsf: 'no', problem: 'This build cannot read DSF files' },
      { name: 'dsd2pcm', installed: false, path: '', version: '', reads_dsf: 'unknown', problem: 'Not found' }] }),
    addedConverters: async () => ({ note: '', kinds: [{ kind: 'ffmpeg', text: 'FFmpeg' }, { kind: 'in_out', text: 'dsd2pcm, or: program INPUT OUTPUT' }], converters: added.map(c => ({ ...c })) }),
    addConverter: async kind => { added.push({ id: ++addedId, name: 'my-converter', kind, state: 'new', size: 1500000, sha256: '0123456789abcdef'.repeat(4) }); return addedId; },
    allowConverter: async id => { added.find(c => c.id === id).state = 'ready'; },
    checkConverter: async () => ({ reads_dsf: 'yes', problem: '' }),
    removeConverter: async id => { added = added.filter(c => c.id !== id); },
    runs: async () => ({ runs: kept.map(r => ({ ...r })), keep, choices: [50, 200, 1000, 0], over: 0, over_text: '', problem: '', welcomed: true }),
    run: async id => kept.find(r => r.id === id), openRunFolder: async () => {}, setWelcomed: async () => {},
    renameRun: async (id, name) => { kept.find(r => r.id === id).name = name; }, removeRun: async id => { kept = kept.filter(r => r.id !== id); },
    setKeepRuns: async n => { keep = n; }, removeOldRuns: async () => 0,
    onJob: f => L.job.push(f), onResult: f => L.result.push(f), onRemoved: f => L.removed.push(f),
  };
}
(function () {
  async function copyFallback(text) {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      try {
        await navigator.clipboard.writeText(text);
        return;
      } catch (_) {}
    }
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand && document.execCommand('copy');
    ta.remove();
    if (!ok) throw new Error('clipboard unavailable');
  }
  const T = window.__TAURI__;
  if (!T) {  // browser preview (open ui/index.html in Firefox): fake answers, no files touched
    const demo = ['/path/to/Music/demo-1khz.dsf', '/path/to/Music/demo-440hz.dsf'];
    window.shell = {
      name: 'preview',
      openFiles: async () => demo, openIso: async () => '/path/to/Music/demo.iso',
      openFolder: async () => '/path/to/Music/dsdbox', fileSize: async () => 1500000,
      showFolder: async () => {}, defaultOutput: async () => '/path/to/Music/dsdbox',
      copyText: async text => copyFallback(text),
      demoFiles: async () => demo, notify: async (t, b) => console.log('notify', t, b),
      onDrop() {}, onMenu() {}, onOpenFile() {}, onStopped() {}, quit: async () => {}, showLog: async () => {}, takeOpenFile: async () => null,
      ...previewCore(),
    };
    return;
  }
  const invoke = T.core.invoke;
  window.shell = {
    name: 'tauri',
    async openFiles(exts) {
      const s = await T.dialog.open({ multiple: true, filters: [{ name: 'Audio', extensions: exts || ['dsf', 'dff'] }] });
      return s ? [].concat(s) : [];
    },
    async openIso() {
      return (await T.dialog.open({ filters: [{ name: 'Disc image', extensions: ['iso'] }] })) || null;
    },
    async openFolder(defaultPath) {
      return (await T.dialog.open({ directory: true, defaultPath: defaultPath || undefined })) || null;
    },
    fileSize: path => invoke('file_size', { path }),
    showFolder: path => invoke('open_folder', { path }),
    showLog: () => invoke('show_log'),
    quit: () => invoke('quit'),
    copyText: text => copyFallback(text),
    defaultOutput: () => invoke('default_output'),
    demoFiles: () => invoke('demo_files'),
    snapshot: () => invoke('snapshot'),
    submit: spec => invoke('submit', { spec }),
    cancel: id => invoke('cancel', { id }),
    cancelAll: () => invoke('cancel_all'),
    removeJob: id => invoke('remove_job', { id }),
    retry: id => invoke('retry', { id }),
    // The Copy a disc page. An intent is what the user did, { type, data } as in crates/app/src/copy.rs; what the page
    // looks like after it arrives through onCopyView, or onCopyProgress when only the progress changed.
    copyView: () => invoke('copy_view'),
    dispatch: intent => invoke('dispatch', { intent }),
    onCopyView: cb => T.event.listen('copy-view', e => cb(e.payload)),
    onCopyProgress: cb => T.event.listen('copy-progress', e => cb(e.payload)),
    onNotice: cb => T.event.listen('notice', e => cb(e.payload)),
    // The Library page, in the same way; the intents are in crates/app/src/library.rs.
    libraryView: () => invoke('library_view'),
    libraryDispatch: intent => invoke('library_dispatch', { intent }),
    onLibraryView: cb => T.event.listen('library-view', e => cb(e.payload)),
    measureStatus: () => invoke('measure_status'),
    findConverters: () => invoke('find_converters'),
    addedConverters: () => invoke('added_converters'),
    addConverter: kind => invoke('add_converter', { kind }),
    allowConverter: (id, sha256) => invoke('allow_converter', { id, sha256 }),
    checkConverter: id => invoke('check_converter', { id }),
    removeConverter: id => invoke('remove_converter', { id }),
    runs: () => invoke('runs'),
    run: id => invoke('run', { id }),
    openRunFolder: id => invoke('open_run_folder', { id }),
    renameRun: (id, name) => invoke('rename_run', { id, name }),
    removeRun: id => invoke('remove_run', { id }),
    setKeepRuns: keep => invoke('set_keep_runs', { keep }),
    removeOldRuns: agreed => invoke('remove_old_runs', { agreed }),
    setWelcomed: () => invoke('set_welcomed'),
    checkExisting: specs => invoke('check_existing', { specs }),
    estimate: specs => invoke('estimate', { specs }),
    checkStart: specs => invoke('check_start', { specs }),
    takeOpenFile: () => invoke('take_open_file'),
    onStopped: cb => T.event.listen('stopped', cb),
    onOpenFile: cb => T.event.listen('open-file', e => cb(e.payload)),
    onJob: cb => T.event.listen('job', e => cb(e.payload.data)),
    onResult: cb => T.event.listen('result', e => cb(e.payload.data)),
    onRemoved: cb => T.event.listen('removed', e => cb(e.payload.data)),
    async notify(title, body) {
      let ok = await T.notification.isPermissionGranted();
      if (!ok) ok = (await T.notification.requestPermission()) === 'granted';
      if (ok) T.notification.sendNotification({ title, body });
    },
    // cb(type, paths): type is 'over' | 'leave' | 'drop'
    onDrop(cb) { T.webview.getCurrentWebview().onDragDropEvent(e => cb(e.payload.type, e.payload.paths || [])); },
    // cb(id): id is 'add' | 'out' | 'about'
    onMenu(cb) { T.event.listen('menu', e => cb(e.payload)); },
  };
})();
