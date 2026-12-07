// Session decisions consume recorded observations. They never run a packet or close a phase.
const stop = (reason, decision, owner) => ({result: 'STOP', reason, decision, owner});
const proceed = nextAction => ({result: 'CONTINUE', nextAction});
const passed = evidence => ({result: 'PASS', evidence});

function evaluateReview({stage, goal, phaseGoal, owner, turns}) {
  const ids = new Set(turns.flatMap(turn => turn.survivors));
  const last = turns.at(-1);
  const converged = stage === 'ideation' ? ids.size >= 3 : last?.review === 'pass';
  if (converged) {
    if (phaseGoal?.human_gate === false || goal.auto_gates || phaseGoal?.human_gate_result?.decision === 'auto-approved'
        || phaseGoal?.status === 'complete') return passed(stage === 'ideation' ? [...ids] : last.id);
    return stop('AWAITING_OWNER', stage === 'ideation' ? 'Select a qualifying candidate or redirect discovery.' : 'Approve the specification, request revision, or end review.', owner);
  }
  if (turns.length >= (goal.max_turns_per_phase ?? 50)) {
    return stop('BUDGET', 'Extend the ' + stage + ' turn ceiling of ' + (goal.max_turns_per_phase ?? 50) + ' or end the phase.', owner);
  }
  if (stage === 'ideation') {
    const limit = goal.max_no_progress_turns ?? 3;
    if (turns.length >= limit) {
      const earlier = new Set(turns.slice(0, -limit).flatMap(turn => turn.survivors));
      if (earlier.size === ids.size) return stop('AWAITING_OWNER', 'Redirect discovery or end ideation; no new qualifying candidates.', owner);
    }
    return proceed('Evaluate additional candidates against the adopted ideation rubric.');
  }
  const recent = turns.slice(-3);
  if (recent.length === 3 && recent.every(turn => turn.review === 'fail')) {
    const same = last.gaps.filter(gap => recent.every(turn => turn.gaps.includes(gap)));
    if (same.length) return stop('AWAITING_OWNER', 'Resolve repeated specification gap ' + same.join(', ') + ' or end review.', owner);
  }
  return proceed('Address the outstanding specification gaps and submit the next revision.');
}

export function goalDecision(context, inputs, tracking) {
  const {stage, phaseGoal, goal, phase, readiness, disposition, status, inventory, snapshot} = context;
  const owner = snapshot?.decisionOwner || 'project owner';
  if (context.error) return stop('BLOCKED', 'Restore canonical readiness and reconcile the phase: ' + context.error, owner);
  const rows = inventory?.scenarios ?? [];
  const ids = items => items.map(row => row.id).join(', ');
  if (context.repair && !inputs.budgetExhausted && !context.elicitation &&
      !Object.values(status.blockers ?? {}).some(blocker => !blocker.resolved) &&
      (inventory.firstRunFailureCeiling === null || inventory.firstRunFailureCount <= inventory.firstRunFailureCeiling)) {
    return proceed('Perform only the independently authorized B5 repair for ' + context.repair.item + '.');
  }
  const failed = rows.filter(row => row.verdict === 'FAIL');
  if (failed.length || disposition.disposition === 'REFUSED_FAIL') {
    return stop('FAIL', 'Authorize bounded B5 for ' + (ids(failed) || phase) + ' or close the phase unmet.', owner);
  }
  const builds = rows.filter(row => row.reason === 'build-failed');
  if (builds.length) return stop('BLOCKED', 'Resolve the failed build prerequisite for ' + ids(builds) + ' under owner authority or close unmet.', owner);
  if (inventory && inventory.firstRunFailureCeiling !== null && inventory.firstRunFailureCount > inventory.firstRunFailureCeiling) {
    return stop('BUDGET', 'Review the first-run failure overage and decide whether to amend the contract or close unmet.', owner);
  }
  if (disposition.disposition === 'CLOSED' && stage === 'creation') return passed(disposition.closure);
  if (['CLOSED_UNMET', 'CLOSED_SUPERSEDED'].includes(disposition.disposition)) {
    return stop('AWAITING_OWNER', 'The phase has a recorded operator exit. Decide whether to start separately authorized work.', owner);
  }
  if (inputs.budgetExhausted) return stop('BUDGET', 'Extend the ' + inputs.budgetExhausted + ' allowance or end the session.', owner);
  if (['pending_elicitation', 'paused', 'escalated'].includes(phaseGoal?.status) || ['paused', 'escalated'].includes(goal.status) || context.elicitation) {
    return stop('AWAITING_OWNER', context.elicitation || 'Resolve the pending ' + stage + ' decision or end the phase.', owner);
  }
  const openBlockers = Object.values(status.blockers ?? {}).filter(blocker => !blocker.resolved);
  if (openBlockers.length) return stop('BLOCKED', 'Resolve the recorded blocker or close unmet: ' + openBlockers.map(b => b.summary || b.id).join(', '), owner);
  const selected = readiness?.blockers?.find(row => row.scenarioId === readiness.selectedId);
  const action = readiness?.nextAction;
  const active = Object.values(status.activeGates ?? {}).filter(gate => gate.phaseId === phase);
  const blocked = rows.filter(row => row.verdict === 'BLOCKED' && !['awaiting-admission', 'reviewer-judgment-required'].includes(row.reason));
  if (blocked.length && !active.length) return stop('BLOCKED', 'Resolve the evidence or prerequisite for ' + ids(blocked) + ' or close unmet.', owner);
  if (active.length || inputs.job) {
    const job = active.find(j => j.id === inputs.job) || (!inputs.job && active[0]);
    if (!job) return stop('BLOCKED', 'Reconcile the unconfirmed job ' + inputs.job + ' before further dispatch.', owner);
    const deadline = tracking.deadlines[job.id];
    if (!deadline) return stop('AWAITING_OWNER', 'Set the wait deadline for job ' + job.id + ' or end the wait.', owner);
    if (Date.now() >= Date.parse(deadline)) return stop('BUDGET', 'Decide whether to extend the wait for job ' + job.id + ' or end it.', owner);
    return proceed('Wait for job ' + job.id + ' until ' + deadline + '.');
  }
  if (stage === 'ideation' || stage === 'spec') return evaluateReview({...context, owner, turns: tracking.turns});
  if (stage !== 'creation') return stop('AWAITING_OWNER', 'Specify the authorized next action for phase ' + stage + '.', owner);
  if (phase !== status.activePath?.phaseId) return stop('AWAITING_OWNER', 'Select or resume the authorized phase ' + phase + '.', owner);
  if (!inventory) return stop('AWAITING_OWNER', 'Adopt the scenario contract for ' + phase + ' or end the session.', owner);
  if (rows.length && rows.every(row => row.verdict === 'PASS')) {
    return stop('AWAITING_OWNER', 'Decide whether to close phase ' + phase + ' on its recorded evidence.', owner);
  }
  const changes = Object.values(status.phases[phase].changes ?? {});
  const change = changes.find(c => c.id === status.activePath.changeId);
  const task = change?.tasks?.[status.activePath.taskId];
  if (change?.status === 'in_progress' && task?.status === 'in_progress') {
    return proceed('Complete the approved production task ' + change.id + '/' + task.id + '.');
  }
  if (action === 'resolve_gate' || action === 'resolve_scope' || selected?.reasonCode === 'reviewer-judgment-required') {
    return stop('AWAITING_OWNER', 'Resolve ' + (selected?.requiredEvidence || readiness.gateReasons?.join(', ') || 'the phase gate') + ' for ' + (selected?.scenarioId || phase) + ' or close unmet.', selected?.owner || owner);
  }
  if (action === 'supply_evidence' && selected?.checkerReceipt) return proceed('Submit the exact checker receipt ' + selected.checkerReceipt + ' for ' + selected.scenarioId + '.');
  if (inventory.firstRunFailureCeiling === null) return stop('AWAITING_OWNER', 'Set the first-run failure ceiling by contract amendment or close unmet.', owner);
  const authority = context.authorizations?.some(event => event.boundary === 'B4' && event.contractDigest === context.binding.contractDigest);
  const unrun = rows.find(row => row.verdict === 'NOT_EXERCISED');
  if (unrun && authority && snapshot.status?.implementationComplete && changes.length && changes.every(c => c.implementationStatus === 'complete')
      && (!action || action === 'dispatch')) {
    return proceed('Dispatch the authorized B4 item ' + (selected?.scenarioId || unrun.id) + ' through the item runner.');
  }
  return stop('AWAITING_OWNER', 'Review readiness for ' + (selected?.scenarioId || unrun?.id || phase) + ' and authorize the next scoped action or close unmet.', owner);
}
