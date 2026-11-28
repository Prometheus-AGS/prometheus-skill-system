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

function nextAction(reason, phase, id, boundary) {
  const run = `kbd-item-run.mjs run --phase ${phase} --item ${id}`;
  const authorize = `record the owner's B5 authorization (kbd-boundary-authorize.mjs --boundary B5 --item ${id})`;
  if (reason === 'awaiting-observation') {
    return `read the attempt output, then: kbd-item-run.mjs record --phase ${phase} --item ${id} --entry <file>`;
  }
  if (reason.startsWith('unsettled')) {
    return `reconcile the lost run's effects, ${authorize}, then: kbd-item-run.mjs settle --phase ${phase} --item ${id}`;
  }
  if (reason.startsWith('receipts-unavailable')) return 'update the prometheus binary, then rerun the finish entry';
  if (boundary === 'B4') return `with the B4 authorization recorded: ${run}`;
  return `complete the agreed repair, ${authorize}, then: ${run}`;
}

/** Why one ledger attempt does not clear its scenario; null when it clears. */
function attemptBlocker({ entry, scenarioId, snapshot, status, binding, projectRoot, phase }) {
  const { attempt, observation, settled, dir } = entry;
  if (!attempt) return 'unsettled(attempt record unreadable)';
  let selected;
  try {
    selected = selectCommands(snapshot, scenarioId);
  } catch (error) {
    return `identity-mismatch(${error.message})`;
  }
  const scopes = [...selected.prerequisites, ...selected.scenario, ...(selected.control ? [selected.control] : [])].map(c => c.scope);
  const active = activeGatesFor(status, scopes);
  if (active.length) return `unsettled(${active[0].id})`;
  if (attempt.state !== 'dispatched') {
    return settled ? `gate-blocked(abandoned: ${settled.reason})` : `unsettled(attempt ${attempt.attemptId})`;
  }
  if (attempt.phase !== phase) return 'identity-mismatch(phase)';
  if (attempt.projectId !== status.projectId) return 'identity-mismatch(projectId)';
  if (attempt.runId !== status.runId) return 'identity-mismatch(runId)';
  const boundDigest = binding.scenarioDigests?.[scenarioId];
  const carried = attempt.contractDigest !== binding.contractDigest;
  if (attempt.scenarioDigest !== boundDigest || (carried && (binding.amendedScenarios ?? []).includes(scenarioId))) {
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
  const required = [...selected.scenario, ...(selected.control ? [selected.control] : [])];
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
    if (hashFile(path.join(projectRoot, source)) !== digest) return `stale-source(${source})`;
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

const classicEntries = (classic, scenarioId) => (classic?.scenarios ?? [])
  .filter(entry => entry.id === scenarioId || String(entry.id).startsWith(`${scenarioId}-`));

function classicBlocker(entries) {
  if (entries.some(entry => entry.status === 'FAIL')) return 'product-oracle-unmet';
  const empty = value => value === undefined || value === null || value.length === 0;
  if (entries.some(entry => empty(entry.attempted) || empty(entry.observed) || empty(entry.evidence))) return 'not-exercised';
  if (entries.some(entry => entry.status === 'NOT_EXERCISED')) return 'not-exercised';
  if (entries.some(entry => entry.status !== 'PASS')) return 'blocked-observation';
  return null;
}

/**
 * Derive the open and cleared items of a phase.
 * @param {{snapshot: object, status: object, binding: object, phase: string, phaseDir: string,
 *   projectRoot: string, ledger?: object, classic?: object|null}} input
 */
export function deriveWorklist({ snapshot, status, binding, phase, phaseDir, projectRoot, ledger = readLedger(phaseDir), classic = null }) {
  const open = [];
  const cleared = [];
  const classicFile = classic ? classicFileBlocker({ classic, status, binding, projectRoot, phase }) : null;
  for (const scenarioId of Object.keys(binding.scenarioDigests ?? {}).sort()) {
    const attempts = ledger.attempts[scenarioId] ?? [];
    const entries = classicEntries(classic, scenarioId);
    const boundary = attempts.length || entries.length ? 'B5' : 'B4';
    let reason;
    let source = null;
    if (attempts.length) {
      const entry = attempts.at(-1);
      reason = attemptBlocker({ entry, scenarioId, snapshot, status, binding, projectRoot, phase });
      source = { kind: 'ledger', attemptId: entry.attempt?.attemptId ?? entry.name, entry };
    } else if (entries.length) {
      reason = classicFile ?? classicBlocker(entries);
      source = { kind: 'classic', entries };
    } else {
      reason = 'never-run';
    }
    if (reason) open.push({ id: scenarioId, reason, boundary, nextAction: nextAction(reason, phase, scenarioId, boundary) });
    else cleared.push({ id: scenarioId, ...source });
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
