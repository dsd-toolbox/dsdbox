'use strict';
// Runs in the page before shell.js: a stand-in for the Tauri API, so the real shell.js and app.js are tested.
// `window.fake` is the test's side: `answers` holds what each command returns, `emit` sends a core event.
(() => {
  const listeners = {};
  const answers = {
    default_output: '/home/user/Music/dsdbox', demo_files: [], take_open_file: null,
    snapshot: { jobs: [], results: [] }, file_size: 150e6, open_folder: null, show_log: null, quit: null,
    measure_status: { tool: { installed: false, problem: '' }, converters: [] },
    ps3_status: { reachable: false, message: '', tool: { installed: true, problem: '' } },
    check_existing: { total: 1, existing: 0, folder: '' },
    check_start: { need_bytes: 1e9, free_bytes: 5e11, seconds: 60, enough: true, text: 'Needs about 1.0 GB; 500 GB free.' },
    estimate: a => ({
      files: a.specs.map(() => ({ known: true, bytes: 3.4e9, temp_bytes: 0, seconds: 105 })),
      bytes: 3.4e9 * a.specs.length, seconds: 105 * a.specs.length, free: 5e11, fits: true, large: false,
    }),
    lookup_iso: null, lookup_ps3: null, lookup_cancel: null, cancel: null, cancel_all: null, remove_job: null, retry: null,
  };
  let nextId = 1;
  const calls = [];
  const fake = window.fake = {
    answers, calls, open: null, jobs: {},
    emit(name, data) { (listeners[name] || []).forEach(f => f({ payload: name === 'open-file' || name === 'menu' ? data : { data } })); },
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
