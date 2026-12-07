// kbd-worklist.mjs — per-item open list for a contract-bound KBD phase (issue #267).
//
// Derives, from the bound contract snapshot, the append-only item ledger
// (<phaseDir>/evidence/items) and canonical gate receipts, which scenarios are
// still open and why. Nothing here writes phase state: the runtime journal and
// the ledger are the only stores; worklist.json / worklist.md are views.
//
// Shared byte-for-byte with the mini pack (lib/kbd/worklist.mjs). It takes the
// phase directory and canonical status as inputs and never resolves pack paths.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

export const ATTEMPT_SCHEMA = 'kbd.item-attempt/v1';
export const OBSERVATION_SCHEMA = 'kbd.item-observation/v1';
export const VERDICTS = ['PASS', 'FAIL', 'BLOCKED', 'NOT_EXERCISED'];
export const LEDGER_DIR = path.join('evidence', 'items');
export const CLOSURE_INPUT = path.join('evidence', 'closure-input.json');
const PREREQUISITE_DIR = '_prerequisites';
const BUDGET_CLASS_RANK = { measured: 0, estimate: 1, unknown: 2 };

export const sha256 = value => crypto.createHash('sha256').update(value).digest('hex');
export const readJson = file => JSON.parse(fs.readFileSync(file, 'utf8'));

/** Hash a project file; null when it is absent. */
export function hashFile(file) {
  try {
    return sha256(fs.readFileSync(file));
  } catch {
    return null;
  }
}

/** Port of the CLI's `digest_strings`: sha256 over NUL-terminated parts. */
export function digestParts(parts) {
  const hasher = crypto.createHash('sha256');
  for (const part of parts) {
    hasher.update(Buffer.from(String(part), 'utf8'));
    hasher.update(Buffer.from([0]));
  }
  return hasher.digest('hex');
}

/** The id `prometheus kbd gate run --kind integration` gives a start. */
export function gateId({ projectId, runId, scope, sourceRevision, argv }) {
  return digestParts([projectId, runId, 'Integration', scope, String(sourceRevision), digestParts(argv)]);
}

export const scenarioScope = (scenarioId, commandId) => `scenario:${scenarioId}:${commandId}`;

/** Scenario and command ids become directory names and scope segments: no separators, no dot names. */
const SAFE_ID = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
export const isSafeId = id => typeof id === 'string' && SAFE_ID.test(id) && id !== '__proto__';
export const isDigest = value => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);

const isRelativeFile = value => typeof value === 'string' && !path.isAbsolute(value)
  && value.split(path.sep).every(part => part && part !== '.' && part !== '..');

export function focusedSourceDigestMatches(projectRoot, source, digest) {
  if (!isRelativeFile(source) || !isDigest(digest)) return false;
  try {
    const file = path.join(fs.realpathSync(projectRoot), source);
    return fs.realpathSync(file) === file && fs.statSync(file).isFile() && hashFile(file) === digest;
  } catch {
    return false;
  }
}

export function focusedGrantFor(status, digest) {
  if (!isDigest(digest) || !Object.hasOwn(status.focusedGrants ?? {}, digest)) return null;
  const record = status.focusedGrants[digest];
  return record?.authority?.manifestSha256 === digest && record.manifest ? record : null;
}

/** True when the snapshot carries typed packet commands the item path can select. */
export function supportsItems(snapshot) {
  const commands = snapshot?.boundaryPacket?.commands;
  return snapshot?.contractVersion === '2' && Array.isArray(commands)
    && commands.every(command => command && typeof command === 'object' && Array.isArray(command.argv));
}

/**
 * Commands one scenario needs: packet prerequisites, its scenario commands, its
 * negative control. Every command of an item runs under that item's scope, so a
 * rerun's readiness is judged for the item and receipts never collide.
 */
export function selectCommands(snapshot, scenarioId) {
  const scenario = (snapshot.scenarioMatrix ?? []).find(entry => entry.id === scenarioId);
  if (!scenario) throw new Error(`scenario ${scenarioId} is not in the bound contract`);
  const commands = snapshot.boundaryPacket.commands;
  const unsafe = [scenarioId, ...commands.map(command => command.id)].find(id => !isSafeId(id));
  if (unsafe !== undefined) throw new Error(`id ${JSON.stringify(unsafe)} cannot name an item scope or ledger path`);
  const shape = (command, scope) => ({ id: command.id, kind: command.kind, argv: command.argv, cwd: command.cwd ?? '.', scope });
  const controlRef = scenario.negativeControl?.commandRef;
  const control = commands.find(command => command.id === controlRef && command.kind === 'negativeControl');
  return {
    prerequisites: commands.filter(command => command.kind === 'build' || command.kind === 'run')
      .map(command => shape(command, scenarioScope(scenarioId, command.id))),
    scenario: commands.filter(command => command.kind === 'scenario' && (command.scenarioIds ?? []).includes(scenarioId))
      .map(command => shape(command, scenarioScope(scenarioId, command.id))),
    control: control ? shape(control, scenarioScope(scenarioId, control.id)) : null,
  };
}

/** Read the command kinds from the actual contract that authorized the grant. */
function focusedSnapshot(phaseDir, contractDigest) {
  if (!isDigest(contractDigest)) throw new Error('invalid focused contract digest');
  const snapshotFile = path.join(phaseDir, 'adopted', `${contractDigest}.json`);
  if (hashFile(snapshotFile) !== contractDigest) throw new Error('original focused contract snapshot is missing or changed');
  const snapshot = readJson(snapshotFile);
  if (!supportsItems(snapshot)) throw new Error('original focused contract has no typed packet');
  return snapshot;
}

export function focusedCommands(phaseDir, digest, { manifest }, snapshot = focusedSnapshot(phaseDir, manifest.contractDigest)) {
  if (!isDigest(digest)) throw new Error('invalid focused grant digest');
  const parent = new Map(snapshot.boundaryPacket.commands.map(command => [command.id, command.kind]));
  if (!Array.isArray(manifest.steps) || parent.get(manifest.steps.at(-2)?.commandRef) !== 'scenario'
    || parent.get(manifest.steps.at(-1)?.commandRef) !== 'negativeControl') {
    throw new Error('item dispatch requires a behavior case and its dependent control');
  }
  const seen = new Set();
  return manifest.steps.map((step, position) => {
    const id = step.commandRef;
    const kind = parent.get(id);
    if (!isSafeId(id) || seen.has(id) || !['build', 'run', 'scenario', 'negativeControl'].includes(kind)
      || !Array.isArray(step.argv) || !step.argv.length || step.argv.some(arg => typeof arg !== 'string')
      || typeof step.cwd !== 'string') throw new Error('invalid focused command step');
    seen.add(id);
    return { id, kind, argv: step.argv, cwd: step.cwd, scope: `focused:${digest}:${position}`, position };
  });
}

/** A retained grant remains evidence for the exact original scenario and inputs. */
export function focusedAttemptSelection({ status, phaseDir, attempt }) {
  const record = focusedGrantFor(status, attempt.focusedGrantSha256);
  const manifest = record?.manifest;
  if (!manifest || manifest.projectId !== attempt.projectId || manifest.runId !== attempt.runId
    || manifest.phaseId !== attempt.phase || manifest.scenarioId !== attempt.scenarioId
    || manifest.contractDigest !== attempt.contractDigest || manifest.scenarioDigest !== attempt.scenarioDigest) {
    throw new Error('canonical focused grant does not match the attempt');
  }
  const original = focusedSnapshot(phaseDir, manifest.contractDigest);
  const planned = focusedCommands(phaseDir, attempt.focusedGrantSha256, record, original);
  return { record, planned, original, planRevision: status.planRevision };
}

function signedLegacySelectorAmendment(binding, grant, planRevision) {
  const authority = binding.authority;
  const raw = authority?.manifestRaw;
  if (binding.scenarioAdmission != null || binding.planRevision !== grant.planRevision
    || planRevision !== grant.planRevision
    || authority?.namespace !== 'prometheus-kbd-scope-amendment'
    || typeof raw !== 'string' || sha256(raw) !== authority.manifestSha256) return false;
  let manifest;
  try {
    manifest = JSON.parse(raw);
  } catch {
    return false;
  }
  return manifest?.action === 'amend-contract'
    && manifest.projectId === grant.projectId && manifest.runId === grant.runId && manifest.phaseId === grant.phaseId
    && manifest.approver === authority.approver && manifest.contractPath === binding.contractPath
    && manifest.newContractDigest === binding.contractDigest && isDigest(manifest.previousContractDigest)
    && manifest.previousContractDigest !== binding.contractDigest
    && manifest.scenarioChanges?.added?.length === 0 && manifest.scenarioChanges?.removed?.length === 0;
}

// A signed change may narrow an unscoped prerequisite to known scenarios.
// Every other command, its position among applicable commands, and the
// prerequisite execution definition must match the original attempt.
function retainAfterSelectorCorrection(binding, snapshot, { record, original, planRevision }, before, current) {
  const grant = record.manifest;
  if (!signedLegacySelectorAmendment(binding, grant, planRevision)
    || stableJson(before.controlScenarios) !== stableJson(current.controlScenarios)) return false;
  const inventory = stableJson(Object.keys(binding.scenarioDigests).sort());
  const scenarioIds = contract => stableJson(contract.scenarioMatrix.map(scenario => scenario.id).sort());
  const scenario = contract => stableJson(contract.scenarioMatrix.find(row => row.id === grant.scenarioId));
  if (inventory !== scenarioIds(original) || inventory !== scenarioIds(snapshot)
    || scenario(original) !== scenario(snapshot)) return false;
  const commands = snapshot.boundaryPacket.commands;
  const byId = new Map(commands.map(command => [command.id, command]));
  if (byId.size !== commands.length) return false;
  const retained = [];
  for (const command of before.commands) {
    const adopted = byId.get(command.id);
    if (!adopted) return false;
    if (stableJson(command) === stableJson(adopted)) {
      retained.push(command);
      continue;
    }
    const { scenarioIds: originalIds, ...originalDefinition } = command;
    const { scenarioIds: adoptedIds, ...adoptedDefinition } = adopted;
    if (!['build', 'run'].includes(command.kind) || (originalIds ?? []).length
      || !Array.isArray(adoptedIds) || !adoptedIds.length || new Set(adoptedIds).size !== adoptedIds.length
      || !adoptedIds.every(id => Object.hasOwn(binding.scenarioDigests, id))
      || stableJson(originalDefinition) !== stableJson(adoptedDefinition)) return false;
    if (adoptedIds.includes(grant.scenarioId)) retained.push(adopted);
  }
  return stableJson(retained) === stableJson(current.commands);
}

export function focusedBindingBlocker(binding, snapshot, { record, planned, original, planRevision }) {
  const { scenarioId, scenarioDigest, contractDigest } = record.manifest;
  if (binding.scenarioDigests?.[scenarioId] !== scenarioDigest) return 'amended-scenario';
  if (binding.contractDigest === contractDigest) return null;
  if ((binding.amendedScenarios ?? []).includes(scenarioId)) return 'amended-scenario';
  // The scenario digest excludes packet commands and sharing with other scenarios.
  const effectiveCommands = source => {
    const scenario = source.scenarioMatrix.find(item => item.id === scenarioId);
    const controlRef = scenario?.negativeControl?.commandRef;
    const linked = command => (command.scenarioIds ?? []).includes(scenarioId);
    const commands = source.boundaryPacket.commands.filter(command => command.id === controlRef
      || (command.kind === 'scenario' && linked(command))
      || (['build', 'run'].includes(command.kind) && (!(command.scenarioIds ?? []).length || linked(command))));
    const controlScenarios = source.scenarioMatrix.filter(item => item.negativeControl?.commandRef === controlRef)
      .map(item => item.id).sort();
    return { commands, controlScenarios };
  };
  const current = effectiveCommands(snapshot);
  const before = effectiveCommands(original);
  if (planned.some(step => !current.commands.some(command => command.id === step.id))) return 'amended-scenario-commands';
  if (stableJson(current) !== stableJson(before)
    && !retainAfterSelectorCorrection(binding, snapshot, { record, original, planRevision }, before, current)) return 'amended-scenario-commands';
  return null;
}

export function focusedReceiptFor(status, record, command, phase) {
  const receipt = receiptFor(status, command.scope, phase);
  if (!receipt || receipt.gateId !== record.starts?.[command.position]) return null;
  const expected = gateId({ projectId: status.projectId, runId: status.runId, scope: command.scope,
    sourceRevision: receipt.sourceRevision, argv: command.argv });
  return receipt.gateId === expected ? receipt : null;
}

/** Recheck the exact prepared source and executables before accepting the observation. */
export function focusedInputBlocker({ manifest }) {
  const root = manifest.preparedRoot;
  const files = new Map();
  try {
    if (!path.isAbsolute(root) || fs.realpathSync(root) !== root || !fs.statSync(root).isDirectory()) {
      return 'stale-source(focused prepared root is unavailable)';
    }
    const inputs = Object.entries(manifest.inputDigests ?? {});
    if (!inputs.length) return 'stale-source(focused input digests are unavailable)';
    for (const [relative, digest] of inputs) {
      if (!isRelativeFile(relative)) {
        return 'stale-source(focused input path is outside its prepared root)';
      }
      files.set(path.join(root, relative), digest);
    }
    for (const step of manifest.steps) {
      const file = step.executablePath;
      if (!path.isAbsolute(file) || (files.has(file) && files.get(file) !== step.executableSha256)) {
        return 'stale-source(focused executable identity is inconsistent)';
      }
      files.set(file, step.executableSha256);
    }
    for (const [file, digest] of files) {
      if (!isDigest(digest) || fs.realpathSync(file) !== file || !fs.statSync(file).isFile() || hashFile(file) !== digest) {
        return `stale-source(${file})`;
      }
    }
  } catch (error) {
    return `stale-source(${error.path ?? 'focused prepared inputs are unavailable'})`;
  }
  return null;
}

export function legacyControlComparison(status, attempt, selected, expectedExit) {
  if (!Number.isInteger(expectedExit) || expectedExit < 1 || expectedExit > 125 || !selected) return null;
  const receipt = receiptFor(status, selected.scope, attempt.phase);
  const captured = attempt.commands.find(c => c.kind === 'negativeControl' && c.scope === selected.scope && c.commandId === selected.id);
  if (!receipt || receipt.outcome !== 'failed' || captured?.gateId !== receipt.gateId || receipt.exitCode !== captured.exitCode
    || captured.outcome !== receipt.outcome || !Number.isInteger(receipt.exitCode)
    || receipt.gateId !== gateId({...status,scope:selected.scope,sourceRevision:receipt.sourceRevision,argv:selected.argv})) return null;
  return {receipt:receipt.gateId, expectedExit, observedExit:receipt.exitCode, matched:receipt.exitCode === expectedExit};
}

export function focusedPassBlocker(status, attempt, { record, planned, original }) {
  if (!Array.isArray(attempt.commands)) return 'receipt-mismatch(attempt command facts unavailable)';
  for (const command of planned) {
    const receipt = focusedReceiptFor(status, record, command, attempt.phase);
    const captured = attempt.commands.find(facts => facts.commandId === command.id && facts.scope === command.scope);
    if (!receipt || captured?.gateId !== receipt.gateId) return `receipt-mismatch(${command.id})`;
    const rejection = original.scenarioMatrix.find(s => s.id === attempt.scenarioId)?.negativeControl;
    if (command.kind === 'negativeControl' && rejection?.expectedExit !== undefined) {
      if (!legacyControlComparison(status, attempt, command, rejection.expectedExit)?.matched) return 'control-outcome-failed';
    } else if (receipt.outcome !== 'passed' || receipt.exitCode !== 0) return `gate-not-passed(${command.id})`;
  }
  return focusedInputBlocker(record);
}

export function focusedRecoveryBlocker(status, attempt, dir, { record, planned }) {
  const active = activeGatesFor(status, planned.map(command => command.scope));
  if (active.length) return `unsettled(${active[0].id})`;
  if (!Object.keys(record.starts ?? {}).length) return 'focused-pre-start-absence(no canonical start recorded)';
  for (const command of planned) {
    const receipt = focusedReceiptFor(status, record, command, attempt.phase);
    if (!receipt) return `focused-incomplete-dispatch(${command.id} has no exact terminal receipt)`;
    if (receipt.outcome === 'blocked') return `gate-blocked(${receipt.summary})`;
    const captured = Array.isArray(attempt.commands)
      && attempt.commands.find(facts => facts.commandId === command.id && facts.scope === command.scope);
    if (!captured || captured.gateId !== receipt.gateId || captured.outcome !== receipt.outcome || captured.exitCode !== receipt.exitCode
      || captured.kind !== command.kind || captured.cwd !== command.cwd || stableJson(captured.argv) !== stableJson(command.argv)
      || captured.stdout?.path !== `stdout-${command.id}.txt` || captured.stderr?.path !== `stderr-${command.id}.txt`
      || ![captured.stdout, captured.stderr].every(file => isDigest(file.sha256) && hashFile(path.join(dir, file.path)) === file.sha256)) {
      return `focused-missing-evidence(${command.id} captured facts or raw outputs are absent or changed)`;
    }
  }
  return null;
}

/** Match the signed amendment to the native repair decision or a legacy failed gate. */
export function frozenRepairApproval({ status, binding, phase, phaseDir, scenarioId, authorizer, ledger, readiness }) {
  const bad = reason => ({ reason });
  if (!isSafeId(scenarioId)) return bad('frozen B5 requires one exact --item');
  const authority = binding.authority;
  let manifest;
  try {
    manifest = JSON.parse(authority?.manifestRaw);
  } catch {
    return bad('frozen B5 requires a current operator-signed amend-contract binding');
  }
  const reason = /^Validation repair ([A-Za-z0-9][A-Za-z0-9._-]*) after gate ([0-9a-f]{64})(?:[\s:]|$)/.exec(manifest?.reason ?? '');
  const failedGateId = reason?.[2];
  const changes = manifest?.scenarioChanges;
  if (manifest?.action !== 'amend-contract' || manifest.approver !== authorizer || authority.approver !== authorizer
    || sha256(authority.manifestRaw) !== authority.manifestSha256
    || manifest.projectId !== status.projectId || manifest.runId !== status.runId || manifest.phaseId !== phase
    || status.activePath?.phaseId !== phase || binding.planRevision !== status.planRevision
    || manifest.newContractDigest !== binding.contractDigest || manifest.contractPath !== binding.contractPath
    || !isDigest(manifest.previousContractDigest) || manifest.previousContractDigest === binding.contractDigest
    || !Object.hasOwn(binding.scenarioDigests ?? {}, scenarioId) || reason?.[1] !== scenarioId
    || changes?.added?.length !== 0 || changes.removed?.length !== 0
    || (changes.modified ?? []).some(id => id !== scenarioId)) {
    return bad('the current signed amendment must name the authorizer and exact failed item and gate');
  }
  if (binding.scenarioAdmission != null) {
    const blocker = readiness?.blockers?.find(entry => entry.scenarioId === scenarioId);
    if (readiness?.mode !== 'scenario-admission' || readiness.phaseId !== phase
      || readiness.contractDigest !== binding.contractDigest || readiness.revision !== status.revision
      || blocker?.nextAction !== 'repair' || blocker.repairFailureReceipt !== failedGateId || readiness.gateReasons?.length) {
      return bad('native readiness must confirm the scoped repair under this exact binding and revision');
    }
    // The native writer checked the amendment against its authenticated failure.
    // A semantic failure can have a zero process exit, including on a focused first run.
    return { approval: { authoritySha256: authority.manifestSha256, failedGateId } };
  }
  const attempt = (ledger.attempts[scenarioId] ?? []).filter(entry => !entry.name.startsWith('focused-')).at(-1)?.attempt;
  if (attempt?.state !== 'dispatched' || attempt.phase !== phase || attempt.scenarioId !== scenarioId
    || attempt.projectId !== status.projectId || attempt.runId !== status.runId
    || attempt.contractDigest !== manifest.previousContractDigest || !isDigest(attempt.attemptId)) {
    return bad('frozen B5 needs a completed dispatch record for this item under the prior binding');
  }
  const facts = Array.isArray(attempt.commands) && attempt.commands.find(command => command.gateId === failedGateId);
  const receipt = facts && receiptFor(status, facts.scope, phase);
  if (!facts || !isSafeId(facts.commandId) || facts.scope !== scenarioScope(scenarioId, facts.commandId)
    || !receipt || receipt.gateId !== failedGateId || receipt.outcome !== 'failed' || facts.outcome !== 'failed'
    || !Number.isInteger(receipt.exitCode) || receipt.exitCode === 0 || facts.exitCode !== receipt.exitCode
    || !Array.isArray(facts.argv) || gateId({ projectId: status.projectId, runId: status.runId, scope: facts.scope,
      sourceRevision: receipt.sourceRevision, argv: facts.argv }) !== failedGateId) {
    return bad('the signed failure does not match a canonical failed gate for the same item and recorded attempt');
  }
  let selected;
  try {
    selected = selectCommands(focusedSnapshot(phaseDir, manifest.previousContractDigest), scenarioId);
  } catch (error) {
    return bad(`cannot read the prior adopted packet: ${error.message}`);
  }
  const command = [...selected.prerequisites, ...selected.scenario, selected.control].find(candidate => candidate?.id === facts.commandId);
  if (!command || command.kind !== facts.kind || command.cwd !== facts.cwd || stableJson(command.argv) !== stableJson(facts.argv)) {
    return bad('the failed gate does not match the prior adopted command for this item');
  }
  return { approval: { authoritySha256: authority.manifestSha256, failedGateId, failedAttemptId: attempt.attemptId } };
}

/** Read the item ledger. `present` is true once any attempt directory exists. */
export function readLedger(phaseDir) {
  const root = path.join(phaseDir, LEDGER_DIR);
  const attempts = Object.create(null);
  if (!fs.existsSync(root)) return { present: false, attempts, root };
  for (const scenarioId of fs.readdirSync(root).sort()) {
    const scenarioDir = path.join(root, scenarioId);
    if (scenarioId.startsWith('_') || !fs.statSync(scenarioDir).isDirectory()) continue;
    for (const name of fs.readdirSync(scenarioDir).sort()) {
      const dir = path.join(scenarioDir, name);
      if (!fs.statSync(dir).isDirectory()) continue;
      const read = file => {
        try {
          return readJson(path.join(dir, file));
        } catch {
          return null;
        }
      };
      (attempts[scenarioId] ??= []).push({
        dir, name, attempt: read('attempt.json'), observation: read('observation.json'), settled: read('settled.json'),
      });
    }
    const entries = attempts[scenarioId] ?? [];
    if (entries.some(entry => entry.name.startsWith('focused-'))) {
      const sequence = entry => entry.attempt?.sequence ?? (Number(entry.name.split('-')[0]) || null);
      const created = entry => {
        const info = fs.statSync(entry.dir);
        return info.birthtimeMs || info.mtimeMs;
      };
      const order = entries.every(sequence) ? sequence : created;
      entries.sort((left, right) => order(left) - order(right));
    }
  }
  return { present: Object.keys(attempts).length > 0, attempts, root };
}

export const prerequisiteMarker = (phaseDir, scenarioId, commandId) =>
  path.join(phaseDir, LEDGER_DIR, PREREQUISITE_DIR, `${scenarioId}--${commandId}.json`);

/** Latest integration receipt of one scope, recorded against this phase. */
export const receiptFor = (status, scope, phase) => Object.values(status.latestGateReceipts ?? {})
  .find(receipt => receipt.kind === 'integration' && receipt.scope === scope && receipt.phaseId === phase) ?? null;
const activeGatesFor = (status, scopes) => Object.values(status.activeGates ?? {})
  .filter(gate => scopes.includes(gate.scope));

function nextAction(reason, phase, id, boundary, focused, entry) {
  const run = `kbd-item-run.mjs run --phase ${phase} --item ${id}`;
  const authorize = `record the owner's B5 authorization (kbd-boundary-authorize.mjs --boundary B5 --item ${id})`;
  if (reason === 'awaiting-observation') {
    return `read the attempt output, then: kbd-item-run.mjs record --phase ${phase} --item ${id} --entry <file>`;
  }
  if (focused) {
    if (reason.startsWith('unsettled')) {
      return 'inspect the focused gate and have the enrolled operator settle it with observed terminal child evidence';
    }
    if (reason === 'focused-dispatch-interrupted') {
      return `reconcile the captured dispatch: kbd-item-run.mjs settle --phase ${phase} --item ${id} --reason <text>`;
    }
    if (reason.startsWith('focused-pre-start-absence') && entry?.observation?.entry?.status === 'BLOCKED'
      && isDigest(entry.attempt?.focusedGrantSha256) && !fs.existsSync(path.join(entry.dir, '.zero-start-resume-claim'))) {
      return `for a recorded missing report directory, restore it and use: ${run} --grant ${entry.attempt.focusedGrantSha256} --resume-zero-start`;
    }
    if (reason.startsWith('focused-') || reason.startsWith('gate-blocked')) {
      return 'preserve this attempt and its evidence; any rerun requires a fresh authorized grant';
    }
    return 'inspect the original signed grant and retained focused receipts before seeking any new authorization';
  }
  if (reason.startsWith('unsettled')) {
    return `reconcile the lost run's effects, ${authorize}, then: kbd-item-run.mjs settle --phase ${phase} --item ${id}`;
  }
  if (reason.startsWith('receipts-unavailable')) return 'update the prometheus binary, then rerun the finish entry';
  if (boundary === 'B4') return `with the B4 authorization recorded: ${run}`;
  return `complete the agreed repair, ${authorize}, then: ${run}`;
}

/** Why one ledger attempt does not clear its scenario; null when it clears. */
function attemptBlocker({ entry, scenarioId, snapshot, status, binding, phaseDir, projectRoot, phase }) {
  const { attempt, observation, settled, dir } = entry;
  if (entry.name.startsWith('focused-') && attempt?.focusedGrantSha256 !== entry.name.slice('focused-'.length)) {
    return 'focused-missing-evidence(attempt stub is unreadable or lacks its grant identity)';
  }
  if (!attempt) return 'unsettled(attempt record unreadable)';
  let focused;
  let selected;
  try {
    if (attempt.focusedGrantSha256 !== undefined) {
      if (attempt.scenarioId !== scenarioId) return 'identity-mismatch(scenarioId)';
      focused = focusedAttemptSelection({ status, phaseDir, attempt });
    } else selected = selectCommands(snapshot, scenarioId);
  } catch (error) {
    return `identity-mismatch(${error.message})`;
  }
  const planned = focused?.planned ?? [...selected.prerequisites, ...selected.scenario, ...(selected.control ? [selected.control] : [])];
  const scopes = planned.map(command => command.scope);
  const active = activeGatesFor(status, scopes);
  if (active.length) return `unsettled(${active[0].id})`;
  if (focused && (attempt.state !== 'dispatched' || !Object.keys(focused.record.starts ?? {}).length)) {
    return focusedRecoveryBlocker(status, attempt, dir, focused) ?? 'focused-dispatch-interrupted';
  }
  if (attempt.state !== 'dispatched') {
    return settled ? `gate-blocked(abandoned: ${settled.reason})` : `unsettled(attempt ${attempt.attemptId})`;
  }
  if (attempt.phase !== phase) return 'identity-mismatch(phase)';
  if (attempt.projectId !== status.projectId) return 'identity-mismatch(projectId)';
  if (attempt.runId !== status.runId) return 'identity-mismatch(runId)';
  const boundDigest = binding.scenarioDigests?.[scenarioId];
  const carried = attempt.contractDigest !== binding.contractDigest;
  if (focused) {
    const blocker = focusedBindingBlocker(binding, snapshot, focused);
    if (blocker) return blocker;
  } else if (attempt.scenarioDigest !== boundDigest || (carried && (binding.amendedScenarios ?? []).includes(scenarioId))) {
    return 'amended-scenario';
  }
  const ran = new Map((attempt.commands ?? []).map(command => [command.commandId, command]));
  const blocked = (attempt.commands ?? []).find(command => command.outcome === 'blocked');
  if (blocked) return `gate-blocked(${blocked.commandId}: ${blocked.summary ?? 'blocked'})`;
  const failedPrerequisite = (attempt.commands ?? []).find(command =>
    (command.kind === 'build' || command.kind === 'run') && command.outcome !== 'passed');
  if (failedPrerequisite) return `prerequisite-failed(${failedPrerequisite.commandId})`;
  if (!observation) return 'awaiting-observation';
  if (observation.attemptId !== attempt.attemptId) return 'evidence-mismatch(observation belongs to another attempt)';
  const verdict = observation.entry?.status;
  if (verdict === 'FAIL') return 'product-oracle-unmet';
  if (verdict === 'NOT_EXERCISED') return 'not-exercised';
  if (verdict !== 'PASS') return 'blocked-observation';
  const stated = value => typeof value === 'string' && value.trim().length > 0;
  if (!stated(observation.entry.attempted) || !stated(observation.entry.observed)) return 'not-exercised';
  if (!status.latestGateReceipts) return 'receipts-unavailable(update prometheus)';
  const required = focused?.planned ?? [...selected.scenario, ...(selected.control ? [selected.control] : [])];
  const rejection = snapshot.scenarioMatrix.find(s => s.id === scenarioId)?.negativeControl;
  if (rejection?.expectedExit !== undefined) {
    const control = required.find(c => c.id === rejection.commandRef && c.kind === 'negativeControl');
    if (!legacyControlComparison(status, attempt, control, rejection.expectedExit)?.matched) return 'control-outcome-failed';
  }
  if (focused) {
    const blocker = focusedPassBlocker(status, attempt, focused);
    if (blocker) return blocker;
    const applicable = snapshot.boundaryPacket.commands.filter(command => ['build', 'run'].includes(command.kind)
      ? !(command.scenarioIds ?? []).length || command.scenarioIds.includes(scenarioId)
      : command.kind === 'scenario' && (command.scenarioIds ?? []).includes(scenarioId));
    const omitted = applicable.find(command => !focused.planned.some(step => step.id === command.id));
    if (omitted) return `focused-partial-evidence(${omitted.id} was not exercised)`;
  } else {
    if (!selected.control) return 'receipt-mismatch(negative control missing from the bound packet)';
    for (const command of required) {
      const recorded = ran.get(command.id);
      const receipt = receiptFor(status, command.scope, phase);
      if (!recorded || !receipt || receipt.gateId !== recorded.gateId) return `receipt-mismatch(${command.id})`;
      const expected = gateId({ projectId: status.projectId, runId: status.runId, scope: command.scope,
        sourceRevision: receipt.sourceRevision, argv: command.argv });
      if (expected !== receipt.gateId) return `receipt-mismatch(${command.id})`;
      if (command.kind === 'scenario' && (receipt.outcome !== 'passed' || receipt.exitCode !== 0)) {
        return `receipt-mismatch(${command.id}: scenario command did not exit 0)`;
      }
      if (receipt.outcome === 'blocked') return `gate-blocked(${command.id}: ${receipt.summary})`;
    }
  }
  const cited = new Map((observation.evidenceFiles ?? []).map(file => [file.path, file.sha256]));
  for (const command of required) {
    const outputs = [ran.get(command.id).stdout, ran.get(command.id).stderr].filter(Boolean);
    const citedOutput = outputs.find(output => cited.has(output.path));
    if (!citedOutput) return `evidence-mismatch(${command.id} output not cited)`;
  }
  // A cited file must be one this attempt captured, unchanged since the runner hashed it.
  const captured = new Map((attempt.commands ?? []).flatMap(command => [command.stdout, command.stderr])
    .filter(Boolean).map(output => [output.path, output.sha256]));
  for (const [file, digest] of cited) {
    if (!captured.has(file) || captured.get(file) !== digest) return `evidence-mismatch(${file})`;
    if (hashFile(path.join(dir, file)) !== digest) return `evidence-mismatch(${file})`;
  }
  const sources = Object.entries(observation.sourceDigests ?? {});
  if (!sources.length) return 'stale-source(no source digests recorded)';
  for (const [source, digest] of sources) {
    const matches = focused ? focusedSourceDigestMatches(projectRoot, source, digest) : hashFile(path.join(projectRoot, source)) === digest;
    if (!matches) return `stale-source(${source})`;
  }
  return null;
}

/** File-level validity of a classic whole-packet results file, as close-eval judges it. */
function classicFileBlocker({ classic, status, binding, projectRoot, phase }) {
  if (classic.phase !== phase) return 'identity-mismatch(phase)';
  if (classic.projectId && classic.projectId !== status.projectId) return 'identity-mismatch(projectId)';
  if (classic.runId !== status.runId) return 'identity-mismatch(runId)';
  if (classic.contractDigest !== binding.contractDigest) return 'identity-mismatch(contractDigest)';
  const sources = Object.entries(classic.sourceDigests ?? {});
  if (!sources.length) return 'stale-source(no source digests recorded)';
  for (const [source, digest] of sources) {
    if (hashFile(path.join(projectRoot, source)) !== digest) return `stale-source(${source})`;
  }
  return null;
}

// In classic packets substeps may suffix the adopted ID. Prefer the longest
// match so a similarly named scenario never lends its evidence to this item.
export function classicItemEntries(packet, binding, scenarioId) {
  const ids = Object.keys(binding.scenarioDigests ?? {}).sort((left, right) => right.length - left.length);
  return (packet?.scenarios ?? []).filter(entry => typeof entry.id === 'string' &&
    ids.find(id => entry.id === id || entry.id.startsWith(id + '-')) === scenarioId);
}

function classicBlocker(entries) {
  if (entries.some(entry => entry.status === 'FAIL')) return 'product-oracle-unmet';
  const empty = value => value === undefined || value === null || value.length === 0;
  if (entries.some(entry => empty(entry.attempted) || empty(entry.observed) || empty(entry.evidence))) return 'not-exercised';
  if (entries.some(entry => entry.status === 'NOT_EXERCISED')) return 'not-exercised';
  if (entries.some(entry => entry.status !== 'PASS')) return 'blocked-observation';
  return null;
}

export const candidateDispatchBlocked = reason =>
  reason.startsWith('unsettled') || reason.startsWith('gate-blocked') || reason === 'blocked-observation';

// Each stream case kind and the build kind it must follow.
const STREAM_BUILD_KINDS = Object.freeze({
  'kbd.focused-stream-refusal-recovery/v1': 'kbd.focused-stream-refusal-build/v1',
  'kbd.focused-stream-followup-recovery/v1': 'kbd.focused-stream-followup-build/v1',
});

// Build-only recovery has no behavior attempt in the item ledger. Its successful
// signed gate sits between the last failed item and the signed replacement case.
function followsFocusedAttempt(status, record, previous) {
  if (record.recoveredFrom === previous) return true;
  const build = focusedGrantFor(status, record.recoveredFrom);
  if (!build || build.recoveredFrom !== previous || build.manifest.steps.length !== 1) return false;
  try {
    const final = JSON.parse(record.authority.manifestRaw);
    const receipt = status.latestGateReceipts?.['integration:focused:' + record.recoveredFrom + ':0'];
    return STREAM_BUILD_KINDS[final.kind] !== undefined && final.originalGrantSha256 === previous
      && final.streamRepair.buildGrantSha256 === record.recoveredFrom
      && JSON.parse(build.authority.manifestRaw).kind === STREAM_BUILD_KINDS[final.kind]
      && receipt?.outcome === 'passed' && receipt.exitCode === 0
      && receipt.gateId === final.streamRepair.buildGateId && build.starts?.[0] === receipt.gateId;
  } catch { return false; }
}

/**
 * Derive the open and cleared items of a phase.
 * @param {{snapshot: object, status: object, binding: object, phase: string, phaseDir: string,
 *   projectRoot: string, ledger?: object, classic?: object|null}} input
 */
export function deriveWorklist({ snapshot, status, binding, phase, phaseDir, projectRoot, ledger = readLedger(phaseDir), classic = null }) {
  const unusedGrants = Object.entries(status.focusedGrants ?? {}).filter(([digest, record]) => {
    const grant = record?.manifest;
    return isDigest(digest) && record?.authority?.manifestSha256 === digest && !Object.keys(record.starts ?? {}).length
      && grant?.steps?.length >= 2 && grant.projectId === status.projectId && grant.runId === status.runId && grant.planRevision === status.planRevision
      && grant.phaseId === phase && grant.contractDigest === binding.contractDigest
      && grant.scenarioDigest === binding.scenarioDigests?.[grant.scenarioId];
  });
  const open = [];
  const cleared = [];
  const classicFile = classic ? classicFileBlocker({ classic, status, binding, projectRoot, phase }) : null;
  for (const scenarioId of Object.keys(binding.scenarioDigests ?? {}).sort()) {
    const attempts = ledger.attempts[scenarioId] ?? [];
    const entries = classicItemEntries(classic, binding, scenarioId);
    const boundary = attempts.some(entry => !entry.name.startsWith('focused-')) || entries.length ? 'B5' : 'B4';
    let reason;
    let source = null;
    let focused = false;
    if (attempts.length) {
      const entry = attempts.at(-1);
      reason = attemptBlocker({ entry, scenarioId, snapshot, status, binding, phaseDir, projectRoot, phase });
      focused = entry.name.startsWith('focused-');
      source = { kind: 'ledger', attemptId: entry.attempt?.attemptId ?? entry.name, entry };
    } else if (entries.length) {
      reason = classicFile ?? classicBlocker(entries);
      if (!reason && snapshot.scenarioMatrix.find(s => s.id === scenarioId)?.negativeControl?.expectedExit !== undefined) {
        reason = 'control-receipt-required';
      }
      source = { kind: 'classic', entries };
    } else {
      reason = 'never-run';
    }
    const priorGrant = source?.entry?.attempt?.focusedGrantSha256;
    let candidateGrant;
    if (priorGrant) {
      const pending = unusedGrants.find(([, record]) => {
        if (record.recoveredFrom !== priorGrant || record.manifest.scenarioId !== scenarioId
          || record.manifest.ownerChange !== status.activePath?.changeId
          || record.manifest.ownerTask !== status.activePath?.taskId) return false;
        try {
          const raw = record.authority.manifestRaw;
          return sha256(raw) === record.authority.manifestSha256
            && JSON.parse(raw).kind === 'kbd.focused-candidate-requalification/v1';
        } catch {
          return false;
        }
      });
      if (pending) {
        [candidateGrant] = pending;
        reason ??= 'candidate-requalification-pending';
      }
    }
    if (reason) {
      const grants = unusedGrants.filter(([, record]) => record.manifest.scenarioId === scenarioId
        && (record.recoveredFrom
          ? followsFocusedAttempt(status, record, priorGrant) && record.manifest.ownerChange === status.activePath?.changeId
            && record.manifest.ownerTask === status.activePath?.taskId
          : reason === 'never-run'));
      const candidateBlocked = candidateGrant && candidateDispatchBlocked(reason);
      const action = grants.length === 1 && !candidateBlocked
        ? `kbd-item-run.mjs run --phase ${phase} --item ${scenarioId} --grant ${grants[0][0]}`
        : nextAction(reason, phase, scenarioId, boundary, focused, source?.entry);
      open.push({ id: scenarioId, reason, boundary, nextAction: action, ...(candidateGrant && { candidateGrant }) });
    } else cleared.push({ id: scenarioId, ...source });
  }
  return { phase, contractDigest: binding.contractDigest, open, cleared };
}

function mergeBudget(sources, repairCount) {
  const values = {};
  for (const source of sources) {
    for (const [dimension, reported] of Object.entries(source?.values ?? {})) {
      const known = reported && reported.value !== null && reported.value !== undefined && (reported.class ?? 'unknown') !== 'unknown';
      const current = values[dimension];
      if (!known) {
        values[dimension] = { value: null, class: 'unknown' };
      } else if (!current) {
        values[dimension] = { value: reported.value, class: reported.class };
      } else if (current.class !== 'unknown') {
        const weakest = BUDGET_CLASS_RANK[reported.class] > BUDGET_CLASS_RANK[current.class] ? reported.class : current.class;
        values[dimension] = { value: Math.max(current.value, reported.value), class: weakest };
      }
    }
  }
  const reportedRepairs = values.repairAttempts?.class !== 'unknown' ? values.repairAttempts?.value ?? 0 : 0;
  if (repairCount >= reportedRepairs) values.repairAttempts = { value: repairCount, class: 'measured' };
  return values;
}

/** Digests of the authorization events already spent on an attempt, across every item. */
export const spentAuthorizations = ledger => new Set(Object.values(ledger.attempts).flat()
  .map(entry => entry.attempt?.authorization?.sha256).filter(Boolean));

/** Count of B5 attempts recorded in the ledger across every item. */
export const repairAttemptCount = ledger => Object.values(ledger.attempts).flat()
  .filter(entry => entry.attempt?.boundary === 'B5').length;

/** Compose whole-phase evidence, in the boundary-results.json shape, from cleared items. */
export function composeEvidence({ worklist, status, binding, ledger, classic = null }) {
  if (worklist.open.length) throw new Error('cannot compose closure evidence while items are open');
  const scenarios = [];
  const sourceDigests = {};
  const budgets = [];
  let executedBy = classic?.executedBy;
  let classicUsed = false;
  for (const item of worklist.cleared) {
    if (item.kind === 'classic') {
      classicUsed = true;
      scenarios.push(...item.entries);
      continue;
    }
    const { attempt, observation, name } = item.entry;
    const carried = attempt.contractDigest !== binding.contractDigest;
    scenarios.push({
      ...observation.entry, id: item.id, status: 'PASS', scenarioDigest: attempt.scenarioDigest,
      ...(carried ? { carriedFrom: { contractDigest: attempt.contractDigest } } : {}),
      attemptId: attempt.attemptId, attemptPath: path.join(LEDGER_DIR, item.id, name), evidenceFiles: observation.evidenceFiles,
    });
    Object.assign(sourceDigests, observation.sourceDigests);
    budgets.push(observation.budgetConsumption);
    executedBy = observation.executedBy ?? executedBy;
  }
  if (classicUsed) {
    Object.assign(sourceDigests, classic.sourceDigests);
    budgets.push(classic.budgetConsumption);
  }
  return {
    phase: worklist.phase, projectId: status.projectId, runId: status.runId, contractDigest: binding.contractDigest,
    composedBy: 'kbd-worklist', sourceDigests,
    budgetConsumption: { source: 'composed from item attempts (self-reported per attempt)', values: mergeBudget(budgets, repairAttemptCount(ledger)) },
    ...(executedBy ? { executedBy } : {}),
    scenarios,
  };
}

/** Stable JSON bytes: recursively sorted keys, two-space indent, one trailing newline. */
export function stableJson(value) {
  const sort = input => {
    if (Array.isArray(input)) return input.map(sort);
    if (input && typeof input === 'object') return Object.fromEntries(Object.keys(input).sort().map(key => [key, sort(input[key])]));
    return input;
  };
  return `${JSON.stringify(sort(value), null, 2)}\n`;
}

export function writeAtomic(file, bytes) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const temporary = `${file}.tmp-${process.pid}`;
  fs.writeFileSync(temporary, bytes);
  fs.renameSync(temporary, file);
}

/** One line per open item, preceded by the summary line. */
export function renderLines(worklist) {
  return [
    `OPEN phase=${worklist.phase} open=${worklist.open.length} cleared=${worklist.cleared.length}`,
    ...worklist.open.map(item => `  ${item.id} ${item.boundary} ${item.reason} -> ${item.nextAction}`),
  ];
}

/** Regenerated views beside the phase's other derived files; never authoritative. */
export function writeViews(phaseDir, worklist) {
  const view = {
    schema: 'kbd.worklist-view/v1', derived: true, phase: worklist.phase, contractDigest: worklist.contractDigest,
    open: worklist.open, cleared: worklist.cleared.map(item => ({ id: item.id, source: item.kind, attemptId: item.attemptId ?? null })),
  };
  writeAtomic(path.join(phaseDir, 'worklist.json'), stableJson(view));
  const rows = worklist.open.map(item => `| ${item.id} | ${item.boundary} | ${item.reason} | ${item.nextAction} |`);
  writeAtomic(path.join(phaseDir, 'worklist.md'), [
    `# Open items — ${worklist.phase}`, '',
    'Derived view. The item ledger and canonical gate receipts are authoritative.', '',
    `Open: ${worklist.open.length}. Cleared: ${worklist.cleared.length}.`, '',
    ...(rows.length ? ['| Item | Boundary | Reason | Next action |', '|---|---|---|---|', ...rows] : ['No open items.']), '',
  ].join('\n'));
}
