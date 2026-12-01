#!/usr/bin/env node
// Re-extract the exact tracked Rust module and independently check the proof.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';

const here = path.dirname(fileURLToPath(import.meta.url));
const source = path.resolve(here, '../../../substrate/kbd-runtime/src/receipt_kernel.rs');
const [toolDir, leanDir, outputDir] = process.argv.slice(2).map(p => path.resolve(p));
if (!toolDir || !leanDir || !outputDir) throw new Error('usage: verify.mjs TOOL_DIR LEAN_DIR NEW_OUTPUT_DIR');
fs.mkdirSync(outputDir, { mode: 0o700 });
const mac = process.platform === 'win32' ? '.exe' : '';
const lean = path.join(leanDir, 'bin', 'lean' + mac);
const charon = path.join(toolDir, 'charon' + mac);
const aeneas = path.join(toolDir, 'aeneas' + mac);
const sha = p => createHash('sha256').update(fs.readFileSync(p)).digest('hex');
const baseEnv = { ...process.env, PATH: toolDir + path.delimiter + process.env.PATH };
function run(command, args, env = baseEnv) {
  const p = spawnSync(command, args, { cwd: outputDir, env, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 });
  process.stderr.write(p.stderr ?? '');
  if (p.error || p.status !== 0) throw new Error(`${path.basename(command)} failed: ${p.error ?? p.status}\n${p.stdout ?? ''}`);
  return p.stdout ?? '';
}
const tools = {
  lean: run(lean, ['--version']).trim(),
  aeneas: run(aeneas, ['-version']).trim(),
  charon: run(charon, ['version']).trim(),
  rustToolchain: run(charon, ['toolchain-version']).trim(),
};
if (!tools.lean.includes('version 4.36.0') || !tools.aeneas.includes('b434e6e') ||
    tools.rustToolchain !== 'nightly-2026-11-25') throw new Error('Verification toolchain differs from documented pins');

const inputSha = sha(source);
run(charon, ['rustc', '--preset=aeneas', '--sysroot', 'default', '--dest-file', 'receipt_kernel.llbc',
  '--', '--crate-name', 'receipt_kernel', '--crate-type', 'lib', '--edition', '2021', source]);
run(aeneas, ['-backend', 'lean', '-namespace', 'ReceiptKernel', '-dest', '.',
  '-warnings-as-errors', '-abort-on-error', 'receipt_kernel.llbc']);
const extracted = 'ReceiptKernel.lean';
if (!fs.existsSync(path.join(outputDir, extracted))) throw new Error('Missing extracted production definitions');
if (sha(source) !== inputSha) throw new Error('Rust source changed during extraction');

for (const f of ['KbdReceipt.lean', 'ProductionProof.lean']) {
  fs.copyFileSync(path.join(here, f), path.join(outputDir, f), fs.constants.COPYFILE_EXCL);
}
const env = { ...baseEnv, LEAN_PATH: [outputDir, process.env.LEAN_PATH].filter(Boolean).join(path.delimiter) };
let log = '';
for (const file of [extracted, 'KbdReceipt.lean', 'ProductionProof.lean']) {
  log += run(lean, ['-DwarningAsError=true', '-o', file.replace(/\.lean$/, '.olean'), file], env);
}
const expected = [
  'KbdReceipt.reject_mismatched_scope', 'KbdReceipt.unrelated_item_unchanged', 'KbdReceipt.replay_noop',
  'KbdReceipt.one_step_progress', 'KbdReceipt.no_premature_close', 'KbdReceipt.complete_batch_can_close',
  'ReceiptProductionProof.scope_gate', 'ReceiptProductionProof.close_gate', 'ReceiptProductionProof.no_close_with_open_item',
];
const supported = new Set(['propext', 'Quot.sound', 'Classical.choice']);
for (const name of expected) {
  const line = log.split('\n').find(l => l.startsWith(`'${name}' `));
  if (!line) throw new Error('Missing axiom audit for ' + name);
  if (line.endsWith('does not depend on any axioms')) continue;
  const axioms = line.match(/depends on axioms: \[([^\]]*)\]$/)?.[1]?.split(',').map(a => a.trim());
  if (!axioms || axioms.some(a => !supported.has(a))) throw new Error('Unexpected proof assumption: ' + line);
}
fs.writeFileSync(path.join(outputDir, 'lean-check.txt'), log);
let artifacts = Object.fromEntries([extracted, 'KbdReceipt.lean', 'ProductionProof.lean', 'lean-check.txt']
  .map(f => [f, sha(path.join(outputDir, f))]));
fs.writeFileSync(path.join(outputDir, 'receipt.json'), JSON.stringify({ status:'PASS', inputSha, tools, artifacts }, null, 2) + '\n');
process.stdout.write(log);
