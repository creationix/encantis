// Gives the extension's bundled language servers the messages the TypeScript
// server was given in the sessions `bun crates/tools/lsp-oracle.ts` recorded
// (target/oracle/lsp/driver, see crates/tools/README.md), and compares what
// they send with what it sent. The servers are the bundles as a .vsix ships
// them: build them first (`bun run build:ext`).
//
//   node packages/extension/test/replay.mjs [desktop] [web] [--sample <n>] [-v] [session file or directory ...]
//
// desktop: dist/node/server.js, started as VS Code starts it (a process, on
//   stdin and stdout), reading the disk. It is given the sessions of files on
//   disk. It asks the client for the workspace's files (encantis/findFiles)
//   where the recorded server was given them: it is answered with what that
//   one was given, and those requests are not compared.
// web: dist/web/server.js, run as the worker's script with a stand-in for
//   the worker (`self`), given the module's bytes as the web extension gives
//   them. It is given the sessions of a web editor's files, in which the
//   recorded server asked the client for its files as this one does: they
//   are compared whole, the requests it makes of the client too.
// --sample <n>: every n-th session only. -v: every difference, not the first
//   three of each feature.
//
// What is compared is what crates/encantis-lsp/tests/support/replay.rs
// compares: for each message of the client and what follows it up to the
// next, the answer to each request by its id, the notifications in order for
// each document, and the requests the server makes. A `resultId` is left
// out: it is the time.

import { spawn } from 'node:child_process';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDeepStrictEqual } from 'node:util';
import { gunzipSync } from 'node:zlib';

const here = dirname(fileURLToPath(import.meta.url));
const dist = resolve(here, '..', 'dist');
const repo = resolve(here, '..', '..', '..');

const args = process.argv.slice(2);
const verbose = args.includes('-v');
const sampleAt = args.indexOf('--sample');
const sample = sampleAt >= 0 ? Number(args.splice(sampleAt, 2)[1]) : 1;
const modes = ['desktop', 'web'].filter((m) => args.includes(m));
if (modes.length === 0) modes.push('desktop', 'web');
let paths = args.filter((a) => !['desktop', 'web', '-v'].includes(a));
if (paths.length === 0) paths = [join(repo, 'target/oracle/lsp/driver')];

function sessionFiles(path, found = []) {
  if (statSync(path).isDirectory()) {
    for (const name of readdirSync(path).sort()) sessionFiles(join(path, name), found);
  } else if (path.endsWith('.jsonl') || path.endsWith('.jsonl.gz')) {
    found.push(path);
  }
  return found;
}

// --- A session: its steps, and what the TypeScript server sent in each ---

function newSent() {
  return { answers: new Map(), notifications: new Map(), requests: [] };
}

function add(sent, message) {
  if (message.method !== undefined && message.id !== undefined) {
    sent.requests.push(message);
  } else if (message.method !== undefined) {
    const key = `${message.method} ${typeof message.params?.uri === 'string' ? message.params.uri : ''}`;
    if (!sent.notifications.has(key)) sent.notifications.set(key, []);
    sent.notifications.get(key).push(message);
  } else if (message.id !== undefined) {
    const { jsonrpc: _, id, ...answer } = message;
    if (answer.result && typeof answer.result === 'object' && !Array.isArray(answer.result)) {
      const { resultId: __, ...result } = answer.result;
      answer.result = result;
    }
    sent.answers.set(JSON.stringify(id), answer);
  }
}

function readSession(file) {
  const bytes = readFileSync(file);
  const text = (file.endsWith('.gz') ? gunzipSync(bytes) : bytes).toString('utf8');
  const lines = text.split('\n').filter((l) => l.trim() !== '').map((l) => JSON.parse(l));
  const header = lines[0];
  const steps = [];
  const clientAnswers = new Map();
  const methods = new Map();
  // What the recorded server's host was asked, by what ("readFile /a.ents"):
  // each answer with the step it was given in
  const host = new Map();
  for (const line of lines.slice(1)) {
    if (line.in) {
      if (line.in.method !== undefined) {
        if (line.in.id !== undefined) methods.set(JSON.stringify(line.in.id), line.in.method);
        steps.push({ message: line.in, theirs: newSent() });
      } else if (line.in.id !== undefined) {
        clientAnswers.set(JSON.stringify(line.in.id), line.in);
      }
    } else if (line.out) {
      if (steps.length > 0) add(steps[steps.length - 1].theirs, line.out);
    } else if (line.host) {
      const key = `${line.host} ${typeof line.arg === 'string' ? line.arg : JSON.stringify(line.arg)}`;
      if (!host.has(key)) host.set(key, []);
      host.get(key).push({ step: Math.max(steps.length - 1, 0), result: line.result });
    }
  }
  return { name: header.session, web: header.web === true, steps, clientAnswers, methods, host };
}

// What the recorded host answered at a step: the answer of that step, or
// the last one before it
function hostAnswer(session, key, step) {
  const lines = session.host.get(key);
  if (!lines) return undefined;
  const before = lines.filter((line) => line.step <= step);
  return (before.length > 0 ? before[before.length - 1] : lines[0]).result;
}

// The client's answer to a request of the server's, at a step
function clientAnswer(session, step, request) {
  if (!session.web && request.method === 'encantis/findFiles') {
    const key = [...session.host.keys()].find((k) => k.startsWith('findFiles '));
    return { jsonrpc: '2.0', id: request.id, result: key ? hostAnswer(session, key, step) : [] };
  }
  return session.clientAnswers.get(JSON.stringify(request.id));
}

// --- The desktop server: a process ---

function desktopServer() {
  const child = spawn(process.execPath, [join(dist, 'node', 'server.js'), '--stdio'], { stdio: ['pipe', 'pipe', 'pipe'] });
  let stderr = '';
  child.stderr.on('data', (chunk) => {
    stderr += chunk;
  });
  let pending = Buffer.alloc(0);
  const queue = [];
  let wake;
  let closed = false;
  child.stdout.on('data', (chunk) => {
    pending = Buffer.concat([pending, chunk]);
    for (;;) {
      const head = pending.indexOf('\r\n\r\n');
      if (head < 0) break;
      const length = Number(/Content-Length: (\d+)/.exec(pending.subarray(0, head).toString())[1]);
      if (pending.length < head + 4 + length) break;
      queue.push(JSON.parse(pending.subarray(head + 4, head + 4 + length).toString()));
      pending = pending.subarray(head + 4 + length);
    }
    wake?.();
  });
  child.on('close', () => {
    closed = true;
    wake?.();
  });
  const write = (message) => {
    const text = JSON.stringify(message);
    child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
  };
  const next = async () => {
    while (queue.length === 0) {
      if (closed) throw new Error(`the server ended: ${stderr.trim()}`);
      await new Promise((done) => {
        wake = done;
      });
    }
    return queue.shift();
  };
  let syncs = 0;
  return {
    // Gives the server a message, and gives what it sent because of it. The
    // server takes one message at a time, so everything a message makes it
    // send is sent before its answer to a request that follows: one of a
    // method it does not have, which it refuses.
    async step(message, answer) {
      const out = [];
      write(message);
      for (;;) {
        const sync = `sync:${syncs++}`;
        write({ jsonrpc: '2.0', id: sync, method: 'encantis/sync' });
        let asked = 0;
        for (;;) {
          const sent = await next();
          if (sent.id === sync) {
            if (sent.error?.code !== -32601) throw new Error(`encantis/sync was answered ${JSON.stringify(sent)}`);
            break;
          }
          out.push(sent);
          if (sent.method !== undefined && sent.id !== undefined) {
            const reply = answer(sent);
            if (reply) {
              write(reply);
              asked++;
            }
          }
        }
        if (asked === 0) return out;
      }
    },
    end() {
      child.stdin.end();
      child.kill();
    },
  };
}

// --- The web server: the worker's script, with a stand-in for the worker ---

const webScript = modes.includes('web') ? readFileSync(join(dist, 'web', 'server.js'), 'utf8') : '';
const wasmBytes = modes.includes('web') ? new Uint8Array(readFileSync(join(dist, 'encantis.wasm'))) : undefined;

function webServer() {
  let out = [];
  const self = { postMessage: (message) => out.push(structuredClone(message)), onmessage: null };
  new Function('self', webScript)(self);
  self.onmessage({ data: { encantisWasm: wasmBytes } });
  return {
    async step(message, answer) {
      out = [];
      self.onmessage({ data: structuredClone(message) });
      for (let at = 0; at < out.length; at++) {
        const sent = out[at];
        if (sent.method !== undefined && sent.id !== undefined) {
          const reply = answer(sent);
          if (reply) self.onmessage({ data: structuredClone(reply) });
        }
      }
      return out;
    },
    end() {},
  };
}

// --- Comparing ---

const tallies = new Map();
const shown = new Map();
const differences = [];

function count(feature, same, describe) {
  if (!tallies.has(feature)) tallies.set(feature, { compared: 0, same: 0 });
  const tally = tallies.get(feature);
  tally.compared++;
  if (same) {
    tally.same++;
    return;
  }
  shown.set(feature, (shown.get(feature) ?? 0) + 1);
  if (verbose || shown.get(feature) <= 3) differences.push(describe());
}

const short = (value, most) => {
  const text = JSON.stringify(value) ?? 'nothing';
  return text.length > most ? `${text.slice(0, most)}…` : text;
};

function compare(mode, session, i, step, ours, exact) {
  const place = (what) => `${mode} ${session.name} step ${i} ${what}\n  in:     ${short(step.message, 400)}`;
  const theirs = step.theirs;
  for (const id of new Set([...theirs.answers.keys(), ...ours.answers.keys()])) {
    const feature = session.methods.get(id) ?? '?';
    const [a, b] = [theirs.answers.get(id), ours.answers.get(id)];
    count(`${mode}: ${feature}`, isDeepStrictEqual(a, b), () => `${place(`${feature} id ${id}`)}\n  ts:     ${short(a, 1500)}\n  bundle: ${short(b, 1500)}`);
  }
  for (const key of new Set([...theirs.notifications.keys(), ...ours.notifications.keys()])) {
    const feature = key.split(' ')[0];
    const [a, b] = [theirs.notifications.get(key) ?? [], ours.notifications.get(key) ?? []];
    for (let n = 0; n < Math.max(a.length, b.length); n++) {
      count(`${mode}: ${feature}`, isDeepStrictEqual(a[n], b[n]), () => `${place(key)}\n  ts:     ${short(a[n], 1500)}\n  bundle: ${short(b[n], 1500)}`);
    }
  }
  // Where the server's files are not asked for as the recorded one's were,
  // its requests are numbered otherwise.
  const asked = (sent) => (exact ? sent.requests : sent.requests.map(({ id: _, ...request }) => request));
  const [theirRequests, ourRequests] = [asked(theirs), asked(ours)];
  for (let n = 0; n < Math.max(theirRequests.length, ourRequests.length); n++) {
    const [a, b] = [theirRequests[n], ourRequests[n]];
    const method = (a ?? b).method;
    count(`${mode}: (server asks) ${method}`, isDeepStrictEqual(a, b), () => `${place('request of the server')}\n  ts:     ${short(a, 600)}\n  bundle: ${short(b, 600)}`);
  }
}

const files = paths.flatMap((path) => sessionFiles(path)).filter((_, i) => i % sample === 0);
const sessions = { desktop: 0, web: 0 };
const started = performance.now();
for (const file of files) {
  const session = readSession(file);
  for (const mode of modes) {
    // The desktop server reads the disk, where a web editor's files are not;
    // the web server reads no disk.
    if ((mode === 'web') !== session.web) continue;
    sessions[mode]++;
    const server = mode === 'desktop' ? desktopServer() : webServer();
    // Where the recorded server was given its files by its host, this one
    // asks the client for them: those requests are not compared.
    const exact = mode === 'web';
    try {
      for (const [i, step] of session.steps.entries()) {
        const ours = newSent();
        for (const sent of await server.step(step.message, (request) => clientAnswer(session, i, request))) {
          if (!exact && sent.method?.startsWith('encantis/') && sent.id !== undefined) continue;
          add(ours, sent);
        }
        compare(mode, session, i, step, ours, exact);
        if (step.message.method === 'exit') break;
      }
    } catch (e) {
      count(`${mode}: (the server)`, false, () => `${mode} ${session.name}: ${e.stack ?? e}`);
    } finally {
      server.end();
    }
  }
}

for (const difference of differences) console.log(`${difference}\n`);
let [compared, same] = [0, 0];
for (const [feature, tally] of [...tallies].sort(([a], [b]) => (a < b ? -1 : 1))) {
  console.log(`${feature}: ${tally.same} of ${tally.compared} identical`);
  compared += tally.compared;
  same += tally.same;
}
console.log(`in all: ${same} of ${compared} identical, in ${sessions.desktop} sessions of the desktop server and ${sessions.web} of the web server, ${((performance.now() - started) / 1000).toFixed(0)} s`);
process.exit(same === compared ? 0 : 1);
