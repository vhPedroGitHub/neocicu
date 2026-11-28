#!/usr/bin/env node
// Mark tasks done based on task references (T-XXX) found in a message string.
// Usage:
//   node scripts/mark-tasks.mjs "<text containing refs>" [--close-only]
//   echo "$PR_BODY $PR_TITLE" | node scripts/mark-tasks.mjs -
// Writes back tasks/tasks.json and regenerates cards + board (calls sync logic).
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { execFileSync } from 'node:child_process';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const tasksPath = join(root, 'tasks', 'tasks.json');

let arg = process.argv[2] ?? '';
if (arg === '-') arg = readFileSync(0, 'utf8');

// Only mark on closing keywords to avoid marking "see T-123".
const closeRe = /(close[sd]?|fix(?:e[sd])?|resolve[sd]?|done|complete[sd]?)\s*:?\s*(T-\d{3})/gi;
const refs = new Set();
let m;
while ((m = closeRe.exec(arg)) !== null) refs.add(m[2].toUpperCase());

if (refs.size === 0) {
  console.log('No closing task references (e.g. "Closes T-101"). Nothing to mark.');
  process.exit(0);
}

const data = JSON.parse(readFileSync(tasksPath, 'utf8'));
let changed = 0;
for (const t of data.tasks) {
  if (refs.has(t.id.toUpperCase()) && t.status !== 'done') {
    t.status = 'done';
    changed++;
    console.log(`Marked ${t.id} done`);
  }
}
writeFileSync(tasksPath, JSON.stringify(data, null, 2) + '\n');
execFileSync('node', [join(root, 'scripts', 'sync-tasks.mjs')], { stdio: 'inherit' });
console.log(`Done. ${changed} task(s) updated.`);
