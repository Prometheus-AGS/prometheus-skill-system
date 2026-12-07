// Read-only session inventory. Phase admission and closure remain separate writers.
import fs from 'node:fs';
import path from 'node:path';
import {
  classicItemEntries, deriveWorklist, gateId, hashFile, isDigest, readJson, readLedger, sha256,
} from './kbd-worklist.mjs';

const oracleMismatches = new Set(['product-oracle-unmet', 'user-outcome-failed', 'control-outcome-failed']);
const failedGates = new Set(['checker-failed', 'control-failed']);

function verdict(reason) {
  if (!reason) return 'PASS';
  if (oracleMismatches.has(reason)) return 'FAIL';
  if (['unattempted', 'never-run', 'not-exercised'].includes(reason) || reason.startsWith('stale-source(')) return 'NOT_EXERCISED';
  return 'BLOCKED';
}

function adoptedSnapshot(binding, phaseDir) {
  if (!isDigest(binding?.contractDigest)) throw new Error('no current bound contract digest');
  const raw = binding.scenarioSnapshot ?? fs.readFileSync(path.join(phaseDir, 'adopted', binding.contractDigest + '.json'));
  if (sha256(raw) !== binding.contractDigest) throw new Error('adopted snapshot digest mismatch');
  return JSON.parse(raw);
}


function classicEvidence(row) {
  return [row.evidence].flat().filter(ref => typeof ref === 'string' && ref.trim());
}

function belongsToAttempt(entry, id, phase, status) {
  const a = entry?.attempt;
  return a?.scenarioId === id && a.phase === phase && a.projectId === status.projectId && a.runId === status.runId;
}

function observationEvidence(entry, root) {
  const observation = entry?.observation;
  if (!observation || observation.attemptId !== entry.attempt?.attemptId || !observation.entry?.attempted || !observation.entry?.observed) return [];
  const dir = path.relative(root, entry.dir);
  const captured = new Map((entry.attempt.commands ?? []).flatMap(c => [c.stdout, c.stderr]).filter(Boolean).map(f => [f.path, f.sha256]));
  const files = observation.evidenceFiles ?? [];
  if (!files.length || files.some(f => !isDigest(f.sha256) || path.basename(f.path) !== f.path
    || captured.get(f.path) !== f.sha256 || hashFile(path.join(entry.dir, f.path)) !== f.sha256)) return [];
  return files.map(f => path.join(dir, f.path) + ' sha256:' + f.sha256);
}

function legacyRows(context, worklist) {
  const { root, ledger, classic, phaseDir } = context;
  const reasons = new Map(worklist.open.map(item => [item.id, item.reason]));
  return Object.keys(context.binding.scenarioDigests).sort().map(id => {
    let reason = reasons.get(id) ?? null;
    const entry = ledger.attempts[id]?.at(-1);
    let evidence = [];
    if (entry) {
      evidence = observationEvidence(entry, root);
      if (reason === 'product-oracle-unmet') {
        const sources = Object.entries(entry.observation.sourceDigests ?? {});
        if (!evidence.length || !sources.length) reason = 'unproven-observation';
        else if (sources.some(([p, digest]) => hashFile(path.join(root, p)) !== digest)) reason = 'stale-source(recorded observation)';
      }
      if (!evidence.length) evidence.push(path.relative(root, path.join(entry.dir, 'attempt.json')));
    } else {
      const rows = classicItemEntries(classic, context.binding, id);
      if (rows.length) {
        evidence = [path.relative(root, path.join(phaseDir, 'boundary-results.json')), ...rows.flatMap(classicEvidence)];
        if (reason === 'product-oracle-unmet' && !rows.some(r => r.status === 'FAIL' && r.attempted && r.observed && classicEvidence(r).length)) {
          reason = 'unproven-observation';
        }
      }
    }
    return { id, verdict: verdict(reason), reason: reason ?? 'accepted', evidence };
  });
}

function journalRows(readiness, binding, status, phase, decisions, policies) {
  if (readiness?.mode !== 'scenario-admission' || readiness.phaseId !== phase
    || readiness.contractDigest !== binding.contractDigest || readiness.revision !== status.revision
    || !Array.isArray(readiness.blockers) || !Array.isArray(readiness.unresolvedIds)
    || !readiness.acceptedReceipts) throw new Error('readiness does not identify this inventory and revision');
  const blockers = new Map(readiness.blockers.map(b => [b.scenarioId, b]));
  const unresolved = new Set(readiness.unresolvedIds);
  return Object.keys(binding.scenarioDigests).sort().map(id => {
    const blocker = blockers.get(id);
    const accepted = readiness.acceptedReceipts[id];
    if (unresolved.has(id) !== Boolean(blocker) || Boolean(blocker) === isDigest(accepted)) {
      throw new Error('incomplete canonical readiness for ' + id);
    }
    const receipt = accepted ?? blocker.checkerReceipt;
    const decision = decisions.get(receipt);
    const evidence = [receipt, blocker?.repairFailureReceipt, decision?.controlReceipt].filter(isDigest);
    const row = { id, verdict: verdict(blocker?.reasonCode), reason: blocker?.reasonCode ?? 'accepted',
      evidence: [...new Set(evidence)] };
    if (blocker) Object.assign(row, { owner: blocker.owner, nextAction: blocker.nextAction, requiredEvidence: blocker.requiredEvidence });
    // Admission reached its control predicate only on these two outcomes.
    // Other refusals can short-circuit before the comparison.
    if (decision?.controlReceipt && decision.reason === row.reason && ['accepted', 'control-outcome-failed'].includes(row.reason)) {
      row.controlComparison = { receipt: decision.controlReceipt, predicate: policies[id].controlPredicate, matched: row.reason === 'accepted' };
    }
    return row;
  });
}

function checkerForGate(scope, snapshot, status) {
  const [kind, subject, step] = scope.split(':');
  const grants = status.focusedValidationGrants ?? status.focusedGrants;
  const grant = kind === 'focused' ? grants?.[subject]?.manifest : null;
  const id = grant?.scenarioId ?? subject;
  const command = grant?.steps?.[step]?.commandRef ?? step;
  const policy = snapshot.scenarioAdmission?.scenarios[id];
  return policy && command === policy.checker.commandRef && (kind === 'scenario' || grant) ? id : null;
}

// Admission owns the verdict. Select only the field it compared from the
// signed receipt (or signed review judgment), without exposing other output.
function handoffComparisons(scenarios, policies, binding, decisions, captures) {
  const comparisons = new Map();
  for (const row of scenarios) {
    if (!['user-outcome-failed', 'control-outcome-failed'].includes(row.reason)) continue;
    const decision = decisions.get(row.evidence[0]);
    const policy = policies[row.id];
    if (decision?.scenarioId !== row.id || decision.contractDigest !== binding.contractDigest ||
        decision.scenarioDigest !== binding.scenarioDigests[row.id] || decision.reason !== row.reason || !policy) continue;
    const control = row.reason === 'control-outcome-failed';
    const predicate = control ? policy.controlPredicate : policy.predicate;
    const receipt = control ? decision.controlReceipt : decision.receiptId;
    if (!isDigest(receipt) || !predicate?.pointer?.startsWith('/')) continue;
    const comparison = {kind:control ? 'Negative control' : 'User outcome', receipt, predicate};
    comparisons.set(row.id, comparison);
    const event = captures.get(receipt);
    const capture = event?.kind.payload.capture;
    if (event?.signerKeyId !== policy.checker.harnessKeyId ||
        capture?.checkerCommandRef !== (control ? policy.controlCommandRef : policy.checker.commandRef)) continue;
    try {
      const judgment = !control && decision.judgment?.statement;
      let value = judgment ? judgment.observation : JSON.parse(Buffer.from(capture.stdout).toString('utf8'));
      for (const token of predicate.pointer.slice(1).split('/')) {
        const key = token.replaceAll('~1','/').replaceAll('~0','~');
        if (value === null || typeof value !== 'object' || !Object.hasOwn(value,key)) { value = undefined; break; }
        value = value[key];
      }
      if (value !== undefined) comparison.observed = value;
    } catch {
      // The handoff identifies missing capture evidence and preserves the signed verdict.
    }
  }
  return comparisons;
}

function authenticatedBuild(command, attempt, receipts, status, phase) {
  if (command.kind !== 'build' || !Array.isArray(command.argv)) return null;
  const receipt = receipts.get(command.gateId);
  if (!receipt || receipt.scope !== command.scope || receipt.phaseId !== phase || receipt.kind !== 'integration'
    || receipt.outcome !== command.outcome || receipt.exitCode !== command.exitCode || !isDigest(receipt.gateId)) return null;
  const planned = attempt.planned?.find(step => step.scope === command.scope);
  if (planned?.kind !== 'build' || planned.commandId !== command.commandId) return null;
  if (attempt.focusedGrantSha256) {
    const grants = status.focusedValidationGrants ?? status.focusedGrants;
    const grant = grants?.[attempt.focusedGrantSha256];
    const [kind, digest, position] = command.scope.split(':');
    const step = grant?.manifest?.steps?.[position];
    if (kind !== 'focused' || digest !== attempt.focusedGrantSha256 || grant?.manifest?.scenarioId !== attempt.scenarioId
      || step?.commandRef !== planned.commandId || JSON.stringify(step.argv) !== JSON.stringify(command.argv)
      || grant.starts?.[position] !== receipt.gateId) return null;
  } else if (command.scope !== 'scenario:' + attempt.scenarioId + ':' + planned.commandId) return null;
  const id = gateId({ ...status, scope: receipt.scope, sourceRevision: receipt.sourceRevision, argv: command.argv });
  return id === receipt.gateId ? receipt : null;
}

/** Resolve and verify the frozen scenario inventory. audit is the canonical kbd audit --json view. */
export function deriveGoalInventory({ root, phase, phaseDir, status, binding, readiness, audit = [] }) {
  const snapshot = adoptedSnapshot(binding, phaseDir);
  const ledger = readLedger(phaseDir);
  const firstRunFailures = new Map();
  const receipts = new Map(Object.values(status.latestGateReceipts ?? {}).map(r => [r.gateId, r]));
  const decisions = new Map();
  const captures = new Map();
  const firstCheckers = new Map();
  for (const event of audit) {
    if (event.projectId !== status.projectId || event.runId !== status.runId || event.revision > status.revision) continue;
    const { receipt, decision, gate } = event.kind.payload ?? {};
    if (receipt?.phaseId === phase) receipts.set(receipt.gateId, receipt);
    if (receipt?.phaseId === phase && event.kind.type === 'observed_validation_finished' &&
        event.signature && isDigest(event.integrityHash)) captures.set(receipt.gateId, event);
    if (gate?.phaseId === phase && ['gate_started', 'frozen_repair_gate_started'].includes(event.kind.type)) {
      const id = checkerForGate(gate.scope, snapshot, status);
      if (id && !firstCheckers.has(id)) firstCheckers.set(id, gate.id);
    }
    if (event.kind.type !== 'scenario_decision_recorded' || decision?.phaseId !== phase) continue;
    decisions.set(decision.receiptId, decision);
    // One semantic failure per original checker. Receipt re-admission and
    // later successful repair cannot erase this historical measurement.
    const first = firstCheckers.get(decision.scenarioId);
    if (first === decision.receiptId && (oracleMismatches.has(decision.reason) || failedGates.has(decision.reason))) {
      const id = decision.scenarioId;
      firstRunFailures.set('scenario:' + id, { id: 'scenario:' + id, kind: 'scenario',
        evidence: [decision.receiptId, decision.controlReceipt].filter(isDigest) });
    }
  }

  const classicFile = path.join(phaseDir, 'boundary-results.json');
  const journal = binding.scenarioAdmission != null || snapshot.scenarioAdmission != null;
  const classic = !journal && fs.existsSync(classicFile) ? readJson(classicFile) : null;
  const context = { root, phase, phaseDir, projectRoot: root, binding, status, snapshot, classic, ledger };
  const scenarios = journal ? journalRows(readiness, binding, status, phase, decisions, snapshot.scenarioAdmission.scenarios)
    : legacyRows(context, deriveWorklist(context));
  const builds = new Map();
  for (const row of scenarios) {
    const attempts = ledger.attempts[row.id] ?? [];
    const slot = 'scenario:' + row.id;
    for (const entry of attempts) {
      if (!belongsToAttempt(entry, row.id, phase, status)) continue;
      const a = entry.attempt;
      if (a.boundary === 'B4' && entry === attempts[0] && entry.observation?.entry?.status === 'FAIL') {
        const evidence = observationEvidence(entry, root);
        if (evidence.length) firstRunFailures.set(slot, { id: slot, kind: 'scenario', evidence });
      }
      for (const command of a.commands ?? []) {
        const r = authenticatedBuild(command, a, receipts, status, phase);
        if (!r) continue;
        if (r.outcome === 'failed' && a.boundary === 'B4') {
          const key = 'build:' + r.gateId;
          firstRunFailures.set(key, { id: key, kind: 'build', evidence: [r.gateId] });
        }
        if (a.contractDigest !== binding.contractDigest || !['passed', 'failed'].includes(r.outcome)) continue;
        const adopted = snapshot.boundaryPacket.commands.find(c => c.id === command.commandId && c.kind === 'build');
        if (!adopted || (adopted.scenarioIds?.length && !adopted.scenarioIds.includes(row.id))) continue;
        if (!a.focusedGrantSha256 && (JSON.stringify(adopted.argv) !== JSON.stringify(command.argv)
          || r.scope !== 'scenario:' + row.id + ':' + adopted.id)) continue;
        const old = builds.get(adopted.id);
        if (!old || r.sourceRevision > old.receipt.sourceRevision) builds.set(adopted.id, { receipt: r, adopted });
      }
    }
    if (journal && firstCheckers.has(row.id)) {
      const r = receipts.get(firstCheckers.get(row.id));
      if (r?.outcome === 'failed') firstRunFailures.set(slot, { id: slot, kind: 'scenario', evidence: [r.gateId] });
    }
    if (!journal && (classic?.boundary ?? classic?.attempt?.boundary) !== 'B5' && !attempts.some(e => e.attempt?.boundary === 'B4')
      && classic?.runId === status.runId && classic.phase === phase && (!classic.projectId || classic.projectId === status.projectId)) {
      const failed = classicItemEntries(classic, binding, row.id).filter(r => r.status === 'FAIL' && r.attempted && r.observed && classicEvidence(r).length);
      if (failed.length) firstRunFailures.set(slot, { id: slot, kind: 'scenario', evidence: failed.flatMap(classicEvidence) });
    }
  }

  for (const { receipt, adopted } of builds.values()) {
    if (receipt.outcome !== 'failed') continue;
    for (const row of scenarios) {
      if (row.verdict === 'PASS' || row.verdict === 'FAIL' || (adopted.scenarioIds?.length && !adopted.scenarioIds.includes(row.id))) continue;
      row.verdict = 'BLOCKED';
      row.reason = 'build-failed';
      row.evidence = [...new Set([...row.evidence, receipt.gateId])];
    }
  }
  const comparisons = journal ? handoffComparisons(scenarios, snapshot.scenarioAdmission.scenarios, binding, decisions, captures) : new Map();
  return { scenarios, comparisons, firstRunFailures: [...firstRunFailures.values()], firstRunFailureCount: firstRunFailures.size,
    firstRunFailureCeiling: snapshot.budgets?.firstRunFailures ?? null };
}
