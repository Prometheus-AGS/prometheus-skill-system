#!/usr/bin/env node
// Resolve the pack independently of the project whose goal is being checked.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const plugin = process.env.PROMETHEUS_PLUGIN_ROOT ?? path.join(homedir(), '.prometheus', 'plugins', 'prometheus-skill-pack');
const roots = [
  process.env.KBD_PACK_ROOT,
  process.env.CLAUDE_PLUGIN_ROOT ?? process.env.PLUGIN_ROOT,
  path.resolve(here, '../../..'),     // flattened plugin
  path.resolve(here, '../../../..'),  // source checkout
  path.join(plugin, 'current'),
];
const checker = roots.filter(Boolean).map(root => path.join(root, 'shared/scripts/kbd-goal-check.mjs')).find(existsSync);
if (!checker) {
  console.error('Cannot locate the installed KBD goal checker. Set KBD_PACK_ROOT to the skill pack root.');
  process.exit(1);
}
const result = spawnSync(process.execPath, [checker, ...process.argv.slice(2)], { stdio: 'inherit' });
if (result.error) console.error(result.error.message);
process.exitCode = result.status ?? 1;
