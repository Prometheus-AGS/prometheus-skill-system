#!/usr/bin/env node
// kbd-item-run.mjs — act on ONE open validation item of a contract-bound KBD
// phase (issue #267). A thin dispatcher over `prometheus kbd gate run`: it
// selects the item's bound commands, runs each under a signed gate start and
// finish, and keeps an append-only attempt record. It never decides a verdict
// from an exit status. Opt-in phases submit exact receipt references and
// invoke the authorized close workflow after native admission clears the last item.
//
// Usage:
//   kbd-item-run.mjs worklist --phase <id> [--compose <file>] [--views-only]
//   kbd-item-run.mjs run      --phase <id> --item <scenarioId> [--grant <sha256> [--resume-zero-start]]
//   kbd-item-run.mjs record   --phase <id> --item <scenarioId> --entry <file> [--attempt <attemptId>]
//   kbd-item-run.mjs record   --phase <id> --item <scenarioId> --verdict <verdict> --attempted <text>
//       --observed <text> --evidence <captured-output>... --source <project-file>... [--attempt <attemptId>]
//       [--harness <name> --harness-version <version> --model <name>]
//       [--budget-source <text> --budget <dimension>=<measured|estimate>:<value>...]
//   kbd-item-run.mjs record   --phase <id> --item <scenarioId> --receipt <checkerGateId> [--reviewer-judgment <file>] [--budget-file <file>]
//   kbd-item-run.mjs settle   --phase <id> --item <scenarioId> --reason <text> [--gate <gateId>]
//   Every form accepts --project <dir>.
//
// Boundaries (references/boundaries.md): an item's first run belongs to the
// one B4 run; any rerun is B5 and needs the owner's B5 authorization event.
// A focused first run uses a separately signed native grant.
//
// Exit: 0 done; 1 usage/io; 2 refused (reason printed); 3 canonical state or
//       bound snapshot unusable; 8 worklist has open items.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { preserveZeroStart } from './lib/kbd-worklist-zero-start.mjs';
import { decideExecution, executionMode, recordExecutionDecision } from './lib/vlbv-execution-gate.mjs';
import { classicItemEntries, eligibleRepair } from './lib/kbd-owner-decision.mjs';
import {
  ATTEMPT_SCHEMA, CLOSURE_INPUT, LEDGER_DIR, OBSERVATION_SCHEMA, VERDICTS, composeEvidence, candidateDispatchBlocked, deriveWorklist, gateId,
  focusedAttemptSelection, focusedBindingBlocker, focusedCommands, focusedGrantFor, focusedInputBlocker,
  focusedPassBlocker, focusedReceiptFor, focusedRecoveryBlocker, focusedSourceDigestMatches,
  hashFile, isDigest, isSafeId, prerequisiteMarker, readJson, readLedger, receiptFor, renderLines, selectCommands,
  sha256, stableJson, supportsItems, writeAtomic, writeViews, legacyControlComparison,
} from './lib/kbd-worklist.mjs';

const EXIT = { ok: 0, usage: 1, refused: 2, state: 3, open: 8 };
const GATE_JSON_MARKER = '{\n  "gateId": "';
const MAX_OUTPUT_BYTES = 256 * 1024 * 1024;
const methodModule = ['skills/process/kbd-process-orchestrator', 'skills/kbd-process-orchestrator']
  .map(skill => new URL(`../../${skill}/shared/method-context.mjs`, import.meta.url)).find(url => fs.existsSync(url));
const discoverMethod = methodModule ? (await import(methodModule)).discoverMethodContext : null;

const argv = process.argv.slice(2);
const command = argv[0];
const opt = name => {
  const index = argv.indexOf(name);
  return index >= 0 ? argv[index + 1] : undefined;
};
const flag = name => argv.includes(name);
const controlled = command === 'run' || command === 'record';
let control;
let diagnosed = false;

function checkControl(authorized, nextAction, state = control?.state, reportOnly = false) {
  if (!control) return;
  const { mode, phase, directory } = control;
  const result = decideExecution({ mode, phase, state, action: command + ':' + opt('--item'), authorized, nextAction });
  if (result.record) {
    try { recordExecutionDecision(directory, result); }
    catch (error) { process.stderr.write(`EXECUTION-GATE audit storage unavailable: ${error.message}\n`); }
    process.stderr.write(`EXECUTION-GATE ${result.decision.toUpperCase()} phase=${phase} state=${state} action=${result.action} mode=${mode} reason=${result.reason} next=${nextAction}\n`);
    if (result.reason === 'authority-required') diagnosed = true;
  }
  if (result.decision === 'refuse' && !reportOnly) process.exit(EXIT.refused);
}

const fail = (code, message) => {
  if (control && code === EXIT.state && !diagnosed) checkControl(false, 'Restore canonical state: ' + message, 'unknown');
  process.stderr.write(`kbd-item-run: ${message}\n`);
  process.exit(code);
};
const refuse = message => {
  process.stdout.write(`REFUSED ${message}\n`);
  if (control && !diagnosed) checkControl(false, message);
  process.exit(EXIT.refused);
};

function projectRoot() {
  let root = path.resolve(opt('--project') ?? process.cwd());
  while (root !== path.dirname(root) && !fs.existsSync(path.join(root, '.kbd-orchestrator'))) root = path.dirname(root);
  if (!fs.existsSync(path.join(root, '.kbd-orchestrator'))) fail(EXIT.usage, 'no .kbd-orchestrator above the working directory');
  return root;
}

function kbd(root, args, options = {}) {
  return spawnSync('prometheus', ['kbd', '--path', root, ...args], { encoding: 'utf8', maxBuffer: MAX_OUTPUT_BYTES, ...options });
}

function kbdJson(root, args, what) {
  const out = kbd(root, args);
  if (out.status !== 0) fail(EXIT.state, `cannot read ${what}: ${(out.stderr || out.error?.message || '').trim()}`);
  try {
    return JSON.parse(out.stdout);
  } catch {
    return fail(EXIT.state, `${what} is not JSON`);
  }
}

function nativeInspection(root, status, required) {
  const out = kbd(root, ['validation', 'inspect']);
  if (out.status !== 0) {
    if (required) fail(EXIT.state, `cannot read canonical validation grants: ${(out.stderr || out.error?.message || '').trim()}`);
    return status;
  }
  let inspected;
  try {
    inspected = JSON.parse(out.stdout);
  } catch {
    if (required) fail(EXIT.state, 'canonical validation inspection is not JSON');
    return status;
  }
  if (!['projectId', 'runId', 'planRevision', 'revision'].every(field => inspected?.[field] === status[field])) {
    if (required) fail(EXIT.state, 'canonical state changed during validation inspection; read it again');
    return status;
  }
  return { ...status, focusedGrants: inspected.focusedGrants, latestGateReceipts: inspected.latestGateReceipts, activeGates: inspected.activeGates,
    membershipSha256: inspected.membershipSha256, validationFreeze: inspected.validationFreeze };
}

const hasFocusedAttempts = ledger => Object.values(ledger.attempts).some(entries => entries.some(entry => entry.name.startsWith('focused-')));

/** Canonical status, binding, verified bound snapshot, ledger and classic results for one phase. */
function loadContext(phase, requireFocus = false) {
  const root = projectRoot();
  if (controlled) {
    control = { phase, directory: path.join(root, '.kbd-orchestrator'), state: 'unknown', mode: executionMode(root) };
  }
  const canonical = kbdJson(root, ['status', '--json'], 'canonical status');
  const disposition = kbdJson(root, ['phase', 'disposition', '--id', phase, '--json'], `disposition of ${phase}`);
  const binding = disposition.binding;
  const helper = fileURLToPath(new URL('./lib/kbd-phase-directory.mjs', import.meta.url));
  const directory = spawnSync(process.execPath, [helper, root, phase], { input: JSON.stringify(canonical), encoding: 'utf8' });
  if (directory.status !== 0) fail(EXIT.state, directory.stderr?.trim() || 'cannot resolve the registered phase directory');
  const phaseDir = directory.stdout.trimEnd();
  const base = { root, phase, status: canonical, disposition, binding, phaseDir };
  if (controlled) {
    const changes = Object.values(canonical.phases?.[phase]?.changes ?? {});
    control.directory = phaseDir;
    control.state = changes.length && changes.every(change => change.implementationStatus === 'complete') ? 'ready' : 'generation';
    if (discoverMethod && Object.values(canonical.decisions ?? {}).some(decision => decision.summary?.startsWith('KBD-METHOD '))) {
      try {
        const method = discoverMethod({ project: root, phase, canonicalStatus: canonical, disposition });
        control.mode = executionMode(root, method);
      } catch (error) {
        checkControl(false, 'Restore method references: ' + error.message, 'unknown');
      }
    }
  }
  if (!binding?.contractDigest) {
    const next = `Adopt a contract for phase ${phase} before requesting boundary authority`;
    if (controlled) checkControl(false, next);
    fail(controlled ? EXIT.refused : EXIT.state, next);
  }
  const journalOperation = ['worklist', 'record', 'close-admitted'].includes(command);
  if (binding.scenarioAdmission != null && journalOperation) return { ...base, journal: true };
  const snapshotFile = path.join(phaseDir, 'adopted', `${binding.contractDigest}.json`);
  if (hashFile(snapshotFile) !== binding.contractDigest) fail(EXIT.state, `bound snapshot ${snapshotFile} does not hash to the bound digest`);
  let snapshot;
  try { snapshot = readJson(snapshotFile); }
  catch (error) { fail(EXIT.state, `cannot read bound snapshot: ${error.message}`); }
  if (controlled && snapshot.status?.implementationComplete !== true) control.state = 'generation';
  const journal = Object.hasOwn(snapshot, 'scenarioAdmission') || binding.scenarioAdmission != null;
  if (journal && journalOperation) return { ...base, journal };
  const classicFile = path.join(phaseDir, 'boundary-results.json');
  let classic = null;
  if (fs.existsSync(classicFile)) {
    try {
      classic = readJson(classicFile);
    } catch {
      classic = null;
    }
  }
  const ledger = readLedger(phaseDir);
  const needsInspection = requireFocus || hasFocusedAttempts(ledger);
  const focusedGrants = canonical.focusedValidationGrants ?? canonical.focusedGrants;
  const status = focusedGrants !== undefined
    ? { ...canonical, focusedGrants, latestGateReceipts: canonical.latestGateReceipts ?? {}, activeGates: canonical.activeGates ?? {} }
    : needsInspection || !canonical.latestGateReceipts ? nativeInspection(root, canonical, needsInspection) : canonical;
  return { ...base, status, snapshot, journal, classic, classicFile, ledger };
}

const worklistOf = context => deriveWorklist({
  snapshot: context.snapshot, status: context.status, binding: context.binding, phase: context.phase,
  phaseDir: context.phaseDir, projectRoot: context.root, ledger: context.ledger, classic: context.classic,
});

function readiness(context) {
  const view = kbdJson(context.root, ['phase', 'readiness', '--id', context.phase, '--json'], 'phase readiness');
  if (view?.mode !== 'scenario-admission' || view.phaseId !== context.phase
    || view.contractDigest !== context.binding.contractDigest || !Number.isSafeInteger(view.revision)
    || !Array.isArray(view.unresolvedIds) || !Array.isArray(view.gateReasons)) {
    fail(EXIT.state, 'canonical readiness does not match the adopted contract; reread the binding');
  }
  return view;
}

function printView(view) {
  process.stdout.write(JSON.stringify(view) + '\n');
}

// Forward the native decision, including structured refusals. After transport
// uncertainty, read state once before returning; never resubmit from this path.
function mutate(context, args) {
  const result = kbd(context.root, args);
  process.stdout.write(result.stdout ?? '');
  process.stderr.write(result.stderr ?? '');
  if (result.status === 0) return;
  if (command === 'record' && !diagnosed) {
    if (result.error || result.status === null) checkControl(false, 'Reread phase readiness after uncertain admission', 'unknown', true);
    else checkControl(false, 'Consult phase readiness and submit the checker receipt for the selected item', control.state, true);
  }
  if (result.error) process.stderr.write(result.error.message + '\n');
  if (result.status !== 7) process.stderr.write(JSON.stringify(readiness(context)) + '\n');
  process.exit(result.status ?? EXIT.state);
}

function expectedRevision(view) {
  if (!flag('--expected-revision')) return String(view.revision);
  const revision = opt('--expected-revision');
  if (!/^(0|[1-9][0-9]*)$/.test(revision ?? '')) fail(EXIT.usage, '--expected-revision needs a nonnegative integer');
  return revision;
}

function closeAdmitted() {
  const phase = opt('--phase');
  if (!phase) fail(EXIT.usage, 'close-admitted needs --phase');
  const context = loadContext(phase);
  if (!context.journal) refuse('the phase did not adopt scenario admission');
  const view = readiness(context);
  const revision = expectedRevision(view);
  if (revision === String(view.revision) && !['close', 'terminal'].includes(view.nextAction)) {
    printView(view);
    process.exit(view.unresolvedIds.length ? EXIT.open : EXIT.refused);
  }
  const args = ['phase', 'close', '--id', phase, '--disposition', 'pass', '--expected-revision', revision];
  const file = opt('--budget-file') ?? path.join(context.phaseDir, 'boundary-results.json');
  if (view.terminal && !flag('--budget-file')) {
    // Exact replay uses the accounting already bound to this disposition.
    for (const [dimension, value] of Object.entries(view.terminal.budgetConsumption ?? {})) {
      args.push('--budget', `${dimension}=${value}`);
    }
  } else if (flag('--budget-file') || fs.existsSync(file)) {
    let report;
    try {
      report = readJson(path.resolve(file));
    } catch (error) {
      fail(EXIT.usage, `cannot read budget report: ${error.message}`);
    }
    if (report?.phase !== phase || report.runId !== context.status.runId || report.contractDigest !== view.contractDigest
      || (report.projectId && report.projectId !== context.status.projectId)
      || typeof report.budgetConsumption?.source !== 'string' || !report.budgetConsumption.source.trim()) {
      refuse('budget report must identify this phase, run, contract and accounting source');
    }
    for (const [dimension, meter] of Object.entries(report.budgetConsumption.values ?? {})) {
      if (['estimate', 'measured'].includes(meter?.class) && Number.isSafeInteger(meter.value) && meter.value >= 0) {
        args.push('--budget', `${dimension}=${meter.value}`);
      }
    }
  }
  mutate(context, args);
}

function admitReceipt(context, scenarioId, receipt = opt('--receipt')) {
  if (!receipt || receipt.startsWith('--')) fail(EXIT.usage, 'journal admission needs the exact checker gate ID in --receipt');
  // Admission checks just this receipt against the already observed revision.
  // Whole-phase freshness and readiness belong to the post-admission view.
  const current = context.status;
  const args = ['evidence', 'admit', '--phase', context.phase, '--scenario', scenarioId,
    '--receipt', receipt, '--expected-revision', command === 'record' ? expectedRevision(current) : String(current.revision)];
  if (flag('--summary')) {
    const summary = opt('--summary');
    if (summary === undefined) fail(EXIT.usage, '--summary needs text');
    args.push('--summary', summary);
  }
  if (flag('--reviewer-judgment')) {
    const file = opt('--reviewer-judgment');
    if (!file || file.startsWith('--')) fail(EXIT.usage, '--reviewer-judgment needs a signed file');
    args.push('--reviewer-judgment', path.resolve(file));
  }
  mutate(context, args);
  const after = readiness(context);
  if (after.nextAction !== 'close') return;
  const closeArgs = ['--phase', context.phase, '--expected-revision', String(after.revision)];
  if (flag('--budget-file')) closeArgs.push('--evidence-file', path.resolve(opt('--budget-file')));
  const script = fileURLToPath(new URL('./kbd-phase-close-eval.sh', import.meta.url));
  const result = spawnSync('bash', [script, ...closeArgs], { cwd: context.root, encoding: 'utf8', maxBuffer: MAX_OUTPUT_BYTES });
  // Keep stdout identical to direct native admission for machine consumers.
  process.stderr.write((result.stdout ?? '') + (result.stderr ?? ''));
  if (result.status !== 0) {
    process.stderr.write(JSON.stringify(readiness(context)) + '\n');
    process.exit(result.status ?? EXIT.state);
  }
}

function showWorklist(context) {
  if (context.journal) return printView(readiness(context));
  const fresh = loadContext(context.phase);
  const worklist = worklistOf(fresh);
  writeViews(context.phaseDir, worklist);
  process.stdout.write(`${renderLines(worklist).join('\n')}\n`);
  return worklist;
}

function authorizationEvents(context) {
  const file = path.join(context.phaseDir, 'boundary-authorization.json');
  if (!fs.existsSync(file)) return [];
  const record = readJson(file);
  return Array.isArray(record.events) ? record.events : [];
}

/** The authorization event that permits this attempt, or a refusal. */
function authorize(context, scenarioId, view) {
  const events = authorizationEvents(context).filter(event => event.contractDigest === context.binding.contractDigest);
  const classicEntry = classicItemEntries(context.classic, context.binding, scenarioId).length > 0;
  if (!(context.ledger.attempts[scenarioId]?.length) && !classicEntry && view?.nextAction !== 'repair') {
    const event = events.find(candidate => candidate.boundary === 'B4');
    if (!event) refuse(`${scenarioId}: no B4 authorization for bound contract ${context.binding.contractDigest}; record it with kbd-boundary-authorize.mjs`);
    const changes = Object.values(context.status.phases?.[context.phase]?.changes ?? {});
    const openChange = changes.find(change => change.implementationStatus !== 'complete');
    if (!changes.length || openChange) refuse(`${scenarioId}: B4 needs complete production; change ${openChange?.id ?? '<none registered>'} is not complete`);
    if (context.snapshot.status?.implementationComplete !== true) refuse(`${scenarioId}: B4 needs the bound contract amended to implementationComplete`);
    return { boundary: 'B4', event };
  }
  const repair = eligibleRepair(context, scenarioId, view);
  if (!repair.event) refuse(`${scenarioId}: ${repair.reason}`);
  return { boundary: 'B5', event: repair.event };
}

function candidateIdentity(root) {
  const git = args => {
    const out = spawnSync('git', ['-C', root, ...args], { encoding: 'utf8' });
    return out.status === 0 ? out.stdout.trim() : null;
  };
  const tracked = git(['status', '--porcelain', '--untracked-files=no', '--', '.', ':(exclude).kbd-orchestrator']);
  return { baseHead: git(['rev-parse', 'HEAD']), treeDigest: git(['rev-parse', 'HEAD^{tree}']), trackedClean: tracked === null ? null : tracked === '' };
}

/** A packet prerequisite may be skipped only when it passed on this exact, clean tracked tree. */
function prerequisiteCurrent(context, scenarioId, prerequisite, candidate) {
  const markerFile = prerequisiteMarker(context.phaseDir, scenarioId, prerequisite.id);
  if (!fs.existsSync(markerFile) || !candidate.treeDigest || candidate.trackedClean !== true) return false;
  const marker = readJson(markerFile);
  const receipt = receiptFor(context.status, prerequisite.scope, context.phase);
  if (!receipt || receipt.outcome !== 'passed' || receipt.gateId !== marker.gateId || marker.treeDigest !== candidate.treeDigest) return false;
  return receipt.gateId === gateId({ projectId: context.status.projectId, runId: context.status.runId,
    scope: prerequisite.scope, sourceRevision: receipt.sourceRevision, argv: prerequisite.argv });
}

/** Run one bound command under a signed gate; returns the facts recorded in the attempt. */
function dispatch(context, attemptDir, selected) {
  const out = spawnSync('prometheus', ['kbd', '--path', context.root, 'gate', 'run', '--kind', 'integration',
    '--scope', selected.scope, '--', ...selected.argv],
  { cwd: selected.position === undefined ? path.resolve(context.root, selected.cwd) : context.root, maxBuffer: MAX_OUTPUT_BYTES });
  const stdout = out.stdout ?? Buffer.alloc(0);
  const text = stdout.toString('utf8');
  const marker = text.lastIndexOf(GATE_JSON_MARKER);
  let gate = null;
  if (marker >= 0) {
    try {
      gate = JSON.parse(text.slice(marker));
    } catch {
      gate = null;
    }
  }
  const childOutput = gate ? Buffer.from(text.slice(0, marker), 'utf8') : stdout;
  const save = (name, bytes) => {
    fs.writeFileSync(path.join(attemptDir, name), bytes);
    return { path: name, sha256: sha256(bytes) };
  };
  return {
    commandId: selected.id, kind: selected.kind, scope: selected.scope, argv: selected.argv, cwd: selected.cwd,
    gateId: gate?.gateId ?? null, outcome: gate?.outcome ?? 'unknown', exitCode: gate?.exitCode ?? null,
    summary: gate?.summary ?? gate?.reason ?? (out.error ? String(out.error.message) : 'gate runner returned no receipt'),
    runnerExit: out.status,
    stdout: save(`stdout-${selected.id}.txt`, childOutput), stderr: save(`stderr-${selected.id}.txt`, out.stderr ?? Buffer.alloc(0)),
  };
}

/** The named item must be a scenario of the bound contract with ids usable as paths and scopes. */
function requireScenario(context, scenarioId) {
  if (!isSafeId(scenarioId) || !Object.hasOwn(context.binding.scenarioDigests ?? {}, scenarioId)) {
    refuse(`${scenarioId} is not a scenario of the contract bound to phase ${context.phase}`);
  }
  try {
    return selectCommands(context.snapshot, scenarioId);
  } catch (error) {
    return refuse(`${scenarioId}: ${error.message}`);
  }
}

function requireItems(context) {
  if (!supportsItems(context.snapshot)) refuse(`phase ${context.phase}: the item path needs a version 2 contract with typed boundaryPacket commands`);
  if (context.disposition.closure) refuse(`phase ${context.phase} is already closed`);
}

function runFocused(context, scenarioId, digest) {
  const record = focusedGrantFor(context.status, digest);
  const manifest = record?.manifest;
  if (!manifest || manifest.projectId !== context.status.projectId || manifest.runId !== context.status.runId
    || manifest.planRevision !== context.status.planRevision || manifest.phaseId !== context.phase
    || manifest.scenarioId !== scenarioId || manifest.contractDigest !== context.binding.contractDigest
    || manifest.scenarioDigest !== context.binding.scenarioDigests[scenarioId]
    || manifest.ownerChange !== context.status.activePath?.changeId || manifest.ownerTask !== context.status.activePath?.taskId) {
    refuse(`${scenarioId}: the focused grant does not match the active item and binding`);
  }
  if (Object.keys(record.starts ?? {}).length) {
    refuse(`${scenarioId}: focused grant ${digest} has a recorded start; any rerun requires a fresh authorized grant`);
  }
  let planned;
  try {
    planned = focusedCommands(context.phaseDir, digest, record);
  } catch (error) {
    refuse(`${scenarioId}: ${error.message}`);
  }
  const changed = focusedInputBlocker(record);
  if (changed) refuse(`${scenarioId}: ${changed}`);
  checkControl(true, 'Dispatch only the commands bound to this signed focused grant');

  const name = `focused-${digest}`;
  const attemptDir = path.join(context.phaseDir, LEDGER_DIR, scenarioId, name);
  const attempt = {
    schema: ATTEMPT_SCHEMA, attemptId: digest, sequence: (context.ledger.attempts[scenarioId] ?? []).length + 1,
    focusedGrantSha256: digest, state: 'dispatching', createdAt: new Date().toISOString(),
    phase: context.phase, projectId: manifest.projectId, runId: manifest.runId, scenarioId,
    contractDigest: manifest.contractDigest, scenarioDigest: manifest.scenarioDigest, boundary: 'B4',
    authorization: { sha256: digest },
    planned: planned.map(entry => ({ commandId: entry.id, kind: entry.kind, scope: entry.scope, argv: entry.argv })),
    commands: [],
  };
  if (flag('--resume-zero-start')) {
    const latest = context.ledger.attempts[scenarioId]?.at(-1);
    if (latest?.name !== name || !Number.isSafeInteger(latest.attempt?.sequence) || latest.attempt.sequence < 1) {
      refuse('zero-start resume needs the latest original focused attempt');
    }
    attempt.sequence = latest.attempt.sequence;
    const inspected = nativeInspection(context.root, context.status, true);
    try {
      attempt.zeroStartResume = preserveZeroStart({ dir: attemptDir, root: context.root,
        record: focusedGrantFor(inspected, digest), inspected, expected: { ...attempt, firstCwd: planned[0].cwd } });
    } catch (error) {
      refuse(error.message);
    }
  } else {
    fs.mkdirSync(path.dirname(attemptDir), { recursive: true });
    try {
      fs.mkdirSync(attemptDir);
    } catch (error) {
      if (error.code === 'EEXIST') {
        refuse(`${scenarioId}: focused grant ${digest} already has an attempt; preserve the stub, and any rerun requires a fresh authorized grant`);
      }
      throw error;
    }
  }
  const persist = () => writeAtomic(path.join(attemptDir, 'attempt.json'), stableJson(attempt));
  persist();
  // The immutable preflight observation stays in the archive. Retire its
  // active view only after the new attempt is visibly dispatching.
  if (attempt.zeroStartResume) fs.unlinkSync(path.join(attemptDir, 'observation.json'));
  for (const step of planned) {
    const facts = dispatch(context, attemptDir, step);
    attempt.commands.push(facts);
    persist();
    if (facts.runnerExit !== 0 || facts.outcome !== 'passed' || facts.exitCode !== 0) break;
    const latest = loadContext(context.phase, true);
    const current = focusedGrantFor(latest.status, digest);
    const receipt = current && focusedReceiptFor(latest.status, current, step, context.phase);
    if (!receipt || receipt.gateId !== facts.gateId || receipt.outcome !== 'passed' || receipt.exitCode !== 0
      || latest.binding.contractDigest !== manifest.contractDigest || latest.status.planRevision !== manifest.planRevision) break;
  }
  attempt.state = 'dispatched';
  attempt.finishedAt = new Date().toISOString();
  persist();
  process.stdout.write(`ATTEMPT phase=${context.phase} item=${scenarioId} attempt=${digest} boundary=B4 dir=${path.relative(context.root, attemptDir)}\n`);
  showWorklist(context);
}

function runItem() {
  const phase = opt('--phase');
  const scenarioId = opt('--item');
  const grant = opt('--grant');
  if (!phase || !scenarioId) fail(EXIT.usage, 'run needs --phase <id> --item <scenarioId>');
  if (flag('--grant') && !isDigest(grant)) fail(EXIT.usage, '--grant requires a focused SHA-256 digest');
  const context = loadContext(phase, grant !== undefined);
  // A signed focus or B5 can cover a bounded item before parent completion.
  // Both still pass through the exact native/legacy authority check below.
  if (control.state === 'generation' && !grant && !context.status.validationFreeze &&
      !eligibleRepair(context, scenarioId).event) {
    checkControl(false, 'Continue authorized generation; complete and bind production before requesting B4');
  }
  requireItems(context);
  if (context.status.activePath?.phaseId !== phase) refuse(`phase ${phase} is not the active phase; gates record against the active phase`);
  const selected = requireScenario(context, scenarioId);
  const view = context.journal ? readiness(context) : null;
  let controlRepair;
  if (view) {
    if (view.selectedId !== scenarioId || !['dispatch', 'repair'].includes(view.nextAction)) {
      printView(view);
      checkControl(false, `Follow canonical readiness: ${view.nextAction} for ${view.selectedId ?? phase}`);
      process.exit(EXIT.refused);
    }
    if (view.nextAction === 'repair') {
      if (grant) refuse('repair requires the signed same-item B5 amendment');
      const blocker = view.blockers.find(entry => entry.scenarioId === scenarioId);
      if (['control-outcome-failed', 'control-failed'].includes(blocker?.reasonCode)) {
        if (!selected.control || selected.control.id !== blocker.repairCommandRef || !isDigest(blocker.checkerReceipt)) {
          refuse('control repair needs the original checker receipt and the exact authorized control');
        }
        controlRepair = blocker;
      }
    }
  } else {
    const item = worklistOf(context).open.find(entry => entry.id === scenarioId);
    if (!item) refuse(`${scenarioId} is not an open item of phase ${phase}`);
    if (item.candidateGrant && candidateDispatchBlocked(item.reason)) refuse(`${scenarioId}: ${item.reason}; ${item.nextAction}`);
    if (item.candidateGrant && grant !== item.candidateGrant) {
      refuse(`${scenarioId}: use the admitted candidate-specific grant; ${item.nextAction}`);
    }
    if (item.reason.startsWith('unsettled')) refuse(`${scenarioId}: ${item.reason}; ${item.nextAction}`);
  }
  if (grant) return runFocused(context, scenarioId, grant);
  if (!selected.scenario.length || !selected.control) refuse(`${scenarioId}: the bound packet has no scenario command or no negative control for it`);
  const authority = authorize(context, scenarioId, view);
  checkControl(true, `Dispatch the authorized ${authority.boundary} item`);
  const candidate = candidateIdentity(context.root);

  const sequence = (context.ledger.attempts[scenarioId] ?? []).length + 1;
  const repairProof = authority.event.ownerApproval?.manifest ?? authority.event.validationRepair?.authoritySha256;
  // A signed repair for the same failure can start once even if two sessions
  // read different revisions or the authority event is submitted twice.
  const attemptId = authority.boundary === 'B5'
    ? sha256([phase, scenarioId, 'B5', repairProof].join('\0'))
    : sha256([phase, scenarioId, sha256(JSON.stringify(authority.event)), sequence, context.status.revision].join('\0'));
  const name = `${String(sequence).padStart(4, '0')}-${attemptId.slice(0, 12)}`;
  const attemptDir = path.join(context.phaseDir, LEDGER_DIR, scenarioId, name);
  fs.mkdirSync(path.dirname(attemptDir), { recursive: true });
  try {
    fs.mkdirSync(attemptDir); // exclusive: a concurrent run of the same item loses here
  } catch (error) {
    if (error.code === 'EEXIST') refuse(`${scenarioId}: another run of this item is already recording attempt ${name}`);
    throw error;
  }
  const prerequisites = controlRepair ? [] : selected.prerequisites;
  const commands = controlRepair ? [selected.control] : [...selected.scenario, selected.control];
  const planned = [...prerequisites, ...commands];
  const attempt = {
    schema: ATTEMPT_SCHEMA, attemptId, sequence, state: 'dispatching', createdAt: new Date().toISOString(),
    phase, projectId: context.status.projectId, runId: context.status.runId, scenarioId,
    contractDigest: context.binding.contractDigest, scenarioDigest: context.binding.scenarioDigests[scenarioId],
    boundary: authority.boundary, authorization: { event: authority.event, sha256: sha256(JSON.stringify(authority.event)) },
    ...(controlRepair && { checkerReceipt: controlRepair.checkerReceipt }),
    candidate, planned: planned.map(entry => ({ commandId: entry.id, kind: entry.kind, scope: entry.scope, argv: entry.argv })),
    commands: [],
  };
  const attemptFile = path.join(attemptDir, 'attempt.json');
  const persist = () => writeAtomic(attemptFile, stableJson(attempt));
  persist(); // the stub exists before any gate start, so a lost run is still an attempt

  let prerequisitesHeld = true;
  for (const prerequisite of prerequisites) {
    if (prerequisiteCurrent(context, scenarioId, prerequisite, candidate)) continue;
    const facts = dispatch(context, attemptDir, prerequisite);
    attempt.commands.push(facts);
    persist();
    if (facts.outcome !== 'passed') {
      prerequisitesHeld = false;
      break;
    }
    writeAtomic(prerequisiteMarker(context.phaseDir, scenarioId, prerequisite.id),
      stableJson({ commandId: prerequisite.id, gateId: facts.gateId, treeDigest: candidate.treeDigest, attemptId }));
  }
  if (prerequisitesHeld) {
    for (const entry of commands) {
      attempt.commands.push(dispatch(context, attemptDir, entry));
      persist();
    }
  }
  attempt.state = 'dispatched';
  attempt.finishedAt = new Date().toISOString();
  persist();
  process.stdout.write(`ATTEMPT phase=${phase} item=${scenarioId} attempt=${attemptId} boundary=${authority.boundary} dir=${path.relative(context.root, attemptDir)}\n`);
  if (controlRepair && attempt.commands[0]?.gateId) {
    return admitReceipt(context, scenarioId, controlRepair.checkerReceipt);
  }
  showWorklist(context);
}

function findAttempt(context, scenarioId, attemptId) {
  const attempts = context.ledger.attempts[scenarioId] ?? [];
  const entry = attemptId ? attempts.find(candidate => candidate.attempt?.attemptId === attemptId || candidate.name === `focused-${attemptId}`) : attempts.at(-1);
  if (entry?.name.startsWith('focused-') && entry.attempt?.focusedGrantSha256 !== entry.name.slice('focused-'.length)) {
    refuse(`${scenarioId}: focused attempt stub has missing evidence; it is retained, and any rerun requires a fresh authorized grant`);
  }
  if (!entry?.attempt) refuse(`${scenarioId}: no attempt${attemptId ? ` ${attemptId}` : ''} in the ledger`);
  if (entry !== attempts.at(-1)) refuse(`${scenarioId}: attempt ${attemptId} is not the item's latest attempt`);
  return entry;
}

// Resolve only real project files. The writer, rather than the recording
// model, computes the digests of the sources cited on the command line.
function observationFromFlags(root) {
  const values = name => argv.flatMap((word, index) => {
    if (word !== name) return [];
    const value = argv[index + 1];
    if (!value || value.startsWith('--')) fail(EXIT.usage, `${name} requires a value`);
    return [value];
  });
  const sources = values('--source').map(input => {
    const relative = path.relative(root, path.resolve(root, input));
    const file = path.join(root, relative);
    if (!relative || relative === '..' || relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative)
      || !fs.statSync(file, { throwIfNoEntry: false })?.isFile()
      || fs.realpathSync(file) !== path.join(fs.realpathSync(root), relative)) {
      refuse(`--source must name a regular project file: ${input}`);
    }
    const digest = hashFile(file);
    if (!digest) refuse(`cannot hash --source ${input}`);
    return [relative, digest];
  });
  const scalar = name => {
    const result = values(name);
    if (result.length !== 1) fail(EXIT.usage, `record needs exactly one ${name}`);
    return result[0];
  };
  const entry = { status: scalar('--verdict'), attempted: scalar('--attempted'), observed: scalar('--observed'),
    evidence: values('--evidence'), sourceDigests: Object.fromEntries(sources) };
  if (['--harness', '--harness-version', '--model'].some(flag)) {
    entry.executedBy = { harness: scalar('--harness'), version: scalar('--harness-version'), model: scalar('--model') };
  }
  if (flag('--budget') || flag('--budget-source')) {
    const meters = new Map();
    for (const meter of values('--budget')) {
      const match = /^(timeMinutes|toolCalls|repairAttempts|noProgress|tokens)=(measured|estimate):(\d+)$/.exec(meter);
      if (!match || !Number.isSafeInteger(Number(match[3])) || meters.has(match[1])) {
        fail(EXIT.usage, 'each --budget must name a distinct dimension, class, and nonnegative integer');
      }
      meters.set(match[1], { class: match[2], value: Number(match[3]) });
    }
    entry.budgetConsumption = { source: scalar('--budget-source'), values: Object.fromEntries(meters) };
  }
  return entry;
}

function recordObservation() {
  const phase = opt('--phase');
  const scenarioId = opt('--item');
  const entryFile = opt('--entry');
  if (!phase || !scenarioId) fail(EXIT.usage, 'record needs --phase <id> --item <scenarioId>');
  const context = loadContext(phase);
  const observationFlags = ['--verdict', '--attempted', '--observed', '--source', '--evidence', '--harness',
    '--harness-version', '--model', '--budget', '--budget-source'].some(flag);
  if (context.journal) {
    if (observationFlags) refuse('journal admission requires the exact checker receipt; a supplied verdict has no authority');
    const receipt = opt('--receipt');
    const ledger = context.status.scenarioLedger;
    const start = ledger?.starts?.[receipt];
    const recorded = ledger?.decisions?.[phase]?.[scenarioId];
    const authorized = Boolean(receipt && ((start?.phaseId === phase && start.scenarioId === scenarioId &&
      start.receipt?.gateId === receipt && start.contractDigest === context.binding.contractDigest) ||
      (recorded?.receiptId === receipt && recorded.contractDigest === context.binding.contractDigest)));
    // Older status projections can omit receipt history. Native admission remains
    // authoritative on such a projection, including exact historical replays.
    checkControl(authorized, 'Submit the exact retained checker receipt for this scenario', ledger ? control.state : 'unknown');
    return admitReceipt(context, scenarioId);
  }
  if (entryFile && observationFlags) fail(EXIT.usage, 'choose observation flags or --entry, not both');
  if (!entryFile && !observationFlags) fail(EXIT.usage, 'legacy recording needs --verdict and evidence flags, or --entry <file>');
  requireItems(context);
  requireScenario(context, scenarioId);
  const { attempt, dir, observation } = findAttempt(context, scenarioId, opt('--attempt'));
  if (!attempt.focusedGrantSha256) {
    const original = attempt.authorization;
    const event = authorizationEvents(context).find(candidate => sha256(JSON.stringify(candidate)) === original?.sha256);
    if (!event || event.contractDigest !== attempt.contractDigest || event.boundary !== attempt.boundary ||
        event.authorizedAt > attempt.createdAt || (event.boundary === 'B5' &&
        (event.item !== scenarioId || !(event.validationRepair || event.ownerApproval)))) {
      refuse(`${scenarioId}: retrieve the boundary event that authorized this attempt before recording its evidence`);
    }
  }
  let focused;
  if (attempt.focusedGrantSha256 !== undefined) {
    try {
      focused = focusedAttemptSelection({ ...context, attempt });
    } catch (error) {
      refuse(`${scenarioId}: ${error.message}`);
    }
    if (attempt.phase !== phase || attempt.scenarioId !== scenarioId || attempt.projectId !== context.status.projectId
      || attempt.runId !== context.status.runId) refuse(`${scenarioId}: focused attempt belongs to a different item or run`);
  }
  if (observation || fs.existsSync(path.join(dir, 'observation.json'))) refuse(`${scenarioId}: attempt ${attempt.attemptId} already has an observation; observations are never rewritten`);
  if (attempt.state !== 'dispatched') refuse(`${scenarioId}: attempt ${attempt.attemptId} is unsettled`);
  checkControl(true, 'Record the observed verdict against this authorized attempt');
  let entry;
  try {
    entry = entryFile ? readJson(path.resolve(entryFile)) : observationFromFlags(context.root);
  } catch (error) {
    fail(EXIT.usage, `cannot read entry ${entryFile}: ${error.message}`);
  }
  const text = value => typeof value === 'string' && value.trim().length > 0;
  if (!VERDICTS.includes(entry.status)) refuse(`status must be one of ${VERDICTS.join(', ')}`);
  if (!text(entry.attempted) || !text(entry.observed)) refuse('attempted and observed must describe what was run and what was actually seen');
  const outputs = new Map(attempt.commands.flatMap(facts => [[facts.stdout.path, facts], [facts.stderr.path, facts]]));
  const cited = Array.isArray(entry.evidence) ? entry.evidence : [];
  if (!cited.length) refuse("evidence must list this attempt's output files");
  const evidenceFiles = cited.map(file => {
    if (!outputs.has(file)) refuse(`evidence ${file} is not an output file of attempt ${attempt.attemptId}`);
    const digest = hashFile(path.join(dir, file));
    const recorded = [outputs.get(file).stdout, outputs.get(file).stderr].find(output => output.path === file);
    if (digest !== recorded.sha256) refuse(`evidence ${file} no longer matches the digest recorded when it was captured`);
    return { path: file, sha256: digest };
  });
  const sources = Object.entries(entry.sourceDigests ?? {});
  if (!sources.length) refuse('sourceDigests must name the production sources this result covers');
  for (const [source, digest] of sources) {
    const matches = focused ? focusedSourceDigestMatches(context.root, source, digest) : hashFile(path.join(context.root, source)) === digest;
    if (!matches) refuse(`source digest for ${source} does not match the file on disk`);
  }
  let controlComparison;
  if (entry.status === 'PASS') {
    let commands;
    if (focused) {
      const blocker = focusedBindingBlocker(context.binding, context.snapshot, focused)
        ?? focusedPassBlocker(context.status, attempt, focused);
      if (blocker) refuse(`PASS refused: ${blocker}`);
      commands = focused.planned;
    } else {
      const selected = requireScenario(context, scenarioId);
      commands = [...selected.scenario, selected.control];
    }
    const ran = new Map(attempt.commands.map(facts => [facts.commandId, facts]));
    const rejection = context.snapshot.scenarioMatrix.find(s => s.id === scenarioId).negativeControl;
    const control = commands.find(c => c?.id === rejection.commandRef && c.kind === 'negativeControl');
    controlComparison = legacyControlComparison(context.status, attempt, control, rejection.expectedExit);
    if (!controlComparison?.matched) {
      refuse('PASS refused: the exact control receipt must match its adopted negativeControl.expectedExit; output predicates require native scenario admission');
    }
    for (const required of commands) {
      const facts = ran.get(required.id);
      if (!facts?.gateId || facts.outcome === 'blocked' || facts.outcome === 'unknown') refuse(`PASS refused: ${required.id} has no finished gate receipt`);
      if (required.kind === 'scenario' && facts.exitCode !== 0) refuse(`PASS refused: scenario command ${required.id} exited ${facts.exitCode}`);
      if (!cited.includes(facts.stdout.path) && !cited.includes(facts.stderr.path)) refuse(`PASS refused: evidence does not cite the output of ${required.id}`);
    }
  }
  // Publish once even if two callers record the same attempt concurrently.
  // The hard link publishes complete bytes with no overwrite window.
  const temporary = fs.mkdtempSync(path.join(dir, '.record-'));
  const staged = path.join(temporary, 'observation.json');
  let conflict = false;
  try {
    fs.writeFileSync(staged, stableJson({
      schema: OBSERVATION_SCHEMA, attemptId: attempt.attemptId, recordedAt: new Date().toISOString(),
      entry: { id: scenarioId, status: entry.status, attempted: entry.attempted, observed: entry.observed,
        evidence: evidenceFiles.map(file => `${file.path} sha256:${file.sha256}`).join('; ') },
      evidenceFiles, sourceDigests: entry.sourceDigests, ...(controlComparison ? {controlComparison} : {}),
      budgetConsumption: entry.budgetConsumption ?? { source: 'not reported', values: {} },
      ...(entry.executedBy ? { executedBy: entry.executedBy } : {}),
    }));
    fs.linkSync(staged, path.join(dir, 'observation.json'));
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
    conflict = true;
  } finally {
    fs.rmSync(temporary, { recursive: true, force: true });
  }
  if (conflict) refuse(`${scenarioId}: attempt ${attempt.attemptId} already has an observation`);
  process.stdout.write(`RECORDED phase=${phase} item=${scenarioId} attempt=${attempt.attemptId} status=${entry.status}\n`);
  showWorklist(context);
}

function reconcileFocused(context, scenarioId, attempt, dir, reason) {
  let focused;
  try {
    focused = focusedAttemptSelection({ ...context, attempt });
  } catch (error) {
    refuse(`${scenarioId}: ${error.message}`);
  }
  if (attempt.phase !== context.phase || attempt.scenarioId !== scenarioId || attempt.projectId !== context.status.projectId
    || attempt.runId !== context.status.runId) refuse(`${scenarioId}: focused attempt belongs to a different item or run`);
  const blocker = focusedRecoveryBlocker(context.status, attempt, dir, focused);
  if (blocker?.startsWith('unsettled')) {
    refuse(`${scenarioId}: ${blocker}; an enrolled operator must use prometheus kbd gate settle --id <focused-gate-id> --reason <reason> --observed-disposition <file>`);
  }
  if (blocker) refuse(`${scenarioId}: ${blocker}; attempt retained, and any rerun requires a fresh authorized grant`);
  if (attempt.state === 'dispatched') refuse(`${scenarioId}: attempt ${attempt.attemptId} has a recorded dispatch disposition`);
  const reconciledAt = new Date().toISOString();
  writeAtomic(path.join(dir, 'attempt.json'), stableJson({ ...attempt, state: 'dispatched', finishedAt: reconciledAt,
    reconciliation: { at: reconciledAt, reason, gateIds: focused.planned.map(step => focused.record.starts[step.position]) } }));
  process.stdout.write(`RECONCILED phase=${context.phase} item=${scenarioId} attempt=${attempt.attemptId} commands=${focused.planned.length}\n`);
  showWorklist(context);
}

function settle() {
  const phase = opt('--phase');
  const scenarioId = opt('--item');
  const reason = opt('--reason');
  if (!phase || !scenarioId || !reason?.trim()) fail(EXIT.usage, 'settle needs --phase <id> --item <scenarioId> --reason <text>');
  const context = loadContext(phase);
  requireItems(context);
  requireScenario(context, scenarioId);
  const { attempt, dir, settled } = findAttempt(context, scenarioId, opt('--attempt'));
  if (attempt.focusedGrantSha256 !== undefined) {
    return reconcileFocused(context, scenarioId, attempt, dir, reason.trim());
  }
  if (settled) refuse(`${scenarioId}: attempt ${attempt.attemptId} is already settled`);
  const scopes = attempt.planned.map(entry => entry.scope);
  const active = Object.values(context.status.activeGates ?? {}).filter(gate => scopes.includes(gate.scope));
  if (attempt.state === 'dispatched' && !active.length) refuse(`${scenarioId}: attempt ${attempt.attemptId} is not unsettled`);
  const wanted = opt('--gate');
  if (wanted && !active.some(gate => gate.id === wanted)) refuse(`${scenarioId}: gate ${wanted} is not an unsettled start of this attempt`);
  const repair = eligibleRepair(context, scenarioId, context.journal ? readiness(context) : null);
  if (!repair.event) refuse(`${scenarioId}: ${repair.reason}`);
  const event = repair.event;
  const settledGates = [];
  for (const gate of active) {
    const out = kbd(context.root, ['gate', 'settle', '--id', gate.id, '--reason', reason.trim()]);
    if (out.status !== 0) fail(EXIT.state, `gate settle ${gate.id} failed: ${(out.stderr || '').trim()}`);
    settledGates.push(gate.id);
  }
  writeAtomic(path.join(dir, 'settled.json'), stableJson({ attemptId: attempt.attemptId, reason: reason.trim(), gates: settledGates,
    settledAt: new Date().toISOString(), authorization: { event, sha256: sha256(JSON.stringify(event)) } }));
  process.stdout.write(`SETTLED phase=${phase} item=${scenarioId} attempt=${attempt.attemptId} gates=${settledGates.length}\n`);
  showWorklist(context);
}

function worklist() {
  const phase = opt('--phase');
  if (!phase) fail(EXIT.usage, 'worklist needs --phase <id>');
  const context = loadContext(phase);
  if (context.journal) {
    const view = readiness(context);
    printView(view);
    process.exit((view.unresolvedIds.length || view.gateReasons.length) && !flag('--views-only') ? EXIT.open : EXIT.ok);
  }
  if (!supportsItems(context.snapshot)) {
    if (flag('--views-only')) process.exit(EXIT.ok);
    fail(EXIT.state, `phase ${phase}: the item path needs a version 2 contract with typed boundaryPacket commands`);
  }
  const derived = worklistOf(context);
  writeViews(context.phaseDir, derived);
  if (flag('--views-only')) process.exit(EXIT.ok);
  if (derived.open.length) {
    process.stdout.write(`${renderLines(derived).join('\n')}\n`);
    process.exit(EXIT.open);
  }
  const target = opt('--compose');
  if (target) {
    if (derived.cleared.some(item => item.entry?.attempt?.focusedGrantSha256 !== undefined)) {
      const changes = Object.values(context.status.phases?.[phase]?.changes ?? {});
      if (context.snapshot.status?.implementationComplete !== true || !changes.length
        || changes.some(change => change.implementationStatus !== 'complete')) {
        refuse('focused observations do not complete the parent implementation');
      }
    }
    writeAtomic(path.resolve(target), stableJson(composeEvidence({ worklist: derived, status: context.status,
      binding: context.binding, ledger: context.ledger, classic: context.classic })));
  }
  process.stdout.write(`${renderLines(derived)[0]}${target ? ` composed=${path.relative(context.root, path.resolve(target))}` : ''}\n`);
}

const commands = { worklist, run: runItem, record: recordObservation, settle, 'close-admitted': closeAdmitted };
if (flag('--resume-zero-start') && (command !== 'run' || !isDigest(opt('--grant')))) {
  fail(EXIT.usage, '--resume-zero-start requires run with an exact signed --grant');
}
if (!commands[command]) fail(EXIT.usage, `usage: kbd-item-run.mjs worklist|run|record|settle --phase <id> … (see the file header); default closure input is ${CLOSURE_INPUT}`);
commands[command]();
