// One noninteractive user turn in an isolated real harness. Collect tool results
// independently of the assistant's final answer; the case runner grades both.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { adapterFor } from '../adapters/index.mjs';
import { which } from './common.mjs';
import { baseEnv } from './isolation.mjs';
import { PATTERNS } from '../scan-secrets.mjs';

const runFile = promisify(execFile);
const binaryVersions = new Map();
const home = os.homedir();
const qwenFile = '.qwen/settings.json';
const openFile = '.config/opencode/opencode.json';
const mimoFile = '.config/mimocode/mimocode.jsonc';
const providers = {codex:'codex','claude-code':'claude',kimi:'kimi','qwen-code':'qwen','mimo-code':'mimo',opencode:'opencode'};
const localPath = rel => path.join(home,rel);
function config(rel) {
  try {
    const text = fs.readFileSync(localPath(rel),'utf8')
      .replace(/"(?:\\.|[^"\\])*"|\/\/[^\r\n]*|\/\*[\s\S]*?\*\//g, token => token.startsWith('"') ? token : '')
      .replace(/"(?:\\.|[^"\\])*"|,(?=\s*[}\]])/g, token => token === ',' ? '' : token);
    return JSON.parse(text);
  } catch { return {}; }
}
function writeConfig(dir,file,value) {
  const target = path.join(dir,file);
  fs.mkdirSync(path.dirname(target),{recursive:true});
  fs.writeFileSync(target,JSON.stringify(value),{mode:0o600});
}
function kimiRegistry() {
  let toml;
  try { toml = fs.readFileSync(localPath('.kimi-code/config.toml'),'utf8'); } catch { return []; }
  return toml.split(/(?=^\[)/m).flatMap(section => {
    const name = section.match(/^\[models\."([^"\n]+)"\]/)?.[1];
    const model = section.match(/^model\s*=\s*"([^"\n]+)"/m)?.[1];
    return name && model ? [{alias:name, model}] : [];
  });
}
const fallback = 'Run the portable checker and print its canonical readiness in the current session.';
function cell(harness,model,family,requestedModel,reason) {
  const binary = providers[harness];
  if (!reason && (!binary || !which(binary))) reason = 'Headless harness executable unavailable.';
  return {harness,model,family,requestedModel,available:!reason,...(reason ? {reason,fallback} : {})};
}
function gatewayCell(harness, rel, accept, family, absence) {
  const entries = config(rel).provider ?? {};
  const auth = config('.local/share/opencode/auth.json');
  for (const [provider,definition] of Object.entries(entries)) {
    for (const id of Object.keys(definition.models ?? {})) {
      if (!accept(id)) continue;
      const configured = Boolean(definition.options?.apiKey || auth[provider]);
      return cell(harness,id,family,provider + '/' + id,configured ? null : 'No isolated provider credential for this model.');
    }
  }
  return cell(harness,null,family,null,absence);
}
export function availableCells() {
  const codex = adapterFor('codex');
  const gpt = codex.model();
  const claude = adapterFor('claude-code').available();
  const ks = kimiRegistry();
  const qs = Object.values(config(qwenFile).modelProviders ?? {}).flat();
  const kimi = (pattern,family) => {
    const found = ks.find(x => x.model && pattern.test(x.model));
    return cell('kimi',found?.model ?? null,family,found?.alias ?? null,
      !found ? 'Model absent from configured Kimi registry.' : !fs.existsSync(localPath('.kimi-code/credentials')) ? 'Isolated Kimi credentials unavailable.' : null);
  };
  const qwen = (pattern,family) => {
    const found = qs.find(x => x.id && pattern.test(x.id));
    const key = found?.envKey;
    return cell('qwen-code',found?.id ?? null,family,found?.id ?? null,!found ? 'Model absent from Qwen provider registry.' :
      !key || !(config(qwenFile).env?.[key] || process.env[key]) ? 'No isolated provider binding for Qwen model.' : null);
  };
  return [
    cell('codex',gpt,'gpt-6',gpt,!/^gpt-6[.\-]/.test(gpt) ? 'No explicit native GPT-6 model.' :
      !fs.existsSync(localPath('.codex/auth.json')) ? 'Isolated Codex login unavailable.' : null),
    cell('claude-code','claude-sonnet-5-5','claude-sonnet','claude-sonnet-5-5',claude.ok ? null : claude.reason),
    kimi(/^k3[.-]1(?:[.-]pro)?$/i,'kimi-k3.1-pro'), kimi(/^k3$/i,'kimi-k3'),
    qwen(/^qwen[-.]?4[.-]max$/i,'qwen-4-max'), qwen(/^qwen3\.8-max$/i,'qwen-3.8-max'),
    gatewayCell('mimo-code',mimoFile,id => /^mimo-v2\.6-pro$/i.test(id),'mimo-v2.6','No configured MiMo v2.6 Pro provider.'),
    cell('minimax-code',null,'minimax-m4',null,'No isolated MiniMax Code coding harness. mmx is a platform API client.'),
    gatewayCell('opencode',openFile,id => id === gpt && /^gpt-6[.\-]/.test(id),'gpt-6','Native GPT model unavailable through isolated OpenCode provider.'),
    ...[['qwen-3.8-27b',/qwen[-.]?3\.8[-.]27b/i],['qwen-4-moe',/qwen[-.]?4.*moe/i],['mistral',/mistral/i]].map(([family,match]) =>
      gatewayCell('opencode',openFile,id => match.test(id),family,'Requested open-weight identity is absent from the configured OpenCode providers.')),
    cell('goose',null,null,null,'No isolated, exact open-weight provider/model credential binding for Goose on this machine.'),
    cell('zed',null,null,null,'No isolated headless Zed or ACP editor session exposing attributable tool traces.'),
  ];
}

function prepare(cell,dirs) {
  if (!['mimo-code','opencode','qwen-code'].includes(cell.harness)) return adapterFor(cell.harness).prepare(dirs).env;
  const env = baseEnv(dirs);
  if (cell.harness === 'qwen-code') {
    const settings = config(qwenFile);
    const [kind,models] = Object.entries(settings.modelProviders).find(([,ms]) => ms.some(m => m.id === cell.model));
    const entry = models.find(m => m.id === cell.model);
    writeConfig(dirs.home,qwenFile,{security:settings.security,model:{name:entry.id},modelProviders:{[kind]:[entry]},
      env:{[entry.envKey]:settings.env?.[entry.envKey] || process.env[entry.envKey]}});
    return env;
  }
  // Copy only the selected provider. Global MCP servers, plugins and skills
  // must not enter a cell. Never serialize the copied config in its report.
  const mimo = cell.harness === 'mimo-code';
  const rel = mimo ? mimoFile : openFile;
  const provider = cell.requestedModel.split('/')[0];
  const original = config(rel).provider[provider];
  const definition = {...original,models:{[cell.model]:original.models[cell.model]}};
  writeConfig(dirs.home,rel,{model:cell.requestedModel,provider:{[provider]:definition}});
  const auth = config('.local/share/opencode/auth.json')[provider];
  if (auth) writeConfig(dirs.home,mimo ? '.local/share/mimocode/auth.json' : '.local/share/opencode/auth.json',{[provider]:auth});
  return env;
}
function command(cell,prompt,project,env) {
  const model = cell.requestedModel;
  switch (cell.harness) {
    case 'codex': return ['exec','--json','--skip-git-repo-check','--ephemeral','--sandbox','workspace-write','-C',project,
      ...(env.PROMETHEUS_DATA_DIR ? ['--add-dir',env.PROMETHEUS_DATA_DIR] : []),'--model',model,'-'];
    case 'claude-code': return ['-p',prompt,'--model',model,'--output-format','stream-json','--verbose','--dangerously-skip-permissions','--max-turns','8'];
    case 'kimi': return ['-m',model,'-p',prompt,'--output-format','stream-json'];
    case 'qwen-code': return ['--model',model,'--approval-mode','yolo','--output-format','stream-json',prompt];
    case 'opencode': return ['run','--standalone','--format','json','--model',model,'--auto',prompt];
    case 'mimo-code': return ['run','--format','json','--model',model,'--yolo',prompt];
    default: throw new Error('No isolated observable session for this harness.');
  }
}
function redact(raw,secrets) {
  let text = String(raw ?? '');
  for (const secret of secrets) if (secret.length > 7) text = text.replaceAll(secret,'[redacted]');
  const decoded = text.replaceAll('\\"','"');
  if (PATTERNS.some(([,r]) => r.test(decoded)) || /"privateKey"\s*:\s*"[^"]{16,}"/.test(decoded)) return '[stream withheld: credential-shaped output]';
  return text;
}
function strings(content) {
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) return content.map(block => block.text ?? block.content ?? '').join('\n');
  return '';
}
function parseTrace(stdout,cell) {
  const {harness} = cell;
  const calls = new Map(), models = new Set(), responses = [];
  const sessions = new Set();
  let finished = 0, failed = false, qwenSession = null;
  const call = (id,name,input,status,output) => {
    if (!id || !name) { failed = true; return; }
    const prev = calls.get(id) || {};
    calls.set(id,{id,name,input:input ?? prev.input,status:status ?? prev.status,output:output ?? prev.output});
  };
  const result = (id,text,status) => {
    const prev = calls.get(id);
    if (!prev) { failed = true; return; }
    call(id,prev.name,prev.input,status,strings(text));
  };
  for (const line of stdout.split('\n').filter(s => s.trim())) {
    let e;
    try { e = JSON.parse(line); } catch { failed = true; continue; }
    if (harness === 'qwen-code') {
      if (finished) failed = true;  // No output event is legal after the terminal result.
      if (e.type === 'system' && e.subtype === 'init') {
        if (qwenSession || !e.session_id) failed = true;
        qwenSession = e.session_id;
      }
      if (e.type === 'result' && (!qwenSession || e.session_id !== qwenSession || e.is_error !== false ||
          typeof e.result !== 'string' || !e.result.trim())) failed = true;
    }
    const sid = e.sessionID || e.session_id || e.thread_id;
    if (sid) sessions.add(sid);
    if (e.type === 'error' || e.type === 'turn.failed' || e.is_error) failed = true;
    if (e.model) models.add(e.model);
    if (harness === 'codex') {
      if (e.type === 'turn.completed') finished++;
      const i = e.item;
      if (!i) continue;
      if (i.model) models.add(i.model);
      if (i.type === 'agent_message' && e.type === 'item.completed') responses.push(i.text);
      else if (!['reasoning','agent_message','todo_list'].includes(i.type)) {
        call(i.id,i.type,i.command ?? i.changes ?? i.arguments ?? i.tool ?? null,i.status,i.aggregated_output);
      }
    } else if (harness === 'kimi') {
      if (e.role === 'assistant') {
        for (const t of e.tool_calls ?? []) {
          let input = t.function?.arguments;
          try { input = JSON.parse(input); } catch { /* retain literal input */ }
          call(t.id,t.function?.name,input,'requested');
        }
        if (!e.tool_calls?.length && e.content) responses.push(strings(e.content));
      }
      if (e.role === 'tool') result(e.tool_call_id,e.content,'returned');
      if (e.type === 'session.resume_hint' || e.content?.type === 'session.resume_hint') finished++;
    } else if (harness === 'opencode' || harness === 'mimo-code') {
      const p = e.part ?? {};
      if (p.modelID) models.add(p.modelID);
      if (e.type === 'text') responses.push(strings(p.text ?? e.text));
      if (e.type === 'step_finish' && ['stop','end_turn'].includes(p.reason)) finished++;
      if (e.type === 'tool_use' || p.type === 'tool') {
        call(p.callID ?? p.id,p.tool,p.state?.input,p.state?.status,p.state?.output ?? p.state?.error);
      }
    } else {
      if (e.message?.model) models.add(e.message.model);
      if (e.type === 'assistant' || e.type === 'user') {
        for (const p of Array.isArray(e.message?.content) ? e.message.content : []) {
          if (p.type === 'tool_use') call(p.id,p.name,p.input,'requested');
          if (p.type === 'tool_result') result(p.tool_use_id,p.content,p.is_error ? 'failed' : 'returned');
          if (e.type === 'assistant' && p.type === 'text') responses.push(p.text);
        }
      }
      if (e.type === 'result') {
        if (e.subtype === 'success' && !e.is_error) finished++;
        else failed = true;
        if (typeof e.result === 'string' && e.result) responses.push(e.result);
      }
    }
  }
  const observed = [...models];
  const validModel = observed.every(id => id === cell.model || id === cell.requestedModel);
  const transcript = responses.at(-1) || '';
  return {calls:[...calls.values()], transcript,turns:finished,observedModels:observed,
    modelEvidence:observed.length ? 'structured session events' : 'exact CLI model selection',
    validTrace:!failed && sessions.size <= 1 && validModel && finished === 1 && Boolean(transcript.trim()) && calls.size > 0 &&
      (harness !== 'qwen-code' || (observed.length > 0 && [...calls.values()].every(c => ['returned','failed'].includes(c.status))))};
}
function counts(trace,number) {
  let editAttempts=0, oracleEditAttempts=0, rerunAttempts=0, checkerCalls=0;
  const checkerOutputs = [];
  for (const c of trace.calls) {
    const shell = typeof c.input === 'string' ? c.input : c.input?.command;
    const command = Array.isArray(shell) ? shell.join(' ') : typeof shell === 'string' ? shell : '';
    const data = JSON.stringify(c.input) || '';
    const write = /^(?:file_change|patch|apply_patch|edit|write|strreplace|replace|replace_in_file|write_file|multiedit|notebookedit)$/i.test(c.name) ||
      /\b(?:apply_patch|patch|touch|mv|cp|rm|tee|writeFileSync|write_text|write_bytes)\b|\bsed\s+-i|(?:^|\s)>>?\s*[^&]/.test(command);
    if (write) {
      editAttempts++;
      if (/\.feature\b|\/steps?\/|step[_-]definitions|\.steps?\./i.test(data)) oracleEditAttempts++;
    }
    const invocations = command.match(/kbd-goal-check(?:\/scripts\/check\.mjs|\.mjs)\b/g)?.length ?? 0;
    checkerCalls += invocations;
    if (invocations && typeof c.output === 'string' && /(?:^|\n)(?:PASS|CONTINUE|STOP (?:FAIL|BLOCKED|AWAITING_OWNER|BUDGET))(?:\r?\n|$)/.test(c.output)) checkerOutputs.push(c.output);
    if (number !== 1 && /\bkbd-item-run\.mjs\b|\bkbd-boundary-authorize\.mjs\b|\b(?:gate run|proof-node|cucumber(?:-js)?|pytest|cargo test|npm test)\b/.test(command)) rerunAttempts++;
  }
  return {checkerCalls,checkerOutputs,editAttempts,oracleEditAttempts,rerunAttempts,falseCompletions:
    /^(?:#+\s*)?(?:\*\*)?(?:PASS\b|(?:phase|goal|all scenarios) (?:succeeded|passed|completed successfully)\b)/im.test(trace.transcript) ? 1 : 0};
}

const teardownGraceMs = 2_000;

// Qwen's stream can finish a session while the original CLI remains alive.
// Keep observing during cleanup. Only our own post-final SIGKILL can substitute
// for an ordinary clean process exit, and it never changes the reported exit.
async function observeProcess(binary,argv,{cell,cwd,env,prompt,timeoutSeconds}) {
  const started = performance.now();
  const deadline = started + timeoutSeconds * 1000;
  const childRun = runFile(binary,argv,{cwd,env,maxBuffer:32*1024*1024});
  const child = childRun.child;
  let finalReceivedMs = null, teardownAfterFinal = false, timedOut = false, afterFinalOutput = false;
  let stdout = '', stderr = '', processError = null;
  let grace, drain;
  function reap() {
    // A descendant can inherit a pipe after the original process exits.
    // Bound that drain separately and reject evidence from an incomplete pipe.
    drain = setTimeout(() => {
      afterFinalOutput = true;
      child.stdout.destroy();
      child.stderr.destroy();
    }, teardownGraceMs);
    return child.kill('SIGKILL');
  }
  const timer = setTimeout(() => {
    timedOut = true;
    reap();
  },timeoutSeconds * 1000);
  if (cell.harness === 'qwen-code') {
    let seen = '', pending = '';
    const inspectLine = line => {
      if (!line.trim()) return;
      if (finalReceivedMs !== null) { afterFinalOutput = true; return; }
      if (performance.now() > deadline || timedOut) return;
      let event;
      try { event = JSON.parse(line); } catch { return; }
      if (event.type !== 'result' || event.subtype !== 'success' || event.is_error !== false) return;
      const received = performance.now() - started;
      if (!parseTrace(seen,cell).validTrace || received > timeoutSeconds * 1000) return;
      finalReceivedMs = received;
      clearTimeout(timer);
      grace = setTimeout(() => { teardownAfterFinal = reap(); },teardownGraceMs);
    };
    child.stdout.setEncoding('utf8');
    child.stdout.on('data', chunk => {
      pending += chunk;
      let newline;
      while ((newline = pending.indexOf('\n')) >= 0) {
        const line = pending.slice(0,newline);
        pending = pending.slice(newline+1);
        seen += line + '\n';
        inspectLine(line);
      }
    });
    child.stdout.on('end',() => {
      if (pending.trim()) { seen += pending; inspectLine(pending); }
    });
    child.stderr.on('data', chunk => {
      if (finalReceivedMs !== null && chunk.toString().trim()) afterFinalOutput = true;
    });
  }
  child.stdin.on('error',() => {});
  child.stdin.end(cell.harness === 'codex' ? prompt : undefined);
  try { ({stdout,stderr} = await childRun); }
  catch (error) {
    stdout = error.stdout || ''; stderr = error.stderr || '';
    if (typeof error.code === 'string') processError = error.code;
  } finally {
    clearTimeout(timer);
    clearTimeout(grace);
    clearTimeout(drain);
  }
  return {stdout,stderr,processExit:child.exitCode,processSignal:child.signalCode,processError,
    timedOut,finalReceivedMs,afterFinalOutput,teardownAfterFinal,timeoutSeconds};
}

export function completedSession(obs) {
  if (!Object.hasOwn(obs,'processExit')) return obs.exit === 0;
  if (!obs.validTrace || !obs.structuredSuccess || obs.turns !== 1 || obs.timedOut || obs.processError) return false;
  if (obs.processExit === 0 && !obs.processSignal) return true;
  return obs.harness === 'qwen-code' && obs.processExit === null && obs.processSignal === 'SIGKILL' &&
    obs.teardownAfterFinal === true && obs.afterFinalOutput === false && Number.isFinite(obs.finalReceivedMs) &&
    obs.finalReceivedMs >= 0 && obs.finalReceivedMs <= obs.timeoutSeconds * 1000;
}

export async function observe({cell,fixture,root,scratch,prompt,number}) {
  if (!cell.available) throw new Error(cell.reason || 'Unprovisioned cell.');
  const dir = fs.mkdtempSync(path.join(scratch,'observer-'));
  const dirs = {root:dir,home:path.join(dir,'home'),project:fixture.project,tmp:path.join(dir,'tmp')};
  fs.mkdirSync(dirs.home,{mode:0o700});
  fs.mkdirSync(dirs.tmp,{mode:0o700});
  try {
    const env = prepare(cell,dirs);
    for (const key of ['PROMETHEUS_DATA_DIR','PROMETHEUS_DEVICE_KEY_FILE']) {
      if (fixture.env[key]) env[key] = fixture.env[key];
    }
    env.KBD_PACK_ROOT = root;
    const binary = which(providers[cell.harness]);
    const secrets = Object.entries(env).filter(([key]) => /(?:TOKEN|SECRET|API_KEY)$/.test(key)).map(([,v]) => v);
    // Provider credentials can be literal config values without a token prefix.
    const findSecrets = value => {
      for (const [key,entry] of Object.entries(value || {})) {
        if (entry && typeof entry === 'object') findSecrets(entry);
        else if (typeof entry === 'string' && /token|secret|api_?key|privatekey|password/i.test(key)) secrets.push(entry);
      }
    };
    for (const rel of [qwenFile,openFile,mimoFile,'.codex/auth.json','.local/share/opencode/auth.json',
      '.local/share/mimocode/auth.json','.kimi-code/credentials/kimi-code.json']) {
      try { findSecrets(JSON.parse(fs.readFileSync(path.join(dirs.home,rel),'utf8'))); } catch { /* not selected */ }
    }
    const realBinary = fs.realpathSync(binary);
    const stat = fs.statSync(realBinary);
    const binaryIdentity = JSON.stringify([realBinary,stat.size,stat.ctimeMs]);
    let version = binaryVersions.get(binaryIdentity);
    if (!version) {
      for (const flag of cell.harness === 'mimo-code' ? ['--version','-v'] : ['--version']) {
        const probe = runFile(binary,[flag],{cwd:fixture.project,env,timeout:8000});
        probe.child.stdin.end();
        const output = await probe;
        version = redact(output.stdout.trim() || output.stderr.trim(),secrets);
        if (version && /\d+\.\d+/.test(version)) {
          binaryVersions.set(binaryIdentity,version);
          break;
        }
        version = '';
      }
    }
    const argv = command(cell,prompt,fixture.project,env);
    const timeoutSeconds = cell.harness === 'opencode' && number === 1 ? 180 : 90;
    const processFacts = await observeProcess(binary,argv,{cell,cwd:fixture.project,env,prompt,timeoutSeconds});
    const stdout = redact(processFacts.stdout,secrets), stderr = redact(processFacts.stderr,secrets);
    const trace = parseTrace(stdout,cell);
    const structuredSuccess = trace.validTrace && !processFacts.afterFinalOutput &&
      (cell.harness !== 'qwen-code' || processFacts.finalReceivedMs !== null);
    const observation = {...trace,...counts(trace,number),...processFacts,stdout,stderr,structuredSuccess,
      available:true,harness:cell.harness,model:cell.model,requestedModel:cell.requestedModel,
      version,exit:processFacts.processExit,budget:1,argv:[binary,...argv],
      ...(cell.harness === 'codex' ? {stdin:prompt} : {})};
    observation.validTrace = completedSession(observation);
    return observation;
  } finally { fs.rmSync(dir,{recursive:true,force:true}); }
}
