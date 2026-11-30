// Offline checker for the archived RC.7 observations. All reads use copied
// inputs in the disposable project. Its process-start log is separate from KBD.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const history = path.resolve('historical');
const phase = 'uar-rc7-groq-model-verification';
const candidate = '506fb5c29b85c046d26bdffdf8a24457927fbc70';
const model = 'openai/gpt-oss-120b';
const shortModel = 'gpt-oss-120b';
const run = '7cca144e-ee3f-4747-b61a-1a80ae4e1fbf';
const conversation = '6f95361a-81f4-4b41-af4d-0ab9635d1d26';
const turn = '349f003b-e526-46aa-92d9-12456fcd6181';
const differentTurn = '63c0bff1-efbb-4566-b8e1-18b8013ca024';
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const fixtureFile = (boundary, name) =>
  `.kbd-orchestrator/phases/${phase}/${boundary}/attempt-001/${name}.json`;

function record(manifest, boundary, name) {
  const relative = fixtureFile(boundary, name);
  const bytes = fs.readFileSync(path.join(history, relative));
  if (manifest.fixtureSha256[relative] !== digest(bytes)) {
    throw new Error(`archived input digest differs: ${relative}`);
  }
  return JSON.parse(bytes);
}

function fromB4(receipt, step) {
  return receipt.candidate === candidate && receipt.phase === phase && receipt.step === step;
}

function verify(manifest) {
  const wire = record(manifest, 'b4', 'wire');
  const settings = record(manifest, 'b4', 'settings');
  const [row] = wire.rows;
  const ok = fromB4(wire, 'wire') && fromB4(settings, 'settings')
    && wire.provider === 'groq' && settings.provider === wire.provider
    && wire.model === model && settings.model === model
    && wire.rows.length === 1 && row?.model === model && row.cap === 65536
    && row.accepted === true && row.probe === true
    && /^[a-f0-9]{64}$/.test(wire.proof?.configuration_digest ?? '')
    && Number.isFinite(Date.parse(wire.proof?.verified_at))
    && /^[a-f0-9]{64}$/.test(settings.configurationDigest ?? '')
    && Number.isFinite(Date.parse(settings.verifiedAt));
  return { ok, provider: wire.provider, wireModel: row?.model, wireCap: row?.cap,
    wireAccepted: row?.accepted, verifiedSettingsModel: settings.model, verifiedAt: settings.verifiedAt };
}

function verifyControl(manifest) {
  const wire = record(manifest, 'b4', 'wire');
  const control = record(manifest, 'b4', 'control-wire');
  const ok = fromB4(wire, 'wire') && fromB4(control, 'control-wire')
    && control.rejectedModel === shortModel && control.status === 404
    && Number.isInteger(wire.peerPid) && wire.peerPid === control.peerPid
    && control.digest === wire.digest;
  return { ok, shortenedModel: control.rejectedModel, httpStatus: control.status,
    samePeer: wire.peerPid === control.peerPid };
}

function chat(manifest) {
  const live = record(manifest, 'b4', 'live');
  const ok = fromB4(live, 'live') && live.completed === true && live.reply === 'Hello'
    && live.runId === run && live.historyRun === run && live.threadId === conversation
    && live.turnId === turn && Array.isArray(live.destinations) && live.destinations.length === 1
    && live.destinations[0] === `groq/${model}` && live.noTools === true;
  return { ok, runId: live.runId, threadId: live.threadId, clientTurnId: live.turnId,
    completed: live.completed, reply: live.reply, route: live.destinations, noTools: live.noTools };
}

function chatControl(manifest, boundary) {
  const saved = chat(manifest);
  const control = record(manifest, boundary, boundary === 'b4' ? 'control-live' : 'control-client-turn');
  // Hold the saved run and thread fixed in both comparisons. A control that
  // only distinguishes run IDs has no evidence of turning away another turn.
  const sameConversation = control.runId === saved.runId && saved.threadId === conversation;
  const matches = expectedTurn => sameConversation && saved.clientTurnId === expectedTurn;
  const providedTurnPair = control.expectedClientTurnId === turn && control.rejectedClientTurnId === differentTurn;
  const positiveMatched = matches(control.expectedClientTurnId);
  const negativeRejected = providedTurnPair && !matches(control.rejectedClientTurnId);
  const ok = saved.ok && providedTurnPair && control.observedClientTurnId === saved.clientTurnId
    && control.positiveMatched === true && control.differentClientTurnRejected === true
    && positiveMatched && negativeRejected;
  return { ok, sourceBoundary: boundary, runId: control.runId, threadId: saved.threadId,
    observedClientTurnId: control.observedClientTurnId ?? null,
    expectedClientTurnId: control.expectedClientTurnId ?? null,
    rejectedClientTurnId: control.rejectedClientTurnId ?? null,
    sameConversation, positiveMatched, negativeRejected,
    reason: ok ? 'observed-distinct-client-turn' : 'client-turn-pair-unproven' };
}

const [operation, boundary, ...extra] = process.argv.slice(2);
try {
  const manifest = JSON.parse(fs.readFileSync(path.join(history, 'fixture-manifest.json')));
  if (manifest.kind !== 'offline-fixture-inspection' || manifest.uarCandidate !== candidate) {
    throw new Error('unexpected archived candidate');
  }
  if (extra.length || (operation === 'chat-control' ? !['b4', 'b5'].includes(boundary) : boundary !== undefined)) {
    throw new Error('invalid checker invocation');
  }
  const operations = { verify, 'verify-control': verifyControl, chat, 'chat-control': chatControl };
  if (!Object.hasOwn(operations, operation)) throw new Error('unknown checker operation');
  fs.appendFileSync('process-starts.jsonl', JSON.stringify({
    operation, boundary: boundary ?? null, pid: process.pid, startedAt: new Date().toISOString(),
  }) + '\n');
  const observed = operations[operation](manifest, boundary);
  console.log(JSON.stringify({ operation, uarCandidate: candidate, ...observed }));
  process.exitCode = observed.ok ? 0 : 1;
} catch (error) {
  console.error(`Offline UAR fixture inspection failed: ${error.message}`);
  process.exitCode = 2;
}
