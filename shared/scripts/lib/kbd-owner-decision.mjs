// Detached operator decisions use KBD's enrolled OpenSSH principals and namespace.
// The signer supplies only the signed decision and signature, never a verification key.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
export { classicItemEntries } from './kbd-worklist.mjs';
import { classicItemEntries, frozenRepairApproval, isDigest, isSafeId, readJson, readLedger, repairAttemptCount, sha256, spentAuthorizations, stableJson } from './kbd-worklist.mjs';

const namespace = 'prometheus-kbd-scope-amendment';

export function readApproval(file, signature) {
  if (!file || !signature) throw new Error('a separate owner decision requires --authorization FILE and --signature SIG');
  return { manifest: fs.readFileSync(file, 'utf8'), signature: fs.readFileSync(signature, 'utf8') };
}

// Serialize short file updates. A busy writer leaves the operation unapplied.
// On a killed writer keep the lock visible for owner reconciliation.
export function withDecisionLock(directory, operation) {
  try { fs.mkdirSync(directory); }
  catch (error) {
    if (error.code === 'EEXIST') throw new Error(`decision update in progress or interrupted: ${directory}`);
    throw error;
  }
  try { return operation(); }
  finally { fs.rmdirSync(directory); }
}

// Match the exact operation, including its original evidence, again at consumption.
export function verifyApproval(proof, expected, signerPolicyFile) {
  if (typeof proof?.manifest !== 'string' || typeof proof?.signature !== 'string') {
    throw new Error('separate signed owner approval is missing');
  }
  const approved = JSON.parse(proof.manifest);
  if (stableJson(approved) !== stableJson(expected)) throw new Error('signed scope or evidence differs from the requested owner decision');
  const config = process.env.XDG_CONFIG_HOME || path.join(os.homedir(), '.config');
  const policy = fs.readFileSync(signerPolicyFile ?? path.join(config, 'prometheus', 'kbd-scope-allowed-signers'));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-owner-check-'));
  try {
    const policyFile = path.join(dir, 'policy');
    const sigFile = path.join(dir, 'signature');
    fs.writeFileSync(policyFile, policy, { mode: 0o600, flag: 'wx' });
    fs.writeFileSync(sigFile, proof.signature, { mode: 0o600, flag: 'wx' });
    const result = spawnSync('ssh-keygen', ['-Y', 'verify', '-f', policyFile, '-I', expected.approver, '-n', namespace, '-s', sigFile],
      { input: proof.manifest, encoding: 'utf8', timeout: 10_000 });
    if (result.status !== 0) throw new Error('signature was not verified by the enrolled KBD owner policy');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
  return sha256(proof.manifest);
}

export function ownerDecision(action, approver, fields) {
  if (typeof approver !== 'string' || !/^[A-Za-z0-9][A-Za-z0-9@._+-]*$/.test(approver)) throw new Error('a named owner principal is required');
  return { schemaVersion: 1, kind: 'kbd.goal-owner-decision', namespace, action, approver, ...fields };
}



export function legacyRepairDecision({ status, binding, phase, phaseDir, scenarioId, authorizer, ledger = readLedger(phaseDir) }) {
  if (!isSafeId(scenarioId) || !isDigest(binding.scenarioDigests?.[scenarioId]) ||
      !status.projectId || !status.runId || status.activePath?.phaseId !== phase || !isDigest(binding.contractDigest)) {
    throw new Error('B5 requires one bound scenario of the active phase and run');
  }
  const last = ledger.attempts[scenarioId]?.at(-1);
  let evidence;
  if (last) {
    const { attempt, observation } = last;
    if (!attempt || attempt.phase !== phase || attempt.projectId !== status.projectId || attempt.runId !== status.runId ||
        attempt.scenarioId !== scenarioId || attempt.contractDigest !== binding.contractDigest || !isDigest(attempt.attemptId)) {
      throw new Error('latest item attempt does not match this bound scope');
    }
    if (attempt.focusedGrantSha256) throw new Error('focused recovery requires current native repair authority');
    const failed = observation?.entry?.status === 'FAIL' || (attempt.commands ?? []).some(command => command.outcome === 'failed' && command.kind !== 'negativeControl');
    const activeGate = Object.values(status.activeGates ?? {}).some(gate =>
      (attempt.planned ?? []).some(step => step.scope === gate.scope));
    const interrupted = activeGate || attempt.state === 'dispatching' || (attempt.commands ?? []).some(command => command.outcome === 'unknown');
    if (!failed && !interrupted) throw new Error('B5 needs a recorded failure or interrupted dispatch for this item');
    evidence = { attemptId: attempt.attemptId, attemptSha256: sha256(stableJson(attempt)), observationSha256: observation ? sha256(stableJson(observation)) : null };
  } else {
    const raw = fs.readFileSync(path.join(phaseDir, 'boundary-results.json'));
    const classic = JSON.parse(raw);
    const failed = classicItemEntries(classic, binding, scenarioId).some(entry => entry.status === 'FAIL');
    if (classic.phase !== phase || (classic.projectId && classic.projectId !== status.projectId) ||
        classic.runId !== status.runId || classic.contractDigest !== binding.contractDigest || !failed) {
      throw new Error('B5 needs a recorded same-item failure for this contract');
    }
    evidence = { boundaryResultsSha256: sha256(raw) };
  }
  return ownerDecision('authorize-b5', authorizer, { projectId: status.projectId, runId: status.runId, phaseId: phase,
    contractDigest: binding.contractDigest, scenarioId, scenarioDigest: binding.scenarioDigests[scenarioId], evidence });
}

/** Same read-only authority decision for the checker, dispatcher and settle operation. */
export function eligibleRepair(context, scenarioId, readiness = null) {
  const { phase, phaseDir, binding, status } = context;
  try {
    if (!isSafeId(scenarioId) || !isDigest(binding?.contractDigest) || status.activePath?.phaseId !== phase ||
        !Object.hasOwn(binding.scenarioDigests ?? {}, scenarioId)) return { reason: 'B5 requires the exact active phase, contract and item' };
    const ledger = context.ledger ?? readLedger(phaseDir);
    const lastAttempt = ledger.attempts[scenarioId]?.at(-1)?.attempt;
    const classicFile = context.classicFile ?? path.join(phaseDir, 'boundary-results.json');
    const lastAt = lastAttempt?.createdAt ?? fs.statSync(classicFile, { throwIfNoEntry: false })?.mtime.toISOString() ?? '';
    const file = path.join(phaseDir, 'boundary-authorization.json');
    const record = fs.existsSync(file) ? readJson(file) : {};
    const spent = spentAuthorizations(ledger);
    const event = (record.events ?? []).findLast(candidate => candidate.boundary === 'B5' && candidate.item === scenarioId
      && candidate.contractDigest === binding.contractDigest && candidate.authorizedAt > lastAt
      && (status.validationFreeze ? candidate.validationRepair : candidate.ownerApproval)
      && !spent.has(sha256(JSON.stringify(candidate))));
    if (!event) return { reason: `B5 needs an unspent separately signed owner authorization for ${scenarioId} after its failed attempt` };
    if (status.validationFreeze) {
      const proof = frozenRepairApproval({ status, binding, phase, phaseDir, scenarioId, authorizer: event.authorizer, ledger, readiness });
      if (!proof.approval) return { reason: proof.reason };
      if (stableJson(proof.approval) !== stableJson(event.validationRepair)) return { reason: 'B5 event no longer matches the signed repair and failed gate' };
    } else {
      verifyApproval(event.ownerApproval, legacyRepairDecision({ status, binding, phase, phaseDir, scenarioId, authorizer: event.authorizer, ledger }));
    }
    let snapshot = context.snapshot;
    if (!snapshot) {
      const raw = fs.readFileSync(path.join(phaseDir, 'adopted', binding.contractDigest + '.json'));
      if (sha256(raw) !== binding.contractDigest) return { reason: 'invalid bound contract snapshot' };
      snapshot = JSON.parse(raw);
    }
    const budgets = snapshot.budgets ?? {};
    const extensions = budgets.extensions ?? [];
    const revised = extensions.map(extension => extension.resultingCeilings).filter(Boolean).at(-1);
    const ceiling = revised ? revised.repairAttempts : (budgets.repairAttempts ?? 0) + extensions.reduce((total, entry) => total + (entry.repairAttempts ?? 0), 0);
    const used = repairAttemptCount(ledger);
    if (!Number.isSafeInteger(ceiling) || used >= ceiling) return { reason: `repair budget exhausted (${used} of ${ceiling ?? 0})` };
    return { event };
  } catch (error) {
    return { reason: error.message };
  }
}
