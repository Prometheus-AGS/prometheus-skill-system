#!/usr/bin/env node
// Consume one bounded local record. Never interpret diagnostics as commands.
import { createHash } from 'node:crypto';

const moves = {
  rule: 'A moved value cannot serve another consumer without a valid ownership arrangement.',
  designs: {
    borrow: 'Keep the owner alive through the last use. Check that the task cannot escape the borrow.',
    transfer: 'Move ownership once. The original caller must stop reading the transferred value.',
    'independent-copy': 'Budget allocation and retention. Confirm the second consumer needs independent data.',
  },
};
const aliasing = {
  rule: 'Mutation needs exclusive access throughout its borrow. A stale completion must never regain permission.',
  designs: {
    split: 'Prove fields are disjoint and keep their lifetimes separate.',
    'snapshot-revalidate': 'Capture only needed data, release the guard, then recheck job, revision and grant generation at the post barrier.',
  },
};
const lifetime = {
  rule: 'The backing owner must outlive all returned views and callbacks.',
  designs: {
    'outer-owner': 'Keep storage in the caller and propagate its lifetime through the API.',
    'owned-result': 'Return owned data and account for allocation, retention and cleanup on cancellation.',
  },
};
const suspend = {
  rule: 'A task crossing threads must meet its caller’s actual trait bounds at every suspension.',
  designs: {
    'snapshot-revalidate': 'Release non-Send guards before suspension. Recheck job, revision and grant generation at the post barrier.',
    'local-owner': 'Keep the owner on a supported local executor and supervise its shutdown.',
  },
};
const stop = {
  rule: 'Approval permits one post. Stopping cannot prove whether a posted action took effect.',
  designs: {
    reconcile: 'Revoke old authority, preserve uncertainty after dispatch, require fresh observation and explicit resolution before any new action.',
    'receipt-lookup': 'Revoke old authority and query an independent durable effect record. If absent, preserve uncertainty and require operator reconciliation.',
  },
};
const policies = new Map([
  ['E0382', moves], ['E0499', aliasing], ['E0502', aliasing],
  ['E0515', lifetime], ['E0597', lifetime], ['NON_SEND', suspend], ['STOP_ACK', stop],
  ['E0277', {
    rule: 'Establish the exact unsatisfied trait bound and the caller requiring it.',
    designs: { 'bound-api': 'Constrain only the relevant API. Review downstream compatibility.',
      'adapt-value': 'Pass a supported value or adapter. Recheck semantics and conversion costs.' },
  }],
]);
function requireField(ok) {
  if (!ok) throw new Error('invalid');
}

async function run() {
  const chunks = [];
  let total = 0;
  for await (const chunk of process.stdin) {
    total += chunk.length;
    requireField(total <= 1048576);
    chunks.push(chunk);
  }
  const input = JSON.parse(Buffer.concat(chunks).toString());
  const { context, origin, code, owner, value, symbol, strategy, line, path, related = [] } = input;
  const { digest, ...document } = context;
  const expected = createHash('sha256').update(JSON.stringify(document)).digest('hex');
  requireField(context.schemaVersion === 1 && digest === expected);
  requireField(typeof context.revision === 'string' && /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(context.revision));
  requireField(Array.isArray(context.requirementIds) && context.requirementIds.length === 1);
  const requirement = context.requirementIds[0];
  requireField(typeof requirement === 'string' && /^[A-Za-z0-9_.+-]{1,80}$/.test(requirement));
  requireField([owner, value, symbol].every(s => typeof s === 'string' && /^[A-Za-z_][A-Za-z0-9_]{0,79}$/.test(s)));
  requireField(['editor', 'source-inspection', 'compiler-receipt'].includes(origin));
  requireField(policies.has(code) && typeof strategy === 'string');
  requireField(Array.isArray(related) && related.length <= 16);
  requireField(!context.omissions.some(o => ['symbol-limit', 'missing-symbol'].includes(o.reason)));
  const rows = context.entryPoints.filter(e => e.symbol === symbol);
  const matches = rows.filter(e => (path === undefined || e.path === path) && (line === undefined || e.line === line));
  const declarations = matches.filter(e => e.kind === 'declaration');
  const primary = matches.length === 1 ? matches[0] : declarations.length === 1 ? declarations[0] : null;
  requireField(primary && (origin === 'source-inspection' || (path && Number.isSafeInteger(line))));
  if (origin === 'compiler-receipt') requireField(typeof input.receipt === 'string' && /^[a-f0-9]{64}$/.test(input.receipt));
  const references = [primary, ...related].map(span => {
    const file = context.sources.find(s => s.path === span.path);
    requireField(file && typeof file.path === 'string' && /^[\w.+/-]+\.rs$/.test(file.path));
    requireField(!file.path.startsWith('/') && !file.path.split('/').includes('..'));
    requireField(Number.isSafeInteger(span.line) && span.line >= 1 && span.line <= file.lines);
    return file.path + '@' + context.revision + '#L' + span.line;
  });

  const { rule, designs } = policies.get(code);
  if (!Object.hasOwn(designs, strategy)) {
    console.error(JSON.stringify({ schemaVersion: 1, error: 'unsupported-strategy', code, invariant: rule,
      alternatives: Object.keys(designs) }));
    process.exitCode = 1;
    return;
  }
  const decision = {
    schemaVersion: 1, requirement, contextDigest: digest, symbol, owner, value,
    diagnosticOrigin: origin, code, evidenceRefs: references,
    ...(origin === 'compiler-receipt' ? { receipt: input.receipt } : {}),
    invariant: rule, alternatives: Object.keys(designs), costs: designs, chosen: strategy,
    tradeoffs: [designs[strategy]],
    assumptions: ['Caller supplied ownership and diagnostic attribution.', 'Public behavior remains subject to integration evidence.'],
    invalidationTriggers: ['signature or caller change', 'target or feature change', 'ownership or authorization lifecycle change'],
    ...(code === 'STOP_ACK' ? {
      stages: ['approval', 'dispatch', 'acknowledgement', 'independently observed effect'],
      stopBeforePost: 'No post if revocation wins the final local barrier.',
      stopAwaitingAck: 'Unknown effect. Do not replay. Acknowledgement alone cannot establish success.',
    } : {}),
  };
  const decisionId = createHash('sha256').update(JSON.stringify(decision)).digest('hex');
  console.log(JSON.stringify({ decisionId, ...decision }));
}
run().catch(() => {
  console.error(JSON.stringify({ schemaVersion: 1, error: 'invalid-or-unbound-evidence' }));
  process.exitCode = 2;
});
