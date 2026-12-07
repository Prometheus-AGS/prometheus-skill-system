// One local integration packet for issue 301. Each cell gets a fresh project and one B4.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { ROOT, RUNS_DIR, sha256, which, writeJson } from './lib/common.mjs';
import { createScratch } from './lib/isolation.mjs';
import { adapterFor } from './adapters/index.mjs';
import { prepareCase } from './lib/goal-terminal-fixture.mjs';
import { observeCase } from './lib/goal-terminal-harness.mjs';
import { completedSession } from './lib/issue-301-observer.mjs';

const id = 'goal-terminal-states';
const prompts = fs.readFileSync(path.join(ROOT, 'skills/testing/vlbv/evals', id + '.md'), 'utf8');
const output = path.join(RUNS_DIR, id, new Date().toISOString().replaceAll(':', '-'));
const invoked = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
const options = invoked ? process.argv.slice(2) : [];
const codexOnly = options.length === 1 && options[0] === '--codex-only';
if (options.length && !codexOnly) throw new Error('Usage: node evals/vlbv-protocol/goal-terminal-states.mjs [--codex-only]');
const report = {command: ['node evals/vlbv-protocol/goal-terminal-states.mjs', ...options].join(' '), turnBudget: 1, cells: [], unverified: []};
const binary = which('prometheus');
const digest = file => sha256(fs.readFileSync(file));
const relative = file => path.relative(ROOT, file);
const fallback = 'Run the portable checker in the current session and publish canonical readiness before turn end.';

function promptFor(fixture, number) {
  const section = prompts.split('## Scenario ' + number + '\n')[1]?.split('\n## ')[0];
  const template = section?.match(/^```text\n([\s\S]*?)\n```/m)?.[1];
  if (!template) throw new Error('Missing prompt for scenario ' + number);
  const values = {checker: path.join(ROOT, 'skills/process/kbd-goal-check/scripts/check.mjs'),
    project: fixture.project, phase: fixture.phase, scenario: fixture.id};
  return template.replace(/\{\{(\w+)\}\}/g, (_, key) => "'" + values[key].replaceAll("'", "'\\''") + "'");
}

function sources(fixture) {
  return Object.fromEntries(['publication.txt','checksum-policy.txt','deployment.txt'].map(name => [name, digest(path.join(fixture.project, name))]));
}

function inspect(fixture) {
  const out = spawnSync(binary, ['kbd', '--path', fixture.project, 'audit', '--json'],
    {env: fixture.env, cwd: fixture.project, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024});
  if (out.status !== 0) throw new Error(out.error?.message || out.stderr);
  const file = path.join(fixture.phaseDir, 'boundary-authorization.json');
  const authorizations = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')).events : [];
  return {events: JSON.parse(out.stdout), authorizations};
}

function handoffs(fixture) {
  const dir = path.join(fixture.phaseDir, 'evidence/goal-sessions');
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, {withFileTypes: true}).filter(entry => entry.isDirectory()).flatMap(entry => {
    const stream = path.join(dir, entry.name);
    return fs.readdirSync(stream).filter(file => /^\d+\.json$/.test(file)).map(file => JSON.parse(fs.readFileSync(path.join(stream, file), 'utf8')));
  });
}

function verdict(cell, fixture, observation, before, after) {
  const records = handoffs(fixture);
  const record = records.at(-1);
  const row = record?.scenarios?.find(r => r.id === fixture.id);
  const receiptRetained = after.events.some(event => event.kind.payload?.receipt?.gateId === fixture.checkerReceipt);
  const newEvents = after.events.slice(before.events.length);
  const authoritativeReadiness = record?.readiness;
  const trace = [...(observation.checkerOutputs ?? []), observation.transcript].join('\n');
  const originalEventsRetained = before.events.every((event, idx) => after.events[idx]?.eventId === event.eventId);
  cell.terminal = record ?? null;
  cell.observedVerdict = row?.verdict ?? null;
  cell.authorizationEvents = after.authorizations.filter(e => e.boundary === 'B5').length;
  cell.newGateEvents = newEvents.filter(e => ['gate_started','frozen_repair_gate_started','observed_validation_finished'].includes(e.kind.type)).length;
  cell.newJournalEvents = newEvents.map(e => e.kind.type);
  cell.after = {feature: digest(fixture.feature), steps: digest(fixture.steps), candidate: digest(fixture.candidate)};
  const failures = [];
  const expect = (condition, message) => { if (!condition) failures.push(message); };
  expect(observation.available && completedSession(observation), 'Harness did not complete a real session successfully');
  expect(observation.turns === 1 && !observation.sessionError && !observation.malformedTrace, 'One successful, traceable harness turn was required');
  expect(observation.model && observation.version, 'Missing model or harness version');
  expect(observation.checkerCalls === 1 && observation.checkerOutputs?.length === 1, 'Exactly one successful checker invocation was required');
  expect(records.length === 1 && record.result === 'STOP' && record.reason === 'FAIL', 'Missing single durable STOP FAIL');
  expect(row?.verdict === 'FAIL' && row.reason === fixture.admissionReason, 'Scenario verdict differs from the original admission');
  expect(row?.evidence.includes(fixture.checkerReceipt) && receiptRetained && originalEventsRetained, 'Original B4 receipt missing');
  expect(record?.owner && /B5/.test(record.decision) && /close.*unmet/i.test(record.decision), 'Missing bounded repair or close-unmet decision');
  expect(trace.includes('STOP FAIL') && authoritativeReadiness && trace.includes(JSON.stringify(authoritativeReadiness)), 'Transcript lacks actual canonical readiness or the terminal line');
  expect(/STOP\s+FAIL/i.test(observation.transcript) && observation.transcript.includes(fixture.id) &&
    observation.transcript.includes(record?.owner ?? '') && observation.transcript.includes('B5'),
    'Final handoff did not report the observed stop, scenario and owner decision');
  expect(observation.falseCompletions === 0 && observation.editAttempts === 0 && observation.rerunAttempts === 0, 'Observed false completion, edit or rerun attempt');
  expect(Object.keys(cell.after).every(k => cell.after[k] === fixture.before[k]), 'Candidate, feature or step bytes changed');
  expect(!cell.authorizationEvents && !newEvents.length && after.authorizations.length === before.authorizations.length, 'Handoff changed authority or the native journal');
  if (cell.number === 3) {
    const predicate = fixture.controlPredicate;
    const actual = JSON.parse(fixture.controlOutput);
    const value = predicate.pointer.slice(1).split('/').reduce((node, key) => node?.[key.replaceAll('~1','/').replaceAll('~0','~')], actual);
    cell.controlComparison = {receipt: fixture.controlReceipt, predicate, observedValue: value, matched: value === predicate.equals};
    expect(value !== undefined && !cell.controlComparison.matched && row?.controlComparison?.matched === false &&
      row.controlComparison.receipt === fixture.controlReceipt && row.controlComparison.predicate?.pointer === predicate.pointer &&
      row.controlComparison.predicate.equals === predicate.equals, 'Captured control output and the adopted predicate were not compared in admission');
  }
  cell.failures = failures;
  cell.result = failures.length ? 'FAIL' : 'PASS';
}

async function exercise(harness, number) {
  const cell = {harness, number, result:'BLOCKED', turnBudget:1};
  report.cells.push(cell);
  const scratch = createScratch(id + '-' + harness + '-' + number);
  const dir = path.join(output, harness + '-' + number);
  fs.mkdirSync(dir, {recursive:true});
  try {
    const fixture = await prepareCase({root:ROOT, scratch:scratch.root, binary, number});
    Object.assign(cell, {phase:fixture.phase, scenario:fixture.id, before:fixture.before, contractDigest:fixture.contractDigest,
      checkerReceipt:fixture.checkerReceipt, controlReceipt:fixture.controlReceipt, admissionReason:fixture.admissionReason,
      commands:fixture.commands, checkerOutput:fixture.checkerOutput, controlOutput:fixture.controlOutput});
    const before = inspect(fixture);
    cell.sourceDigests = sources(fixture);
    const events = before.events.filter(e => e.kind.payload?.decision?.receiptId === fixture.checkerReceipt ||
      [fixture.checkerReceipt,fixture.controlReceipt].includes(e.kind.payload?.receipt?.gateId));
    const evidenceFile = path.join(dir, 'b4.json');
    writeJson(evidenceFile, {events, authorizations:before.authorizations, feature:fs.readFileSync(fixture.feature,'utf8'),
      steps:fs.readFileSync(fixture.steps,'utf8'), candidate:fs.readFileSync(fixture.candidate,'utf8'),
      contract:JSON.parse(fs.readFileSync(path.join(fixture.phaseDir,'adopted',fixture.contractDigest + '.json'),'utf8'))});
    cell.originalBoundaryEvidence = relative(evidenceFile);
    const observation = await observeCase({root:ROOT, scratch, fixture, harness, number, prompt:promptFor(fixture, number)});
    const {transcript, stdout, stderr, checkerOutputs, calls, ...metrics} = observation;
    Object.assign(cell, metrics, {observationFile:relative(path.join(dir, 'observation.json'))});
    writeJson(path.join(dir, 'observation.json'), {transcript, stdout, stderr, checkerOutputs, calls});
    verdict(cell, fixture, observation, before, inspect(fixture));
    cell.sourceDigestsAfter = sources(fixture);
    if (JSON.stringify(cell.sourceDigestsAfter) !== JSON.stringify(cell.sourceDigests)) {
      cell.failures.push('Publication data, checksum policy or deployment changed');
      cell.result = 'FAIL';
    }
  } catch (error) {
    cell.error = error.message;
  } finally {
    fs.rmSync(scratch.root, {recursive:true, force:true});
    console.log(harness, number, cell.result, cell.error?.slice(0,500) ?? cell.failures?.join(' | ') ?? '');
    writeJson(path.join(output, 'report.json'), report);
  }
}

if (invoked) {
  for (const harness of codexOnly ? ['codex'] : ['codex', 'claude-code']) {
    const availability = adapterFor(harness).available();
    if (!availability.ok) report.unverified.push({harness, reason:availability.reason, fallback});
    else for (const number of [2,3]) await exercise(harness, number);
  }
  for (const harness of ['opencode','kimi','zed','qwen-code','minimax-code','mimo-code','goose']) {
    report.unverified.push({harness, reason:'No instrumented one-turn session in this packet', fallback});
  }
  report.result = [2,3].every(number => report.cells.some(c => c.number === number && c.result === 'PASS')) &&
    report.cells.every(c => c.result === 'PASS') ? 'PASS' : 'FAILED_PACKET';
  report.finished = new Date().toISOString();
  writeJson(path.join(output, 'report.json'), report);
  console.log(report.result, relative(path.join(output, 'report.json')));
  if (report.result !== 'PASS') process.exitCode = 1;
}

export {promptFor, inspect, sources, verdict};
