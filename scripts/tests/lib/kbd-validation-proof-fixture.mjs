import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { canonical, fixture, NAMESPACE, step, surface } from './kbd-phase-closure-adapter.mjs';

const timeout = 60_000;
const operator = 'operator@kbd.test';
const hash = value => createHash('sha256').update(value).digest('hex');

function success(result, label) {
  assert.ifError(result.error);
  assert.equal(result.status ?? result.exit, 0, `${label}: ${result.stderr ?? ''}\n${result.stdout ?? ''}`);
  return result.stdout;
}

function refuse(result, pattern, label) {
  assert.ifError(result.error);
  assert.notEqual(result.status ?? result.exit, 0, `${label}: unexpectedly admitted`);
  assert.match(`${result.stdout ?? ''}\n${result.stderr ?? ''}`, pattern, label);
}

export function proofSuite({ root, binary, scratch }) {
  const node = fs.realpathSync(process.execPath);
  const children = new Set();
  const make = label => {
    const ctx = fixture(scratch, label, binary);
    ctx.binary = binary;
    ctx.surface = surface('source', root, { sourceLayout: true });
    ctx.command = (executable, argv, env = ctx.env) => spawnSync(executable, argv, {
      cwd: ctx.project, env, encoding: 'utf8', timeout, maxBuffer: 16 * 1024 * 1024,
    });
    ctx.start = (executable, argv, env = ctx.env) => {
      const child = spawn(executable, argv, { cwd: ctx.project, env, detached: true });
      children.add(child);
      let stdout = '';
      let stderr = '';
      let error;
      child.stdout.setEncoding('utf8').on('data', data => { stdout += data; });
      child.stderr.setEncoding('utf8').on('data', data => { stderr += data; });
      child.once('error', value => { error = value; });
      const timer = setTimeout(() => {
        error = new Error(`child timed out: ${path.basename(executable)}`);
        if (child.pid) {
          try { process.kill(-child.pid, 'SIGKILL'); } catch (failure) {
            if (failure.code !== 'ESRCH') error = failure;
          }
        }
      }, timeout);
      const result = new Promise(resolve => child.once('close', (status, signal) => {
        clearTimeout(timer);
        children.delete(child);
        resolve({ status, signal, stdout, stderr, error });
      }));
      return { child, result };
    };
    ctx.cli = (args, env = ctx.env) => ctx.command(binary, ['kbd', '--path', ctx.project, ...args], env);
    ctx.json = (args, env = ctx.env) => JSON.parse(success(ctx.cli(args, env), args.slice(0, 2).join(' ')));
    ctx.inspect = () => ctx.json(['validation', 'inspect']);
    ctx.status = () => ctx.json(['status', '--json']);
    ctx.audit = () => ctx.json(['audit', '--json']);
    ctx.nonOperatorEnv = () => {
      const keyPath = path.join(ctx.base, 'non-operator.json');
      if (!fs.existsSync(keyPath)) {
        const { publicKey, privateKey } = generateKeyPairSync('ed25519');
        const pub = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
        const priv = Buffer.from(privateKey.export({ format: 'jwk' }).d, 'base64url');
        fs.writeFileSync(keyPath, JSON.stringify({ schemaVersion: '1', keyId: `ed25519:${hash(pub)}`,
          privateKey: priv.toString('base64') }), { mode: 0o600, flag: 'wx' });
        success(ctx.cli(['device', 'enroll', '--command-id', 'enroll-fixture-ordinary-device',
          '--device-id', 'fixture-ordinary', '--public-key', pub.toString('base64')]), 'enroll ordinary fixture device');
      }
      return { ...ctx.env, PROMETHEUS_DEVICE_KEY_FILE: keyPath };
    };
    ctx.sign = (manifest, name = 'focus') => {
      const authorization = path.join(ctx.base, `${name}.json`);
      fs.writeFileSync(authorization, `${canonical(manifest)}\n`, { mode: 0o600, flag: 'wx' });
      success(ctx.command('ssh-keygen', ['-q', '-Y', 'sign', '-f', ctx.keys.operator, '-n', NAMESPACE, authorization]), 'sign disposable grant');
      return { authorization, signature: `${authorization}.sig` };
    };
    ctx.scenario = (id, ownerTask, commandRef) => ({
      id, name: `Observe the exact ${id} gate`, actor: 'Disposable validation operator',
      usefulOutcome: 'Preserve the parent work list and the original command observations.',
      sourceRequirement: 'native:local-kbd-validation-scope', reasonNow: 'Exercise signed validation admission and membership.',
      likelihood: 'Existing regression', mandatory: true, ownerTask, scopeRefs: [id],
      productionEntry: 'prometheus kbd gate run and canonical validation inspection',
      realCollaborators: ['Native CLI, signed runtime and independent child recorder'], substitutedBoundaries: [],
      fixtures: 'Private disposable authority and an independently observed process',
      oracle: { observation: 'The exact child start and result appear in a signed receipt.',
        expectedTruthSource: 'Independent owned process-start journal and fresh canonical audit.',
        comparator: 'Compare exact ordered child invocations and outputs against signed events and the unchanged work inventory.' },
      negativeControl: { commandRef, input: 'An altered request against the same disposable scope.',
        expectedRejection: 'The rejected request produces no unauthorized child start or work item.' },
      evidence: 'Redacted process-start bytes and matching signed canonical audit events.',
      limitations: ['Disposable local fixture only'], invalidationKeys: ['Exact candidate, scope and command bytes'],
      restoration: 'Retire the isolated fixture resources.',
    });
    ctx.contract = ({ scenarios, commands, implementationComplete = false }) => {
      const { projectId, runId, planRevision } = ctx.status();
      const contractFile = path.join(ctx.phaseDir, 'adopted-contract.json');
      const previous = JSON.parse(fs.readFileSync(contractFile, 'utf8'));
      const { contractDigest: _digest, ...identity } = previous.identity;
      return { ...previous, contractVersion: '2', identity: { ...identity, projectId, runId, planRevision },
        scenarioMatrix: scenarios, functionalScope: scenarios.map(row => row.id),
        requiredSafetyChecks: [{ id: 'exact-scope', description: 'Compare the signed scope and real effect receipts.',
          scenarioIds: scenarios.map(row => row.id) }],
        boundaryPacket: { ...previous.boundaryPacket, commands, expectedEffects: ['Local disposable process observations'],
          requiredApprovals: 'A bounded fixture authorization.', receipts: ['Exact verified gate output'],
          cleanup: ['Retire disposable authority'] },
        method: { name: 'VLBV', packVersion: '1.20.0', openspecVersion: '2.1.1',
          referenceSha256: hash('fixture method'), specDeltaDigest: hash('fixture delta') },
        calibration: { examplesPath: 'src.txt', sha256: hash(fs.readFileSync(path.join(ctx.project, 'src.txt'))) },
        resilienceScope: { policy: 'Keep scenario receipt failures distinct.', deferredOptional: [] },
        closure: { implementationComplete, behaviorAccepted: false, releaseEligible: false, releaseAuthorized: false },
        status: { implementationComplete },
      };
    };
    const writeContract = contract => fs.writeFileSync(path.join(ctx.phaseDir, 'adopted-contract.json'), `${JSON.stringify(contract, null, 2)}\n`);
    ctx.adopt = async contract => {
      writeContract(contract);
      return success(await step(ctx, { op: 'adopt' }), 'adopt disposable contract');
    };
    ctx.amend = async contract => {
      writeContract(contract);
      return success(await step(ctx, { op: 'adopt', args: { amendment: { action: 'amend-contract' } } }), 'amend disposable contract');
    };
    return ctx;
  };
  return { root, binary, node, make, hash, success, refuse, operator, async cleanup() {
    const unsettled = [...children];
    for (const child of unsettled) {
      if (child.pid) {
        try { process.kill(-child.pid, 'SIGKILL'); } catch (error) { if (error.code !== 'ESRCH') throw error; }
      }
    }
    await Promise.all(unsettled.map(child => new Promise(resolve => child.once('close', resolve))));
    assert.equal(children.size, 0, 'proof left an owned child running');
  } };
}
