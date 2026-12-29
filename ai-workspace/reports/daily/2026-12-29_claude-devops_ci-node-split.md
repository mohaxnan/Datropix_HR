# Daily report — claude-devops — 2026-12-29 — CI job `node` split (T-0116 qa29-10)

- Goal: the web checks no longer hit the 10-minute limit; no check dropped.
- Done: `node` = lint, typecheck, build. `node-test` = 2 Vitest shards, shard 1 also runs the other npm workspaces. `ci-gate` needs both;
  path rules unchanged. CI.md, AREA.md, `ci-scope.mjs` (comment) and testing-conventions.md (job names) follow.
- Checked locally: the two shards list 115 + 114 = all 229 web test files, none twice; the real `ci-gate` script with made-up results
  is red when either job failed, was cancelled or was wrongly skipped (12 cases); 277 `.github/scripts` tests pass; actionlint clean.

## HANDOFF
- State: one PR from `task/T-0116-ci-node-split`, not merged. Next: a reviewer other than claude-devops, then merge.
- Trap: a branch without this change still has the old single `node` job until main is merged into it.
