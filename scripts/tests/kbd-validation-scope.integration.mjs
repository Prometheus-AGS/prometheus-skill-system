#!/usr/bin/env node
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { focusCases } from './lib/kbd-validation-focus-cases.mjs';
import { freezeCases } from './lib/kbd-validation-freeze-cases.mjs';
import { proofSuite } from './lib/kbd-validation-proof-fixture.mjs';

const [, , binaryFlag, suppliedBinary, caseFlag, selected] = process.argv;
assert.equal(binaryFlag, '--binary');
assert.equal(caseFlag, '--case');
assert.match(selected, /^(focus|freeze)-(accepted|denied)$/);
const root = fs.realpathSync(process.cwd());
const binary = fs.realpathSync(suppliedBinary);
assert.ok(binary.startsWith(`${root}${path.sep}`), 'proof candidate must be built in the admitted checkout');
const scratch = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'kbd-validation-scope-')));
const suite = proofSuite({ root, binary, scratch });
const [kind, selection] = selected.split('-');
let branches;
try {
  branches = await (kind === 'focus' ? focusCases : freezeCases)(suite, selection);
  assert.ok(Array.isArray(branches) && branches.length && new Set(branches.map(branch => branch.id)).size === branches.length,
    'verification needs distinct observed branches');
  for (const branch of branches) assert.ok(branch.id && Array.isArray(branch.starts) && branch.receipts,
    'verification needs start and receipt observations for every branch');
} finally {
  await suite.cleanup();
  fs.rmSync(scratch, { recursive: true, force: false });
  assert.equal(fs.existsSync(scratch), false);
}
console.log(JSON.stringify({ schema: 'kbd.validation-scope-proof/v1',
  scenarioId: kind === 'focus' ? 'FOCUS-001' : 'FREEZE-001', case: selection, status: 'PASS',
  candidateSha256: suite.hash(fs.readFileSync(binary)), branches }));
