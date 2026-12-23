#!/usr/bin/env node
// B4/B5 only. Exercise installed programs as processes. No source tree is modified.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join } from 'node:path';

const [skills, clients] = process.argv.slice(2);
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const engine = 'brain/service/src/engine.rs';
const inputs = ['Cargo.toml', 'Cargo.lock', 'brain/service/Cargo.toml', 'brain/service/src/main.rs', engine];
let scenario = 'SK-02';
let step = 'approved absolute roots';
let scratch;
function expect(ok, label) {
  step = label;
  if (!ok) throw new Error();
}
function invoke(command, cwd, paths, request, exit = 0, rejection) {
  const script = command === 'context' ? 'rust-context-builder/scripts/context.mjs' :
    'rust-diagnostic-reasoning/scripts/decision.mjs';
  step = command + ' ' + (rejection ?? 'positive');
  const result = spawnSync(process.execPath, [join(skills, script), ...paths], {
    cwd, input: JSON.stringify(request), encoding: 'utf8', timeout: 15000,
    maxBuffer: 1048576, env: { PATH: dirname(process.execPath) },
  });
  expect(!result.error && result.status === exit && !result.signal, step + ' exit');
  expect((exit ? result.stdout : result.stderr) === '', step + ' output channel');
  const output = exit ? result.stderr : result.stdout;
  expect(!output.includes('PRS_PRIVATE_CANARY') && !output.includes(cwd), step + ' redaction');
  const doc = JSON.parse(output);
  expect(doc.schemaVersion === 1 && doc.error === rejection, step + ' contract');
  return doc;
}
function evidence(data) {
  console.log(JSON.stringify({ scenario, verdict: 'PASS', scope: 'installed CLI behavior', ...data }));
}

try {
  expect(process.argv.length === 4 && [skills, clients].every(p => isAbsolute(p)), step);
  const { frozen } = JSON.parse(readFileSync(new URL('./contract.json', import.meta.url), 'utf8'));
  const request = {
    workspace: 'freefall', revision: frozen.consumer, target: frozen.host,
    toolchain: frozen.toolchain, features: frozen.features, requirement: 'PRS-T01',
    symbols: ['stop', 'Pending'],
  };
  // Given an actual multi-crate service, when selecting the stop path, cite exact files and declarations.
  const context = invoke('context', clients, inputs, request);
  const stop = context.entryPoints.find(e => e.path === engine && e.symbol === 'stop' && e.kind === 'declaration');
  const source = readFileSync(join(clients, engine), 'utf8');
  expect(stop && /\bfn\s+stop\b/.test(source.split('\n')[stop.line - 1]), 'current stop declaration');
  expect(context.packages.some(p => p.name?.value === 'freefall-rs') && context.packages.length === 2 &&
    context.omissions.length === 0 && context.sources.length === inputs.length, 'selected package scope');
  for (const path of inputs) {
    expect(context.sources.find(s => s.path === path)?.sha256 === hash(readFileSync(join(clients, path))), 'source digest');
  }
  const current = { ...request, expectedDigest: context.digest };
  invoke('context', clients, inputs, current);
  invoke('context', clients, inputs, { ...current, target: 'aarch64-apple-darwin' }, 2, 'stale');
  invoke('context', clients, inputs, { ...current, features: [...request.features, 'changed'] }, 2, 'stale');
  invoke('context', clients, [...inputs, '../outside.rs'], request, 2, 'denied');
  invoke('context', clients, inputs, { ...request, command: 'cargo clippy' }, 2, 'denied');

  // All induced filesystem changes are confined to a new temporary copy.
  scratch = mkdtempSync(join(tmpdir(), 'prs-context-'));
  const root = join(scratch, 'scope');
  for (const name of inputs) {
    mkdirSync(dirname(join(root, name)), { recursive: true });
    copyFileSync(join(clients, name), join(root, name));
  }
  writeFileSync(join(scratch, 'outside.rs'), '// PRS_PRIVATE_CANARY\n');
  symlinkSync(join(scratch, 'outside.rs'), join(root, 'linked.rs'));
  invoke('context', root, [...inputs, 'linked.rs'], request, 2, 'denied');
  const drift = source.replace(/\bfn\s+stop\s*\(/, 'fn stop(extra: bool, ');
  expect(drift !== source, 'signature control altered the copy');
  writeFileSync(join(root, engine), drift + '\n// PRS_PRIVATE_CANARY\n');
  invoke('context', root, inputs, current, 2, 'stale');
  const refreshed = invoke('context', root, inputs, request);
  expect(refreshed.digest !== context.digest && refreshed.sources.find(s => s.path === engine)?.sha256 ===
    hash(readFileSync(join(root, engine))), 'refresh changed evidence');
  evidence({ contextDigest: context.digest, sourceCount: inputs.length, stopLine: stop.line,
    rejected: ['feature drift', 'target drift', 'signature drift', 'traversal', 'external link', 'compiler request'] });

  scenario = 'SK-03';
  // Illustrative saved editor input only. No compiler runs or claims about Freefall diagnostics.
  writeFileSync(join(root, 'sample.rs'), [
    'struct Owner(std::sync::Mutex<u8>);',
    'async fn wait_for_job(owner: &Owner) {',
    '    let guard = owner.0.lock().unwrap();',
    '    std::future::pending::<()>().await;',
    '    drop(guard);',
    '}',
  ].join('\n'));
  const sample = invoke('context', root, ['Cargo.toml', 'Cargo.lock', 'sample.rs'], {
    ...request, workspace: 'editor-sample', requirement: 'PRS-D01', symbols: ['guard'],
    revision: hash(readFileSync(join(root, 'sample.rs'))),
  });
  const editor = { context: sample, origin: 'editor', code: 'NON_SEND', owner: 'Owner', value: 'guard',
    symbol: 'guard', path: 'sample.rs', line: 3, related: [{ path: 'sample.rs', line: 4 }],
    strategy: 'snapshot-revalidate' };
  const decision = invoke('decision', root, [], editor);
  expect(decision.diagnosticOrigin === 'editor' && decision.owner === 'Owner' && decision.value === 'guard' &&
    decision.evidenceRefs.length === 2 && decision.evidenceRefs[0].endsWith('#L3') &&
    decision.evidenceRefs[1].endsWith('#L4') && decision.alternatives.includes('local-owner') &&
    decision.chosen === editor.strategy && /grant generation/i.test(decision.tradeoffs[0]), 'ownership and revalidation rationale');
  for (const strategy of ['blanket-lock', 'clone-only']) {
    invoke('decision', root, [], { ...editor, strategy }, 1, 'unsupported-strategy');
  }
  invoke('decision', root, [], { ...editor, line: 42 }, 2, 'invalid-or-unbound-evidence');
  evidence({ diagnostic: 'illustrative NON_SEND editor input', decisionId: decision.decisionId,
    rejected: ['blanket lock', 'clone alone', 'unbound primary span'] });

  scenario = 'SK-04';
  const proposed = { context, symbol: 'stop', path: engine, line: stop.line, origin: 'source-inspection',
    code: 'STOP_ACK', owner: 'Brain', value: 'job', strategy: 'reconcile' };
  const answer = invoke('decision', clients, [], proposed);
  expect(answer.contextDigest === context.digest && answer.evidenceRefs[0] === engine + '@' + frozen.consumer + '#L' + stop.line &&
    answer.stages.join('/') === 'approval/dispatch/acknowledgement/independently observed effect' &&
    /no post/i.test(answer.stopBeforePost) && /unknown effect/i.test(answer.stopAwaitingAck) &&
    /do not replay/i.test(answer.stopAwaitingAck) && /fresh observation/i.test(answer.tradeoffs[0]) &&
    answer.invalidationTriggers.length > 0, 'distinguish confirmed stop from uncertain effect');
  invoke('decision', clients, [], { ...proposed, strategy: 'assume-no-post' }, 1, 'unsupported-strategy');
  invoke('decision', clients, [], { ...proposed, context: { ...context, features: ['changed'] } }, 2, 'invalid-or-unbound-evidence');
  evidence({ decisionId: answer.decisionId, rejected: ['assumed zero posts', 'stale context digest'] });
} catch {
  console.error(JSON.stringify({ scenario, verdict: 'FAIL', step }));
  process.exitCode = 1;
} finally {
  if (scratch) rmSync(scratch, { recursive: true, force: true });
}
