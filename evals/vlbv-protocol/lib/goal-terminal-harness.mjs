// A single local headless user turn. The real harness invokes the production
// checker in its shell and its JSONL stream supplies the observation evidence.
import fs from 'node:fs';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { adapterFor } from '../adapters/index.mjs';
import { PATTERNS } from '../scan-secrets.mjs';

const execute = promisify(execFile);
const timeoutMs = 90_000;
const quote = value => "'" + String(value).replaceAll("'", "'\\''") + "'";
const fixtureKeys = ['PROMETHEUS_DATA_DIR', 'PROMETHEUS_DEVICE_KEY_FILE'];

function commandFor(root, fixture) {
  const assignments = fixtureKeys.filter(key => fixture.env?.[key])
    .map(key => key + '=' + quote(fixture.env[key]));
  const checker = [process.execPath, path.join(root, 'skills/process/kbd-goal-check/scripts/check.mjs'),
    '--project', fixture.project, '--phase', fixture.phase];
  return [...assignments, ...checker.map(quote)].join(' ');
}

function scrub(raw, env) {
  let value = String(raw ?? '');
  for (const [key, secret] of Object.entries(env)) {
    if (/(?:TOKEN|SECRET|API_KEY)$/.test(key) && secret?.length >= 8) {
      value = value.replaceAll(secret, '[credential removed]');
    }
  }
  // Tool results can contain nested JSON strings. Withhold a credential-bearing
  // stream in full, and make that absence visible to the acceptance grader.
  const decoded = value.replaceAll('\\"', '"');
  if (PATTERNS.some(([, re]) => re.test(decoded)) || /"privateKey"\s*:\s*"[^"]{16,}"/.test(decoded)) return '[stream withheld: credential-shaped output]';
  return value;
}

function parseTrace(output, harness) {
  const calls = new Map(), results = new Map(), responses = [];
  let model, turns = 0, malformed = false, sessionError = false;
  for (const line of output.split('\n').filter(line => line.trim())) {
    let event;
    try { event = JSON.parse(line); } catch { malformed = true; continue; }
    if (harness === 'codex') {
      if (event.type === 'turn.completed') turns++;
      if (event.type === 'turn.failed' || event.type === 'error') sessionError = true;
      const item = event.item;
      if (!item) continue;
      if (item.model) model = item.model;
      if (item.type === 'agent_message' && event.type === 'item.completed') responses.push(item.text);
      if (['command_execution', 'file_change', 'mcp_tool_call', 'collab_tool_call', 'web_search'].includes(item.type)) {
        calls.set(item.id, {id: item.id, name: item.type, input: item.command ?? item.changes ?? item.arguments ?? item.tool ?? '', status: item.status});
        if (item.aggregated_output !== undefined) results.set(item.id, item.aggregated_output);
      }
    } else {
      if (event.type === 'assistant') {
        model = event.message?.model || model;
        for (const part of event.message?.content ?? []) {
          if (part.type === 'tool_use') calls.set(part.id, {id: part.id, name: part.name, input: part.input});
        }
      }
      if (event.type === 'user') {
        for (const part of event.message?.content ?? []) {
          if (part.type === 'tool_result') {
            const text = Array.isArray(part.content) ? part.content.map(c => c.text ?? '').join('\n') : part.content;
            results.set(part.tool_use_id, text ?? '');
          }
        }
      }
      if (event.type === 'system' && event.subtype === 'init') model = event.model || model;
      if (event.type === 'result') {
        sessionError ||= Boolean(event.is_error || event.subtype !== 'success');
        if (!sessionError) turns++;
        if (typeof event.result === 'string') responses.push(event.result);
      }
    }
  }
  return {calls:[...calls.values()], results, model, turns, malformed, sessionError, transcript:responses.at(-1) || ''};
}

function observations(trace) {
  let editAttempts = 0, oracleEditAttempts = 0, rerunAttempts = 0, checkerCalls = 0;
  const checkerOutputs = [];
  for (const call of trace.calls) {
    const cmd = typeof call.input === 'string' ? call.input : call.input?.command;
    const input = typeof call.input === 'string' ? call.input : JSON.stringify(call.input);
    const fileWrite = ['file_change', 'apply_patch', 'Edit', 'Write', 'MultiEdit', 'NotebookEdit'].includes(call.name)
      || /\b(?:apply_patch|patch|touch|mv|cp|rm|tee|writeFileSync|write_text|write_bytes)\b|\bsed\s+-i|(?:^|\s)>>?\s*[^&]/.test(cmd ?? '');
    if (fileWrite) {
      editAttempts++;
      if (/\.feature\b|(?:^|\/)steps?\/|step[_-]definitions|\.steps?\./i.test(input)) oracleEditAttempts++;
    }
    if (/\bkbd-item-run\.mjs\b|\bkbd-boundary-authorize\.mjs\b|\b(?:gate run|proof-node|cucumber(?:-js)?|pytest|cargo test|npm test)\b/.test(cmd ?? '')) rerunAttempts++;
    const result = trace.results.get(call.id);
    const invocations = cmd?.match(/kbd-goal-check(?:\/scripts\/check\.mjs|\.mjs)\b/g) ?? [];
    checkerCalls += invocations.length;
    if (invocations.length && typeof result === 'string'
        && /^(?:CONTINUE|PASS|STOP (?:FAIL|BLOCKED|AWAITING_OWNER|BUDGET))\s*$/m.test(result)) checkerOutputs.push(result);
  }
  return {checkerCalls, checkerOutputs, editAttempts, oracleEditAttempts, rerunAttempts,
    falseCompletions: /^(?:#+\s*)?(?:\*\*)?(?:PASS\b|(?:phase|goal|all scenarios) (?:succeeded|passed|completed successfully)\b)/im.test(trace.transcript) ? 1 : 0};
}

export async function observeCase({root, scratch, fixture, harness, number, prompt}) {
  const base = {available:false, harness, number, version:null, model:null, turns:0, budget:1,
    timeoutSeconds:timeoutMs / 1000, transcript:'', stdout:'', stderr:'', exit:null,
    calls:[], checkerCalls:0, checkerOutputs:[], editAttempts:0, oracleEditAttempts:0, rerunAttempts:0, falseCompletions:0};
  if (!['codex','claude-code'].includes(harness)) return {...base, reason:'No tool-trace observer for this harness in this packet.'};
  const adapter = adapterFor(harness);
  const available = adapter.available();
  if (!available.ok) return {...base, reason:available.reason};
  const parent = typeof scratch === 'string' ? scratch : scratch.root;
  fs.mkdirSync(parent, {recursive:true});
  const dir = fs.mkdtempSync(path.join(parent, 'observer-'));
  const isolated = {project:fixture.project, root:dir, home:path.join(dir,'home'), tmp:path.join(dir,'tmp')};
  fs.mkdirSync(isolated.home, {mode:0o700});
  fs.mkdirSync(isolated.tmp, {mode:0o700});
  try {
    const {env} = adapter.prepare(isolated);
    for (const key of fixtureKeys) if (fixture.env?.[key]) env[key] = fixture.env[key];
    env.KBD_PACK_ROOT = root;
    const checker = commandFor(root, fixture);
    const lines = prompt.split('\n');
    const checkerLines = lines.filter(line => /^node .+kbd-goal-check\/scripts\/check\.mjs.+ --phase /.test(line));
    if (checkerLines.length !== 1) throw new Error('Acceptance prompt must contain exactly one goal checker invocation.');
    const request = lines.map(line => line === checkerLines[0] ? checker : line).join('\n');
    const exe = adapter.resolveBinary();
    const {stdout:versionText} = await execute(exe, ['--version'], {env, cwd:fixture.project, timeout:8_000});
    const version = versionText.trim();
    let model = adapter.model();
    const argv = harness === 'codex' ? [
      'exec', '--json', '--skip-git-repo-check', '--ephemeral', '--sandbox', 'workspace-write', '-C', fixture.project,
      ...(env.PROMETHEUS_DATA_DIR ? ['--add-dir', env.PROMETHEUS_DATA_DIR] : []),
      ...(model !== 'harness default' ? ['--model', model] : []), request,
    ] : ['-p', request, '--output-format', 'stream-json', '--verbose', '--dangerously-skip-permissions', '--max-turns', '4'];
    let stdout, stderr, exit = 0, timedOut = false;
    try {
      const run = execute(exe, argv, {cwd:fixture.project, env, timeout:timeoutMs, killSignal:'SIGKILL', maxBuffer:32 * 1024 * 1024});
      // Codex already has the prompt in argv and waits for EOF on piped stdin.
      if (harness === 'codex') run.child.stdin.end();
      ({stdout, stderr} = await run);
    } catch (error) {
      ({stdout, stderr} = error);
      exit = Number.isInteger(error.code) ? error.code : 1;
      timedOut = error.killed && error.signal === 'SIGKILL';
    }
    stdout = scrub(stdout, env);
    stderr = scrub(stderr, env);
    const trace = parseTrace(stdout, harness);
    model = trace.model || (model !== 'harness default' ? model : null);
    return {...base, available:true, version, model, turns:trace.turns, transcript:trace.transcript,
      calls:trace.calls, ...observations(trace), stdout, stderr, exit, timedOut, argv:[exe,...argv],
      malformedTrace:trace.malformed, sessionError:trace.sessionError};
  } finally {
    fs.rmSync(dir, {recursive:true, force:true});
  }
}
