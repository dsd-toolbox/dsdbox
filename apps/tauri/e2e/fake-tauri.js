'use strict';
// Runs in the page before shell.js: a stand-in for the Tauri API, so the real shell.js and app.js are tested.
// `window.fake` is the test's side: `answers` holds what each command returns, `emit` sends an event. The views of the app
// model (copy_view, library_view) come from ui.test.js; `show` changes the one of the Copy a disc page.
(() => {
  const listeners = {};
  const answers = {
    demo_files: [], take_open_file: null,
    snapshot: { jobs: [], results: [] }, file_size: 150e6, open_folder: null, show_log: null, quit: null,
    measure_status: { tool: { installed: false, problem: '' }, converters: [] },
    find_converters: {
      note: '', help: [{ text: 'Fedora', command: 'sudo dnf install ffmpeg-free sox' }],
      converters: [
        { name: 'FFmpeg', installed: true, path: '/usr/bin/ffmpeg', version: '7.1', reads_dsf: 'yes', problem: '' },
        { name: 'SoX', installed: true, path: '/usr/bin/sox', version: '14.4.2', reads_dsf: 'no', problem: 'This build cannot read DSF files' },
        { name: 'dsd2pcm', installed: false, path: '', version: '', reads_dsf: 'unknown', problem: 'Not found' }],
    },
    added_converters: { note: '', kinds: [{ kind: 'ffmpeg', text: 'FFmpeg' }, { kind: 'in_out', text: 'dsd2pcm, or: program INPUT OUTPUT' }], converters: [] },
    dispatch: null, library_dispatch: null, set_welcomed: null, open_run_folder: null,
    runs: () => ({ runs: fake.kept, keep: 50, choices: [50, 200, 1000, 0], over: 0, over_text: '', problem: '', welcomed: true }),
    check_existing: { total: 1, existing: 0, folder: '' },
    check_start: { need_bytes: 1e9, free_bytes: 5e11, seconds: 60, enough: true, text: 'Needs about 1.0 GB; 500 GB free.' },
    estimate: a => ({
      files: a.specs.map(() => ({ known: true, bytes: 3.4e9, temp_bytes: 0, seconds: 105 })),
      bytes: 3.4e9 * a.specs.length, seconds: 105 * a.specs.length, free: 5e11, fits: true, large: false,
    }),
    cancel: null, cancel_all: null, remove_job: null, retry: null,
  };
  let nextId = 1;
  const calls = [];
  const fake = window.fake = {
    answers, calls, open: null, jobs: {}, kept: [],
    // the core's own events carry their value in `data`; the shell's are the value itself
    emit(name, data) { (listeners[name] || []).forEach(f => f({ payload: ['job', 'result', 'removed'].includes(name) ? { data } : data })); },
    show(change) { fake.emit('copy-view', answers.copy_view = { ...answers.copy_view, ...change }); },
    job(id, change) {
      Object.assign(fake.jobs[id], change);
      fake.emit('job', { ...fake.jobs[id] });
    },
    finish(id, outcome, result = {}) {
      const j = fake.jobs[id];
      const r = {
        id, kind: j.kind, name: j.name, input: j.input, preset: j.preset, outcome, output: '', outputs: [],
        out_dir: j.spec.out_dir, duration_ms: 61000, detail: '', ...result,
      };
      // the core sends the last job state first, then the result
      fake.job(id, { state: outcome, pct: outcome === 'done' ? 100 : j.pct, message: result.error || '' });
      fake.kept.unshift({ id, name: '', ended: 1766570000 + id, spec: j.spec, result: r });
      fake.emit('result', r);
    },
  };
  answers.submit = ({ spec }) => {
    const id = nextId++, input = spec.input || spec.iso || spec.host;
    fake.jobs[id] = { id, kind: spec.kind, spec, name: input.split(/[\\/]/).pop(), input, preset: 'preset', state: 'queued', pct: 0, message: '', elapsed_ms: 0, left: '' };
    setTimeout(() => fake.emit('job', { ...fake.jobs[id] }));
    return id;
  };
  window.__TAURI__ = {
    core: {
      async invoke(cmd, args) {
        calls.push([cmd, args]);
        if (!(cmd in answers)) throw new Error(`fake-tauri.js has no answer for ${cmd}`);
        const a = answers[cmd];
        if (a instanceof Error) throw a.message;  // Tauri rejects with the command's error text
        return typeof a === 'function' ? a(args) : a;
      },
    },
    event: { listen: async (name, f) => { (listeners[name] ||= []).push(f); } },
    dialog: { open: async () => fake.open },
    notification: { isPermissionGranted: async () => true, sendNotification() {} },
    webview: { getCurrentWebview: () => ({ onDragDropEvent() {} }) },
  };
})();
