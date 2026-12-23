#!/usr/bin/env node
// Paths are an operator-supplied allowlist. Never take a root or a filename from stdin.
import { createHash } from 'node:crypto';
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, realpathSync } from 'node:fs';
import { join, relative } from 'node:path';

const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const identifier = /^[A-Za-z_][A-Za-z0-9_]{0,79}$/;
const key = /^[A-Za-z0-9][A-Za-z0-9_.+-]{0,79}$/;
const valid = (item, rule) => typeof item === 'string' && rule.test(item);
function refuse(reason) {
  throw new Error(reason);
}

async function request() {
  const chunks = [];
  let bytes = 0;
  for await (const chunk of process.stdin) {
    bytes += chunk.length;
    if (bytes > 16384) refuse('truncated');
    chunks.push(chunk);
  }
  const r = JSON.parse(Buffer.concat(chunks).toString());
  const allowed = ['workspace', 'revision', 'target', 'toolchain', 'features', 'requirement', 'symbols', 'expectedDigest'];
  if (Object.keys(r).some(k => !allowed.includes(k))) refuse('denied');
  if (!['workspace', 'target', 'toolchain', 'requirement'].every(k => valid(r[k], key)) ||
      !valid(r.revision, /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/) ||
      ('expectedDigest' in r && !valid(r.expectedDigest, /^[a-f0-9]{64}$/)) ||
      !Array.isArray(r.features) || r.features.length > 64 || !r.features.every(f => valid(f, key)) ||
      !Array.isArray(r.symbols) || !r.symbols.length || r.symbols.length > 16 ||
      !r.symbols.every(s => valid(s, identifier))) refuse('invalid');
  return r;
}

function source(root, path, remaining) {
  const parts = path.split('/');
  const name = parts.at(-1);
  if (path.length > 240 || !parts.every(s => valid(s, key)) ||
      parts.some(s => /^(target|node_modules|private|secrets?|credentials?|vendor)$/i.test(s)) ||
      !/^(?:Cargo\.(?:toml|lock)|rust-toolchain(?:\.toml)?|[A-Za-z0-9_-]+\.rs)$/.test(name)) refuse('denied');
  let current = root;
  for (const part of parts) {
    current = join(current, part);
    if (lstatSync(current).isSymbolicLink()) refuse('denied');
  }
  const location = relative(root, realpathSync(current));
  if (location.split('\\').join('/') !== path) refuse('denied');
  const fd = openSync(current, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1) refuse('denied');
    if (stat.size > Math.min(1024 * 1024, remaining)) refuse('truncated');
    const bytes = readFileSync(fd);
    if (bytes.length !== stat.size || bytes.includes(0)) refuse('stale');
    return bytes;
  } finally {
    closeSync(fd);
  }
}

// A conservative index of simple declarations. Never emit raw lines or infer active cfg.
function manifest(lines, path) {
  let section = '';
  const pkg = { path, dependencies: [], declaredFeatures: [] };
  for (const [index, line] of lines.entries()) {
    const group = line.match(/^\s*\[([^\]]+)\]/);
    if (group) { section = group[1]; continue; }
    const field = line.match(/^\s*([\w-]+)(?:\.workspace)?\s*=\s*(.*)$/);
    if (!field || !key.test(field[1])) continue;
    const [, name, value] = field;
    if (['package', 'workspace.package'].includes(section) && ['name', 'edition', 'rust-version'].includes(name)) {
      const literal = value.match(/^["']([\w.+-]+)["']/)?.[1];
      if (literal && key.test(literal)) pkg[name] = { value: literal, line: index + 1 };
    }
    if (section === 'features') pkg.declaredFeatures.push({ name, line: index + 1 });
    if (/(^|\.)(dev-|build-)?dependencies$/.test(section)) pkg.dependencies.push({ name, line: index + 1 });
  }
  return pkg;
}

async function run() {
  const r = await request();
  const paths = [...new Set(process.argv.slice(2))].sort();
  if (!paths.includes('Cargo.toml') || !paths.some(p => p.endsWith('.rs'))) refuse('missing');
  if (paths.length > 48) refuse('truncated');
  const root = realpathSync(process.cwd());
  const symbols = [...new Set(r.symbols)].sort();
  const entryPoints = [], sources = [], packages = [], omissions = [];
  let remaining = 4194304;
  for (const path of paths) {
    const bytes = source(root, path, remaining);
    remaining -= bytes.length;
    const lines = bytes.toString('utf8').split('\n');
    sources.push({ path, sha256: sha(bytes), lines: lines.length });
    if (path.endsWith('Cargo.toml')) packages.push(manifest(lines, path));
    if (!path.endsWith('.rs')) continue;
    const names = new RegExp('\\b(' + symbols.join('|') + ')\\b', 'g');
    let count = 0;
    for (const [index, line] of lines.entries()) {
      if (/^\s*\/\//.test(line)) continue;
      for (const hit of line.matchAll(names)) {
        if (++count > 64) break;
        const prefix = line.slice(0, hit.index);
        const kind = /\b(fn|trait|type|struct|enum|mod|const|static)\s+$/.test(prefix) ? 'declaration' : 'reference';
        entryPoints.push({ path, line: index + 1, column: hit.index + 1, symbol: hit[1], kind });
      }
      if (count > 64) { omissions.push({ path, reason: 'symbol-limit' }); break; }
    }
  }
  for (const symbol of symbols) {
    if (!entryPoints.some(e => e.symbol === symbol)) omissions.push({ symbol, reason: 'missing-symbol' });
  }
  if (!paths.includes('Cargo.lock')) omissions.push({ reason: 'lockfile-not-supplied' });
  const result = {
    schemaVersion: 1, workspace: r.workspace, revision: r.revision, packages,
    targets: [r.target], toolchain: r.toolchain, features: [...new Set(r.features)].sort(),
    requirementIds: [r.requirement], symbols, entryPoints, sources, omissions,
    constraints: ['operator-selected inputs', 'lexical references only', 'feature resolution provisional', 'compiler probes deferred'],
  };
  const payload = JSON.stringify(result);
  if (Buffer.byteLength(payload) > 96000) refuse('truncated');
  const digest = sha(payload);
  if (r.expectedDigest && r.expectedDigest !== digest) refuse('stale');
  console.log(JSON.stringify({ ...result, digest }));
}

run().catch(error => {
  const reason = error.code === 'ENOENT' ? 'missing' :
    ['denied', 'stale', 'missing', 'truncated'].includes(error.message) ? error.message : 'invalid';
  console.error(JSON.stringify({ schemaVersion: 1, error: reason }));
  process.exitCode = 2;
});
