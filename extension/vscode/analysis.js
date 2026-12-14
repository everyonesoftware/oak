'use strict';

const { spawn } = require('child_process');
const path = require('path');
const vscode = require('vscode');

const maxInput = 1024 * 1024;
const maxOutput = 4 * 1024 * 1024;
const maxChildren = 2;
const maxPending = 32;
const debounce = 175;
const timeout = 3000;

function analyze(root, text, callback) {
  const child = spawn(path.join(root, 'bin', 'oak.exe'), ['editor'], {
    cwd: root,
    shell: false,
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'ignore'],
  });
  let stopped = false;
  let size = 0;
  const chunks = [];
  function stop() {
    if (stopped) return;
    stopped = true;
    child.kill();
  }
  const timer = setTimeout(stop, timeout);
  child.stdout.on('data', chunk => {
    if (stopped) return;
    size += chunk.length;
    if (size > maxOutput) stop();
    else chunks.push(chunk);
  });
  child.on('error', stop);
  child.stdin.on('error', stop);
  child.once('close', code => {
    clearTimeout(timer);
    let data;
    if (!stopped && code === 0) {
      try {
        const value = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        if (Array.isArray(value.diagnostics) && Array.isArray(value.symbols) && Array.isArray(value.references)) data = value;
      } catch { /* A failed analysis is not an Oak source error. */ }
    }
    callback(data);
  });
  child.stdin.end(text, 'utf8');
  return stop;
}

function fromSite(doc, site, clamp = true) {
  if (!Number.isInteger(site?.line) || !Number.isInteger(site.column) || site.line < 1 || site.line > doc.lineCount || site.column < 1) return undefined;
  // Oak counts ASCII columns before a token (non-ASCII only survives inside line comments).
  const column = site.column - 1;
  return new vscode.Position(site.line - 1, clamp ? Math.min(column, doc.lineAt(site.line - 1).text.length) : column);
}

function diagnostic(doc, entry) {
  const start = fromSite(doc, entry?.site);
  if (!start || typeof entry.message !== 'string') return undefined;
  const suffix = doc.lineAt(start.line).text.slice(start.character);
  const token = /^(?:[A-Za-z_][A-Za-z0-9_]*|[0-9]+|->|:=|<=|>=|==|!=|\|\||&&|.)/u.exec(suffix)?.[0];
  const end = start.translate(0, token?.length ?? 0);
  const result = new vscode.Diagnostic(new vscode.Range(start, end), entry.message, vscode.DiagnosticSeverity.Error);
  result.source = 'Oak';
  return result;
}

class Analysis {
  constructor(root) {
    this.root = root;
    this.supported = process.platform === 'win32' && process.arch === 'x64';
    this.diagnostics = vscode.languages.createDiagnosticCollection('oak');
    this.states = new Map();
    this.queue = new Set();
    this.active = 0;
    this.disposed = false;
  }

  current(state) {
    const { key, doc, version } = state;
    return !this.disposed && this.states.get(key) === state && !doc.isClosed && doc.languageId === 'oak' && doc.version === version;
  }

  state(doc) {
    const key = doc.uri.toString();
    const previous = this.states.get(key);
    if (previous?.doc === doc && previous.version === doc.version) return previous;
    if (previous) this.cancel(previous);
    const state = { key, doc, version: doc.version };
    this.states.set(key, state);
    return state;
  }

  schedule(doc) {
    if (!this.supported || doc.languageId !== 'oak') return;
    const state = this.state(doc);
    if (!state.promise && !state.timer) state.timer = setTimeout(() => this.request(doc), debounce);
  }

  request(doc) {
    if (!this.supported || this.disposed || doc.isClosed || doc.languageId !== 'oak') return Promise.resolve(undefined);
    const state = this.state(doc);
    if (state.promise) return state.promise;
    clearTimeout(state.timer);
    state.timer = undefined;
    if (this.queue.size >= maxPending) return Promise.resolve(undefined);
    state.promise = new Promise(resolve => { state.resolve = resolve; });
    this.queue.add(state);
    this.pump();
    return state.promise;
  }

  pump() {
    while (!this.disposed && this.active < maxChildren && this.queue.size) {
      const state = this.queue.values().next().value;
      this.queue.delete(state);
      if (!this.current(state)) {
        state.resolve(undefined);
        continue;
      }
      const { doc } = state;
      const last = doc.lineAt(doc.lineCount - 1).range.end;
      if (doc.offsetAt(last) > maxInput) {
        state.resolve(undefined);
        this.diagnostics.delete(doc.uri);
        continue;
      }
      const text = doc.getText();
      if (Buffer.byteLength(text, 'utf8') > maxInput) {
        state.resolve(undefined);
        this.diagnostics.delete(doc.uri);
        continue;
      }
      this.active++;
      const finish = data => {
        this.active--;
        state.stop = undefined;
        if (this.current(state)) {
          this.diagnostics.set(doc.uri, data?.diagnostics.map(entry => diagnostic(doc, entry)).filter(Boolean) ?? []);
          state.resolve(data);
        } else state.resolve(undefined);
        this.pump();
      };
      try {
        state.stop = analyze(this.root, text, finish);
      } catch { finish(undefined); }
    }
  }

  cancel(state) {
    clearTimeout(state.timer);
    this.queue.delete(state);
    state.resolve?.(undefined);
    state.stop?.();
  }

  close(doc) {
    const state = this.states.get(doc.uri.toString());
    if (!state || state.doc !== doc) return;
    this.cancel(state);
    this.states.delete(state.key);
    this.diagnostics.delete(doc.uri);
  }

  dispose() {
    this.disposed = true;
    for (const state of this.states.values()) this.cancel(state);
    this.states.clear();
    this.diagnostics.dispose();
  }
}

module.exports = { Analysis, fromSite, maxInput };
