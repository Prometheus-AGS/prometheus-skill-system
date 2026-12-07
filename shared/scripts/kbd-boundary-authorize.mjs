#!/usr/bin/env node
// kbd-boundary-authorize.mjs — record the immutable boundary authorization
// event for a KBD value phase (VLBV CR-33, vlbv-r4-portability T6).
//
// The owner authorizes B4 (or a B5 repair) once the agreed implementation is
// complete. This writes an append-only event into
// .kbd-orchestrator/phases/<id>/boundary-authorization.json BEFORE the first
// attempt, so closure can tell runner output produced before authorization
// (passive evidence of early execution; report only, no guard) from output of
// the authorized boundary run. Boundaries: references/boundaries.md.
//
// Usage:
//   node kbd-boundary-authorize.mjs --phase <id> --authorizer <who> [--boundary B4|B5]
//        [--item <scenarioId>] [--reason <text>] [--project <dir>]
//        [--authorization <manifest> --signature <sig>]
// For unfrozen B5, print the exact scope with --print-authorization, then have
// the owner sign the file in namespace prometheus-kbd-scope-amendment.
// Ordering invariant: contract adopted (phase bound) < implementation complete
// < B4 authorized <= first attempt. A B4 event is refused once an attempt is
// recorded (boundary-results.json or an item-ledger attempt); a B5 event needs
// a prior B4 event and a recorded attempt. --item scopes a B5 event to the one
// scenario whose rerun it authorizes (issue #267; kbd-item-run.mjs).
// A focused B4 uses the native signed grant path instead of this local record.
// Exit: 0 recorded or ALREADY-AUTHORIZED; 1 usage/io; 2 phase not bound;
//       3 ordering violated.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { frozenRepairApproval, readLedger } from './lib/kbd-worklist.mjs';
import { legacyRepairDecision, readApproval, verifyApproval, withDecisionLock } from './lib/kbd-owner-decision.mjs';

const argv = process.argv.slice(2);
const opt = name => { const i = argv.indexOf(name); return i >= 0 ? argv[i + 1] : undefined; };
const fail = (code, message) => { process.stderr.write(`kbd-boundary-authorize: ${message}\n`); process.exit(code); };

const phase = opt('--phase');
const authorizer = opt('--authorizer');
const boundary = opt('--boundary') ?? 'B4';
const reason = opt('--reason') ?? '';
const item = opt('--item') ?? '';
if (!phase) fail(1, '--phase <registered id> is required');
if (!authorizer) fail(1, '--authorizer <who> is required');
if (!['B4', 'B5'].includes(boundary)) fail(1, '--boundary must be B4 or B5');
const focused = boundary === 'B4' && item !== '';
const authorization = opt('--authorization');
const signature = opt('--signature');
if (focused && (!authorization || !signature || authorization.startsWith('--') || signature.startsWith('--'))) {
  fail(1, 'focused B4 requires --item, --authorization and --signature');
}
if (!focused && boundary !== 'B5' && (argv.includes('--authorization') || argv.includes('--signature'))) {
  fail(1, '--authorization and --signature require focused B4 with --item');
}
if (boundary === 'B5' && !item) fail(1, 'B5 requires the exact --item being repaired');
if (argv.includes('--print-authorization') && boundary !== 'B5') fail(1, '--print-authorization requires B5');

let root = path.resolve(opt('--project') ?? process.cwd());
while (root !== path.dirname(root) && !fs.existsSync(path.join(root, '.kbd-orchestrator'))) root = path.dirname(root);
if (!fs.existsSync(path.join(root, '.kbd-orchestrator'))) fail(1, 'no .kbd-orchestrator above the working directory');

if (focused) {
  const manifestFile = path.resolve(authorization);
  let manifest;
  try {
    manifest = JSON.parse(fs.readFileSync(manifestFile, 'utf8'));
  } catch (error) {
    fail(1, `cannot read focused manifest: ${error.message}`);
  }
  if (manifest?.phaseId !== phase || manifest.scenarioId !== item || manifest.approver !== authorizer) {
    fail(1, 'focused manifest must name the requested phase, item, and authorizer');
  }
  const out = spawnSync('prometheus', ['kbd', '--path', root, 'validation', 'authorize-focus',
    '--authorization', manifestFile, '--signature', path.resolve(signature)],
  { encoding: 'utf8', timeout: 60_000, maxBuffer: 64 * 1024 * 1024 });
  if (out.error) fail(2, `cannot submit focused grant: ${out.error.message}`);
  process.stdout.write(out.stdout ?? '');
  process.stderr.write(out.stderr ?? '');
  process.exit(out.status ?? 2);
}

const status = spawnSync('prometheus', ['kbd', '--path', root, 'status', '--json'],
  {encoding: 'utf8', timeout: 60_000, maxBuffer: 64 * 1024 * 1024});
if (status.status !== 0) fail(2, 'cannot read canonical phase status');
const helper = fileURLToPath(new URL('./lib/kbd-phase-directory.mjs', import.meta.url));
const directory = spawnSync(process.execPath, [helper, root, phase], {input: status.stdout, encoding: 'utf8'});
if (directory.status !== 0) fail(2, directory.stderr?.trim() || 'cannot resolve registered phase directory');
const phaseDir = directory.stdout.trimEnd();
if (!fs.statSync(phaseDir, {throwIfNoEntry: false})?.isDirectory()) fail(1, `phase directory ${phaseDir} does not exist`);

const disposition = spawnSync('prometheus', ['kbd', '--path', root, 'phase', 'disposition', '--id', phase, '--json'], { encoding: 'utf8', timeout: 60_000 });
let binding;
try { binding = JSON.parse(disposition.stdout)?.binding; } catch { binding = null; }
const digest = binding?.contractDigest;
if (!digest) fail(2, `phase ${phase} has no bound contract (adopt it with kbd-contract-adopt.sh before authorizing a boundary)`);

const file = path.join(phaseDir, 'boundary-authorization.json');
const currentRecord = () => fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null;
const before = currentRecord();
const record = before === null ? { schemaVersion: 1, kind: 'kbd.boundary-authorization', phaseId: phase, events: [] } : JSON.parse(before);
if (record.kind !== 'kbd.boundary-authorization' || record.phaseId !== phase || !Array.isArray(record.events)) fail(1, `${file} is not a boundary authorization record for ${phase}`);
const ledgerDir = path.join(phaseDir, 'evidence', 'items');
const ledgerAttempt = fs.existsSync(ledgerDir) && fs.readdirSync(ledgerDir, { withFileTypes: true })
  .some(scenario => scenario.isDirectory() && !scenario.name.startsWith('_')
    && fs.readdirSync(path.join(ledgerDir, scenario.name), { withFileTypes: true })
      .some(attempt => attempt.isDirectory() && !attempt.name.startsWith('focused-')));
const resultsExist = fs.existsSync(path.join(phaseDir, 'boundary-results.json')) || ledgerAttempt;
if (item) {
  if (!Object.hasOwn(binding.scenarioDigests ?? {}, item)) fail(1, `--item ${item} is not a scenario of the bound contract`);
}
const priorB4 = record.events.find(e => e.boundary === 'B4');

let validationRepair;
let ownerApproval;
if (boundary === 'B4') {
  if (priorB4) {
    process.stdout.write(`ALREADY-AUTHORIZED phase=${phase} boundary=B4 at=${priorB4.authorizedAt} contract=${priorB4.contractDigest}\n`);
    process.exit(0);
  }
  if (resultsExist) fail(3, `an attempt is already recorded for ${phase}; B4 must be authorized before the first attempt`);
} else {
  const journal = binding.scenarioAdmission != null;
  if (!journal && !priorB4) fail(3, 'B5 needs a prior B4 authorization');
  if (!journal && !resultsExist) fail(3, 'B5 repairs a recorded boundary attempt; neither boundary-results.json nor an item attempt exists');
  let canonical;
  try { canonical = JSON.parse(status.stdout); } catch { fail(2, 'canonical phase status is not JSON'); }
  if (journal && !canonical.validationFreeze) fail(3, 'scenario repair requires the frozen inventory');
  if (canonical.validationFreeze) {
    if (authorization || signature || argv.includes('--print-authorization')) fail(1, 'frozen repair uses the canonical operator-signed amendment');
    let readiness;
    if (journal) {
      const out = spawnSync('prometheus', ['kbd', '--path', root, 'phase', 'readiness', '--id', phase, '--json'],
        { encoding: 'utf8', timeout: 60_000, maxBuffer: 64 * 1024 * 1024 });
      if (out.status !== 0) fail(3, out.stderr?.trim() || 'cannot read canonical repair selection');
      try { readiness = JSON.parse(out.stdout); } catch { fail(3, 'canonical repair selection is not JSON'); }
    }
    const proof = frozenRepairApproval({ status: canonical, binding, phase, phaseDir, scenarioId: item,
      authorizer, ledger: journal ? undefined : readLedger(phaseDir), readiness });
    if (!proof.approval) fail(3, proof.reason);
    validationRepair = proof.approval;
    if (record.events.some(event => event.validationRepair?.failedGateId === validationRepair.failedGateId)) {
      fail(3, 'a frozen B5 authorization already exists for this failure');
    }
  } else {
    try {
      const decision = legacyRepairDecision({ status: canonical, binding, phase, phaseDir, scenarioId: item, authorizer });
      if (argv.includes('--print-authorization')) {
        process.stdout.write(JSON.stringify(decision) + '\n');
        process.exit(0);
      }
      ownerApproval = readApproval(authorization, signature);
      verifyApproval(ownerApproval, decision);
      if (record.events.some(event => event.item === item && event.authorizer === authorizer && event.contractDigest === digest
          && event.ownerApproval?.manifest === ownerApproval.manifest && event.ownerApproval?.signature === ownerApproval.signature)) {
        process.stdout.write(`ALREADY-AUTHORIZED phase=${phase} boundary=B5 item=${item}\n`);
        process.exit(0);
      }
    } catch (error) { fail(3, error.message); }
  }
}

// Millisecond precision: the closure scan compares runner-output mtimes against this instant.
const event = { boundary, authorizedAt: new Date().toISOString(), authorizer, contractDigest: digest, ...(item ? { item } : {}), ...(reason ? { reason } : {}),
  ...(validationRepair ? { validationRepair } : {}), ...(ownerApproval ? { ownerApproval } : {}) };
const next = { ...record, events: [...record.events, event] };
try {
  withDecisionLock(`${file}.lock`, () => {
    if (currentRecord() !== before) throw new Error('boundary authority changed concurrently; reread before recording');
    const tmp = `${file}.tmp-${process.pid}`;
    fs.writeFileSync(tmp, `${JSON.stringify(next, null, 2)}\n`);
    fs.renameSync(tmp, file);
  });
} catch (error) { fail(3, error.message); }
process.stdout.write(`AUTHORIZED phase=${phase} boundary=${boundary} at=${event.authorizedAt} contract=${digest}\n`);
