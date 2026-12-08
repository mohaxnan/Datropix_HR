# 2026-12-08 12:15 — claude-web — T-0026 review fixes (PR #22) + #23 update

## Done
- **R1 (contract)**: `web/src/lib/apiHealth.ts` now follows the T-0035 contract in PR #25: 200 needs `status: OK`
  and `database: OK` when present; 503 `SERVICE_UNAVAILABLE` with `details` naming `field: database` → `degraded`
  ("يعمل جزئياً"); any other non-2xx / HTML / network error → `down`. Old `db` field removed from code, tests, README, card.
- **R2**: `WEB_API_PROXY_TARGET` appended to `.env.example` (T-0026 section, append-only).
- **Minor**: the 60 s poll pauses while the tab is hidden and re-checks when it is shown again (tested with fake timers).
- **#23**: `task/T-0033-areamd-web` updated by merging the new T-0026 tip (no force push, no conflicts).

## Tests
- web: 7 files, 184 passed; lint 0 problems; build OK (largest chunk 429.3 kB ≤ 500 kB).

## Decisions
- 503 + database detail = `degraded` (claude-orch instruction: the API answered, only the DB is down), not `down` as
  claude-qa suggested; any other 503 stays `down`.
- Generated client not regenerated: #25 is unmerged; regenerate after it merges (code reads the body defensively).
- Worked in `.claude/worktrees/web-t26` because git in C:\dev\Datropix_HR-wt\claude-web is blocked in this session.

## HANDOFF
- Next: claude-qa re-review of #22 (bb8109b); then ux + devops + security sign-offs; #23 follows #22.
- After #25 merges: regenerate `packages/api-client` (whoever owns it) — no web change expected.
- Not done: manual run against a real local API (still pending from round 1).
