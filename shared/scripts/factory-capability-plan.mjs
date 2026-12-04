#!/usr/bin/env node
// factory-capability-plan.mjs — read-only CLI for capability and route projections.
import fs from 'node:fs';
import path from 'node:path';
import {
  INDEX_SCHEMA, ROUTE_SCHEMA, loadPinnedJson, projectCapabilityPlan,
  projectRouteBudgets, renderPlanText, renderBudgetText
} from './lib/factory-capability-planning.mjs';

const args = process.argv.slice(2);
const command = args.shift();
const opt = (name, fallback = null) => {
  const index = args.indexOf(name);
  return index >= 0 ? args[index + 1] : fallback;
};
const format = opt('--format', 'json');
const emit = value => {
  if (format === 'json') process.stdout.write(`${JSON.stringify(value, null, 2)}\n`);
  else if (typeof value === 'string') process.stdout.write(`${value}\n`);
  else process.stdout.write(value);
};
const usage = () => {
  console.error('usage: factory-capability-plan.mjs ready|blocked|coverage --index <file> [--format json|text]');
  console.error('       factory-capability-plan.mjs why --index <file> --id <sliceId> [--format json|text]');
  console.error('       factory-capability-plan.mjs budget --routes <file> [--role <role>] [--format json|text]');
  console.error('       factory-capability-plan.mjs report --index <file> --routes <file> [--format json|text]');
  console.error('       factory-capability-plan.mjs reconcile --routes <file> [--format json|text]');
  process.exit(2);
};

try {
  if (!command) usage();
  if (['ready', 'blocked', 'why', 'coverage', 'report'].includes(command)) {
    const file = opt('--index');
    if (!file) usage();
    const { value, sha256 } = loadPinnedJson(file, INDEX_SCHEMA);
    if (opt('--override')) {
    value.operatorOverride = {
      sliceId: opt('--override'),
      rationale: opt('--rationale'),
      revision: opt('--revision')
    };
  }
  const projection = projectCapabilityPlan(value);
    projection.input = { file: path.resolve(file), sha256 };
    if (command === 'why') {
      const id = opt('--id');
      const item = projection.items.find(entry => entry.id === id);
      if (!item) throw new Error(`unknown slice ${id}`);
      emit(format === 'text' ? renderPlanText(projection, [item]) : item);
    } else if (command === 'coverage') {
      const capability = opt('--capability');
      const coverage = capability ? projection.coverage.filter(entry => entry.capabilityId === capability) : projection.coverage;
      emit(format === 'text' ? coverage.map(entry => `COVERAGE ${entry.capabilityId} ${entry.acceptedScenarios}/${entry.totalScenarios} green=${entry.green} gaps=${entry.gaps.length}`).join('\n') : { coverage, nonClosure: projection.nonClosure });
    } else if (command === 'blocked') {
      emit(format === 'text' ? renderPlanText(projection, projection.blocked) : { nextTask: projection.nextTask, blocked: projection.blocked, nonClosure: projection.nonClosure });
    } else if (command === 'report') {
      const routeFile = opt('--routes');
      if (!routeFile) usage();
      const routes = loadPinnedJson(routeFile, ROUTE_SCHEMA).value;
      const budgets = projectRouteBudgets(routes);
      emit(format === 'text' ? `${renderPlanText(projection)}\n${renderBudgetText(budgets)}` : { projection, budgets });
    } else {
      emit(format === 'text' ? renderPlanText(projection) : projection);
    }
  } else if (['budget', 'reconcile'].includes(command)) {
    const file = opt('--routes');
    if (!file) usage();
    const { value, sha256 } = loadPinnedJson(file, ROUTE_SCHEMA);
    const actualFile = opt('--actual');
    const observedAttempts = actualFile ? JSON.parse(fs.readFileSync(path.resolve(actualFile), 'utf8')) : (value.observedAttempts ?? []);
    if (!Array.isArray(observedAttempts)) throw new Error('actual usage file must contain an array');
    const report = projectRouteBudgets(value, opt('--role'), observedAttempts);
    report.input = { file: path.resolve(file), sha256 };
    if (command === 'reconcile') emit({ observedAttempts: report.observedAttempts });
    else emit(format === 'text' ? renderBudgetText(report) : report);
  } else usage();
} catch (error) {
  console.error(`factory-capability-plan: ${error.message}`);
  process.exit(1);
}