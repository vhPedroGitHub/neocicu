#!/usr/bin/env node
// Sync tasks/tasks.json (source of truth) -> one markdown card per task + board.
// Usage: node scripts/sync-tasks.mjs
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const tasksDir = join(root, 'tasks');
mkdirSync(tasksDir, { recursive: true });

const data = JSON.parse(readFileSync(join(tasksDir, 'tasks.json'), 'utf8'));
const tasks = data.tasks;

const statusBadge = (s) =>
  ({ todo: '⬜ todo', in_progress: '🟦 in_progress', blocked: '⛔ blocked', in_review: '🟨 in_review', done: '✅ done' }[s] || s);

function card(t) {
  const lines = [];
  lines.push(`# ${t.id} — ${t.title}`);
  lines.push('');
  lines.push(`- **Status:** ${statusBadge(t.status)}`);
  lines.push(`- **Phase:** ${t.phase}`);
  lines.push(`- **Track:** ${t.track}`);
  lines.push(`- **Suggested agent:** ${t.agent}`);
  lines.push(`- **Priority:** ${t.priority}`);
  lines.push(`- **Depends on:** ${t.deps.length ? t.deps.join(', ') : '—'}`);
  lines.push(`- **Area:** ${t.area.length ? t.area.join(', ') : '—'}`);
  lines.push('');
  lines.push('## Description');
  lines.push('');
  lines.push(t.description);
  lines.push('');
  lines.push('## Acceptance criteria');
  lines.push('');
  for (const a of t.acceptance) lines.push(`- [ ] ${a}`);
  lines.push('');
  lines.push('## Notes for the executing agent');
  lines.push('');
  lines.push('- Follow `AGENTS.md`. Keep changes bounded to this task.');
  lines.push(`- Branch: \`feature/${t.id.toLowerCase()}-<short-name>\` from \`develop\`; open a PR to \`develop\`.`);
  lines.push(`- In the PR, reference \`${t.id}\`; mark it done: set \`"status": "done"\` in \`tasks.json\`, run \`node scripts/sync-tasks.mjs\`.`);
  lines.push('- Verify: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.');
  lines.push('');
  return lines.join('\n');
}

for (const t of tasks) {
  writeFileSync(join(tasksDir, `${t.id}.md`), card(t));
}

// Board grouped by phase, then status.
const phases = [...new Set(tasks.map((t) => t.phase))].sort((a, b) => a - b);
const phaseNames = {
  0: 'Phase 0 — Foundations',
  1: 'Phase 1 — Core model & persistence',
  2: 'Phase 2 — Schematic capture',
  3: 'Phase 3 — Real-time simulation & realism',
  4: 'Phase 4 — Component library & meters',
  5: 'Phase 5 — 3D design',
  6: 'Phase 6 — Microcontrollers & industry',
  7: 'Phase 7 — MCP / AI integration',
  8: 'Phase 8 — Polish & release',
};

let board = `# Neocicu — Task board\n\nGenerated from \`tasks.json\`. ${tasks.length} tasks.\n\n`;
board += `## Summary\n\n`;
const counts = {};
for (const t of tasks) counts[t.status] = (counts[t.status] || 0) + 1;
for (const [s, n] of Object.entries(counts)) board += `- ${statusBadge(s)}: ${n}\n`;
board += `\n## By phase\n\n`;
for (const p of phases) {
  board += `### ${phaseNames[p] || `Phase ${p}`}\n\n`;
  for (const t of tasks.filter((x) => x.phase === p)) {
    const dep = t.deps.length ? ` (deps: ${t.deps.join(', ')})` : '';
    board += `- ${statusBadge(t.status)} **${t.id}** ${t.title} — _${t.agent}_ \`${t.priority}\`${dep}\n`;
  }
  board += `\n`;
}
writeFileSync(join(tasksDir, 'board.md'), board);

console.log(`Synced ${tasks.length} tasks -> tasks/*.md + tasks/board.md`);
