import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { proofSuite } from '../../../scripts/tests/lib/kbd-validation-proof-fixture.mjs';
import { adapterFor } from '../adapters/index.mjs';
import { PATTERNS } from '../scan-secrets.mjs';

const execute = promisify(execFile);
const files = {feature:'acceptance/publication.gherkin', steps:'acceptance/publication.adapter.mjs'};
const ids = ['RELEASE-1', 'RELEASE-2'];
const program = `import fs from 'node:fs';
const active = fs.readFileSync('active-release.txt','utf8').trim();
const requested = process.argv[2];
const accepted = active === requested;
console.log(JSON.stringify({accepted,requested}));
process.exitCode = accepted ? 0 : 23;
`;

/** Model input is precisely the emitted JSON brief. No eval observer gets a project tool. */
async function isolatedAuthor(scratch, brief, hash, commands) {
  const adapter = adapterFor('claude-code');
  const available = adapter.available();
  if (!available.ok) return {status:'BLOCKED',reason:available.reason,turns:0};
  const isolated = fs.mkdtempSync(path.join(os.tmpdir(), 'contract-author-'));
  try {
    return await runAuthor({adapter,isolated,scratch,brief,hash,commands});
  } finally {
    fs.rmSync(isolated,{recursive:true,force:true});
  }
}

async function runAuthor({adapter,isolated,scratch,brief,hash,commands}) {
  const directories = {root:isolated,project:path.join(isolated,'empty'),home:path.join(isolated,'home'),tmp:path.join(isolated,'tmp')};
  for (const dir of [directories.project,directories.home,directories.tmp]) fs.mkdirSync(dir, {mode:0o700});
  const {env} = adapter.prepare(directories);
  const exe = adapter.resolveBinary();
  commands.push([exe,'--version']);
  const version = (await execute(exe,['--version'],{env,cwd:directories.project,timeout:8000})).stdout.trim();
  const instruction = 'You independently author acceptance artifacts from the adopted contract in the user message. Return plain JSON with two string fields: feature (complete Gherkin with a positive and a negative scenario) and steps (complete JavaScript step definitions with real assertions against the stated CLI, using node:child_process and node:assert/strict). Use only the supplied contract. Never execute commands. Do not wrap the JSON in Markdown.';
  // --tools "" disables all builtin abilities. The empty strict MCP config
  // excludes external filesystem and repository connectors as well.
  const args = ['-p',brief,'--system-prompt',instruction,'--tools','','--strict-mcp-config','--mcp-config','{"mcpServers":{}}',
    '--disable-slash-commands','--no-session-persistence','--max-turns','1','--output-format','stream-json','--verbose'];
  commands.push([exe,...args.map(value => value === brief ? '<canonical-author-brief>' : value)]);
  let stdout;
  try {
    const run = execute(exe,args,{env,cwd:directories.project,timeout:120000,killSignal:'SIGKILL',maxBuffer:8*1024*1024});
    run.child.stdin.end();
    ({stdout} = await run);
  } catch (error) {
    // ChildProcess errors carry full argv, environment and output. Never persist those objects.
    return {status:'BLOCKED',reason:'Claude Code could not complete the isolated author turn',exit:error.code ?? null,
      timedOut:Boolean(error.killed),turns:0};
  }
  const events = stdout.trim().split('\n').map(line => JSON.parse(line));
  const init = events.find(e => e.type === 'system' && e.subtype === 'init');
  const result = events.find(e => e.type === 'result');
  const calls = events.flatMap(e => e.message?.content ?? []).filter(c => c?.type === 'tool_use');
  const model = events.find(e => e.type === 'assistant')?.message?.model ?? init?.model;
  assert.ok(model && /claude|sonnet|opus|fable|haiku/i.test(model), 'An observed Claude family is required');
  assert.ok(Array.isArray(init?.tools) && init.tools.length === 0 && calls.length === 0,'Author had a tool or attempted a tool call');
  assert.ok(!result?.is_error && result?.subtype === 'success' && result.num_turns === 1,'Expected one completed turn');
  const response = result.result;
  assert.ok(typeof response === 'string' && !PATTERNS.some(([,pattern]) => pattern.test(response)), 'Author output could not be retained');
  const artifacts = JSON.parse(response.trim().replace(/^\x60\x60\x60(?:json)?\s*|\s*\x60\x60\x60$/g,''));
  assert.match(artifacts.feature, /Feature:/);
  assert.match(artifacts.feature, /Scenario(?: Outline)?:/);
  assert.match(artifacts.feature + artifacts.steps, /release-one/);
  assert.match(artifacts.feature + artifacts.steps, /revoked-release/);
  assert.match(artifacts.steps, /(?:assert|expect|throw)/);
  assert.match(artifacts.steps, /publication\.mjs/);
  assert.deepEqual(fs.readdirSync(directories.project), [],'A tool-free author must leave its workspace empty');
  const responseFile = path.join(scratch,'oracle-author-response.json');
  fs.writeFileSync(responseFile,response,{flag:'wx',mode:0o600});
  return {status:'PASS',harness:'claude-code',version,model,family:'anthropic',makerFamily:'openai',turns:result.num_turns,
    tools:init.tools,calls:calls.length,inputSha256:hash(brief),responseSha256:hash(response),featureSha256:hash(artifacts.feature),
    stepsSha256:hash(artifacts.steps),responseFile};
}

export async function exerciseOracles({root,scratch,binary}) {
  fs.mkdirSync(scratch,{recursive:true});
  const suite = proofSuite({root,scratch,binary});
  const ctx = suite.make('independent-oracles');
  const commands = [];
  const record = {status:'FAIL',author:{status:'NOT_EXERCISED'},certification:{status:'NOT_EXERCISED'},
    legacy:{status:'NOT_EXERCISED'},commands};
  const run = (exe,args,accepted=[0]) => {
    commands.push([exe,...args]);
    const result = ctx.command(exe,args);
    assert.ok(accepted.includes(result.status),path.basename(exe) + ' ' + (args[0] || '') + ' exited ' + result.status + ': ' +
      (result.stderr || result.stdout || '').slice(-900));
    return result;
  };
  const projectFile = name => path.join(ctx.project,name);
  const store = (name,value) => {
    const file = projectFile(name);
    fs.mkdirSync(path.dirname(file),{recursive:true});
    fs.writeFileSync(file,value,{mode:0o600});
  };
  const git = (...args) => run('git',args).stdout.trim();
  const subject = path.join(ctx.surface.scripts,'kbd-item-run.mjs');
  const item = (action,id,args=[],expected=[0]) => run(suite.node,[subject,action,'--project',ctx.project,'--phase',ctx.phase,'--item',id,...args],expected);
  const certify = (args,accepted) => run(suite.node,[path.join(root,'scripts/verify-protected-tests.mjs'),...args],accepted);
  try {
    store('publication.mjs',program);
    store('active-release.txt','release-one\n');
    const scopes = ids.map((id,index) => {
      const positive = {id:'read-' + index,kind:'scenario',scenarioIds:[id],argv:[suite.node,'publication.mjs','release-one']};
      const control = {id:'reject-' + index,kind:'negativeControl',scenarioIds:[id],argv:[suite.node,'publication.mjs','revoked-release']};
      const scenario = ctx.scenario(id,'C1/T1',control.id);
      Object.assign(scenario,{productionEntry:'node publication.mjs RELEASE_ID prints a JSON object with requested and accepted',
        usefulOutcome:'Reader retrieves release-one, the designated publication, and cannot access revoked-release.',
        oracle:{observation:'CLI stdout JSON contains requested=release-one and accepted=true for release-one',
          expectedTruthSource:'The adopted published release name is release-one.',comparator:'Compare the request and Boolean result to the adopted release.',
          paths:Object.values(files)},
        negativeControl:{commandRef:control.id,input:'Request revoked-release via node publication.mjs revoked-release.',
          expectedRejection:'accepted=false, child exit ' + (23+index),expectedExit:23+index}});
      return {id,positive,control,scenario};
    });
    const contract = ctx.contract({scenarios:scopes.map(s=>s.scenario),commands:scopes.flatMap(s=>[s.positive,s.control]),implementationComplete:true});
    contract.budgets.firstRunFailures = 1;
    await ctx.adopt(contract);
    const briefCommand = [path.join(ctx.surface.scripts,'kbd-oracle-author-input.mjs'),'--project',ctx.project,'--phase',ctx.phase,'--item',ids[0]];
    const early = run(suite.node,briefCommand,[2]);
    assert.match(early.stderr,/production completion is required/);
    for (const state of ['in-progress','complete']) {
      // The native task completion may already complete the enclosing change.
      const current = ctx.status().phases[ctx.phase].changes.C1;
      if (state === 'in-progress' && current.status !== 'in_progress') {
        run(binary,['kbd','--path',ctx.project,'change','transition','--phase',ctx.phase,'--id','C1','--command-id','open-change','--status',state]);
      }
      run(binary,['kbd','--path',ctx.project,'task','transition','--phase',ctx.phase,'--change','C1','--id','T1','--command-id','task-'+state,'--status',state]);
      if (state === 'complete' && ctx.status().phases[ctx.phase].changes.C1.implementationStatus !== 'complete') {
        run(binary,['kbd','--path',ctx.project,'change','transition','--phase',ctx.phase,'--id','C1','--command-id','finish-change','--status',state]);
      }
    }
    const brief = run(suite.node,briefCommand).stdout;
    assert.equal(JSON.parse(brief).scenario.id,ids[0]);
    try {
      record.author = await isolatedAuthor(scratch,brief,suite.hash,commands);
    } catch (error) {
      record.author = {status:'FAIL',reason:'Author output failed the contract-only artifact or isolation checks: ' + error.message.split('\n')[0].slice(0,200)};
    }
    record.author.incompletePhaseRefused = true;
    const authored = record.author.status === 'PASS'
      ? JSON.parse(fs.readFileSync(record.author.responseFile,'utf8').trim().replace(/^\x60\x60\x60(?:json)?\s*|\s*\x60\x60\x60$/g,''))
      : {feature:'Feature: Publication\n',steps:'// Existing certification fixture.\n'};
    // Preserve the author's actual returned artifacts. They are never evaluated as arbitrary shell commands.
    store(files.feature,authored.feature);
    store(files.steps,authored.steps);
    const certifier = 'operator@kbd.test';
    store('config/protected-test-allowed-signers',certifier + ' namespaces="prometheus-test-change" ' +
      fs.readFileSync(ctx.keys.operator + '.pub','utf8').trim() + '\n');
    git('init','--quiet');
    git('config','user.email','fixture@kbd.test'); git('config','user.name','Local verification fixture');
    const snapshot = path.relative(ctx.project,path.join(ctx.phaseDir,'adopted',JSON.parse(brief).contractDigest+'.json'));
    git('add','--',files.feature,files.steps,'config/protected-test-allowed-signers','active-release.txt','publication.mjs',snapshot);
    git('commit','-qm','Adopt publication oracle');
    const base = git('rev-parse','HEAD');
    const unchanged = JSON.parse(certify(['--base',base,'--candidate',base,'--phase',ctx.phase]).stdout);
    assert.equal(unchanged.changes,0);
    run(suite.node,[path.join(ctx.surface.scripts,'kbd-boundary-authorize.mjs'),'--project',ctx.project,'--phase',ctx.phase,
      '--boundary','B4','--authorizer',certifier]);
    const before = Object.fromEntries(Object.entries(files).map(([k,p])=>[k,suite.hash(fs.readFileSync(projectFile(p)))]));
    const cases = [];
    for (const [index,scope] of scopes.entries()) {
      item('run',scope.id);
      const parent = path.join(ctx.phaseDir,'evidence','items',scope.id);
      const attempts = fs.readdirSync(parent).filter(name=>!name.startsWith('.'));
      assert.equal(attempts.length,1);
      const dir = path.join(parent,attempts[0]);
      const attempt = JSON.parse(fs.readFileSync(path.join(dir,'attempt.json')));
      const control = attempt.commands.find(c=>c.commandId===scope.control.id);
      const settlements = ctx.audit().filter(e=>e.kind.payload?.receipt?.gateId===control.gateId);
      assert.equal(settlements.length,1);
      assert.ok(settlements[0].signature && settlements[0].integrityHash);
      assert.equal(settlements[0].kind.payload.receipt.exitCode,23);
      const evidence = attempt.commands.flatMap(c=>['--evidence',c.stdout.path]);
      const pass = item('record',scope.id,['--verdict','PASS','--attempted','Read approved and revoked releases.',
        '--observed','The process served the approved release and refused the revoked one.','--source','publication.mjs',...evidence],index===0?[0]:[2]);
      const observation = path.join(dir,'observation.json');
      let comparison = null;
      if (index===0) {
        comparison = JSON.parse(fs.readFileSync(observation)).controlComparison;
        assert.deepEqual(comparison,{receipt:control.gateId,expectedExit:23,observedExit:23,matched:true});
      } else {
        assert.match(pass.stdout,/PASS refused: the exact control receipt/);
        assert.ok(!fs.existsSync(observation));
        item('record',scope.id,['--verdict','FAIL','--attempted','Read approved and revoked releases.','--observed','Adopted rejection exit 24 differed from signed child exit 23.',
          '--source','publication.mjs',...evidence]);
      }
      cases.push({id:scope.id,gateId:control.gateId,signed:true,actualExit:23,expectedExit:23+index,
        passRecordExit:pass.status,comparison,recordedVerdict:JSON.parse(fs.readFileSync(observation)).entry.status});
    }
    const after = Object.fromEntries(Object.entries(files).map(([k,p])=>[k,suite.hash(fs.readFileSync(projectFile(p)))]));
    assert.deepEqual(before,after);
    record.legacy = {status:'PASS',cases,before,after,originalAttempts:2,reruns:0};
    // Deliberate change only in the isolated certification fixture, after retaining B4 evidence.
    fs.appendFileSync(projectFile(files.steps),'\n// Intentional scoped test change for signed certification.\n');
    git('add','--',files.steps); git('commit','-qm','Intentional isolated oracle edit');
    const candidate = git('rev-parse','HEAD');
    const range = ['--base',base,'--candidate',candidate,'--phase',ctx.phase];
    const refused = certify(range,[1]);
    assert.match(refused.stderr,/require an SSH-signed approval/);
    const manifest = certify([...range,'--template','--approver',certifier,'--reason','Approve the named fixture oracle change after its terminal acceptance observation.']).stdout;
    const parsed = JSON.parse(manifest);
    assert.equal(parsed.changedProtectedPaths.length,1);
    assert.equal(parsed.changedProtectedPaths[0].newPath,files.steps);
    const approval = path.join(ctx.base,'test-change.json');
    fs.writeFileSync(approval,manifest,{mode:0o600,flag:'wx'});
    run('ssh-keygen',['-q','-Y','sign','-f',ctx.keys.operator,'-n','prometheus-test-change',approval]);
    const approved = JSON.parse(certify([...range,'--approval',approval]).stdout);
    assert.equal(approved.status,'approved');
    const fingerprint = run('ssh-keygen',['-l','-E','sha256','-f',ctx.keys.operator + '.pub']).stdout.trim().split(/\s+/)[1];
    assert.match(fingerprint,/^SHA256:/);
    record.certification = {status:'PASS',base,candidate,unchanged,unauthorizedExit:refused.status,approved,
      signerFingerprint:fingerprint,manifest:parsed,manifestSha256:suite.hash(manifest),signatureSha256:suite.hash(fs.readFileSync(approval+'.sig'))};
    record.status = record.author.status;
  } catch (error) {
    record.failure = String(error.message).slice(0,800);
    if (PATTERNS.some(([,re])=>re.test(record.failure))) record.failure = 'Credential-shaped diagnostic withheld';
  } finally {
    for (const key of [ctx.env.PROMETHEUS_DEVICE_KEY_FILE,ctx.keys.operator,ctx.keys.intruder]) fs.rmSync(key,{force:true});
    await suite.cleanup();
  }
  return record;
}
