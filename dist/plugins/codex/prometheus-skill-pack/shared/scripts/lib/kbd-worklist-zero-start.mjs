// Resume an ENOENT preflight on the same signed two-position item. The native
// gate remains the only component that can reserve a physical start.
import fs from 'node:fs';
import path from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import {
  ATTEMPT_SCHEMA, OBSERVATION_SCHEMA, focusedSourceDigestMatches, hashFile, isDigest, readJson, sha256, stableJson,
} from './kbd-worklist.mjs';

const archiveName = 'zero-start-original';
const claimName = '.zero-start-resume-claim';
const stagingName = '.zero-start-original-preparing';

function requireEvidence(condition, reason) {
  if (!condition) throw new Error('zero-start resume: ' + reason);
}

function verifyReports(manifest, dir, projectRoot, observation) {
  const root = manifest.preparedRoot;
  requireEvidence((fs.statSync(root).mode & 0o077) === 0, 'prepared root must be private');
  const witnessPath = path.join(dir, 'report-directory-preflight.json');
  requireEvidence(isDigest(observation.sourceDigests[path.relative(projectRoot, witnessPath)]),
    'original observation must bind the report-directory preflight evidence');
  const witness = readJson(witnessPath);
  requireEvidence(witness.absentBefore === true && witness.preparedRoot === root && witness.productStarts === 0
    && witness.permissions === '0o700' && Array.isArray(witness.reportFilesAbsent),
  'report-directory preflight does not record a private replacement for the missing parent with zero starts');
  const outputs = new Set();
  for (const step of manifest.steps) {
    const cwd = path.resolve(root, step.cwd);
    requireEvidence((cwd === root || cwd.startsWith(root + path.sep))
      && fs.realpathSync(cwd) === cwd && fs.statSync(cwd).isDirectory(), 'signed working directory is unavailable');
    for (let i = 1; i < step.argv.length; i++) {
      if (step.argv[i - 1] !== '--format') continue;
      const report = /^(?:json|message):(.+)$/.exec(step.argv[i]);
      if (!report) continue;
      const name = report[1];
      const components = name.slice(path.parse(name).root.length).split(path.sep);
      requireEvidence(components.every(part => part && part !== '.' && part !== '..'), 'invalid signed report path');
      const file = path.resolve(cwd, name);
      requireEvidence(file.startsWith(root + path.sep), 'signed report escapes the prepared root');
      const parent = path.dirname(file);
      requireEvidence(witness.createdDirectory === path.relative(root, parent), 'report parent differs from the bound repair');
      requireEvidence(fs.existsSync(parent) && fs.realpathSync(parent) === parent && fs.statSync(parent).isDirectory()
        && (fs.statSync(parent).mode & 0o777) === 0o700, 'signed report parent is missing, noncanonical or not private: ' + parent);
      fs.accessSync(parent, fs.constants.W_OK | fs.constants.X_OK);
      requireEvidence(!fs.lstatSync(file, { throwIfNoEntry: false }), 'signed report destination already exists: ' + file);
      const relative = path.relative(root, file);
      requireEvidence(!outputs.has(relative), 'duplicate signed report destination');
      outputs.add(relative);
    }
  }
  requireEvidence(outputs.size > 0 && isDeepStrictEqual([...outputs].sort(), [...witness.reportFilesAbsent].sort()),
    'original report-directory preflight does not list all signed report destinations');
}

function verifyOriginal(dir, root, original, observation, expected) {
  const first = expected.planned[0];
  const facts = original?.commands?.[0];
  requireEvidence(original?.schema === ATTEMPT_SCHEMA && original.state === 'dispatched'
    && original.finishedAt && original.sequence === expected.sequence && !original.zeroStartResume
    && ['attemptId', 'focusedGrantSha256', 'phase', 'projectId', 'runId', 'scenarioId', 'contractDigest', 'scenarioDigest', 'boundary']
      .every(key => original[key] === expected[key])
    && isDeepStrictEqual(original.authorization, expected.authorization)
    && isDeepStrictEqual(original.planned, expected.planned), 'original attempt differs from the current signed packet');
  requireEvidence(original.commands?.length === 1 && facts?.commandId === first.commandId && facts.kind === first.kind
    && facts.scope === first.scope && facts.cwd === expected.firstCwd && isDeepStrictEqual(facts.argv, first.argv)
    && facts.runnerExit === 1 && facts.gateId === null && facts.exitCode === null && facts.outcome === 'unknown',
  'previous invocation was not a finished first-command preflight without a receipt');
  const captures = ['stdout', 'stderr'].map(stream => {
    const name = stream + '-' + first.commandId + '.txt';
    const capture = facts[stream];
    requireEvidence(capture?.path === name && isDigest(capture.sha256)
      && focusedSourceDigestMatches(dir, name, capture.sha256), 'missing or changed original ' + stream);
    return capture;
  });
  requireEvidence(captures[0].sha256 === sha256(Buffer.alloc(0))
    && fs.readFileSync(path.join(dir, captures[1].path), 'utf8').trimEnd() === 'Error: No such file or directory (os error 2)',
  'original output is not the native missing-file preflight');
  requireEvidence(observation?.schema === OBSERVATION_SCHEMA && observation.attemptId === original.attemptId
    && observation.entry?.id === original.scenarioId && observation.entry.status === 'BLOCKED'
    && observation.evidenceFiles?.length === captures.length
    && captures.every(file => observation.evidenceFiles.some(row => isDeepStrictEqual(row, file))),
  'original BLOCKED observation must cite both unchanged command captures');
  const sources = Object.entries(observation.sourceDigests ?? {});
  requireEvidence(sources.length && sources.every(([source, digest]) => focusedSourceDigestMatches(root, source, digest)),
    'original observation source evidence is missing or changed');
}

export function preserveZeroStart({ dir, root, record, inspected, expected }) {
  requireEvidence(isDigest(inspected.membershipSha256) && inspected.validationFreeze?.runId === expected.runId
    && inspected.validationFreeze.membershipSha256 === inspected.membershipSha256, 'signed frozen membership changed');
  requireEvidence(record?.starts && Object.keys(record.starts).length === 0
    && inspected.activeGates && inspected.latestGateReceipts, 'native zero-start state is unavailable');
  const scopePrefix = 'focused:' + expected.attemptId + ':';
  for (const row of [...Object.values(inspected.activeGates), ...Object.values(inspected.latestGateReceipts)]) {
    requireEvidence(!row.scope.startsWith(scopePrefix), 'a gate or receipt already exists for this grant');
  }
  requireEvidence(expected.planned.length === 2 && expected.planned[0].kind === 'scenario'
    && expected.planned[1].kind === 'negativeControl', 'expected the original ordered case and control');
  requireEvidence(fs.realpathSync(dir) === dir, 'attempt directory must be canonical');
  const files = fs.readdirSync(dir, { withFileTypes: true });
  requireEvidence(files.every(entry => entry.isFile() && ![claimName, stagingName, archiveName].includes(entry.name)),
    'original ledger is ambiguous or a resume has already been claimed');
  const observation = readJson(path.join(dir, 'observation.json'));
  verifyOriginal(dir, root, readJson(path.join(dir, 'attempt.json')), observation, expected);
  verifyReports(record.manifest, dir, root, observation);
  const hashes = Object.fromEntries(files.map(file => [file.name, hashFile(path.join(dir, file.name))]));
  requireEvidence(Object.values(hashes).every(isDigest), 'unreadable original evidence');

  // Keep the canonical directory occupied throughout. A crash leaves either
  // the original files or their complete published archive, and a spent claim.
  const claim = path.join(dir, claimName);
  const staging = path.join(dir, stagingName);
  const inventory = stableJson({ grantSha256: expected.attemptId, journalRevision: inspected.revision,
    membershipSha256: inspected.membershipSha256, directory: archiveName, files: hashes });
  fs.writeFileSync(claim, inventory, { flag: 'wx', mode: 0o600 });
  fs.mkdirSync(staging, { mode: 0o700 });
  for (const [name, digest] of Object.entries(hashes)) {
    const copy = path.join(staging, name);
    fs.copyFileSync(path.join(dir, name), copy, fs.constants.COPYFILE_EXCL);
    requireEvidence(hashFile(copy) === digest, 'original evidence changed while archiving: ' + name);
  }
  fs.renameSync(staging, path.join(dir, archiveName));
  return { directory: archiveName, inventory: claimName, inventorySha256: sha256(inventory) };
}
