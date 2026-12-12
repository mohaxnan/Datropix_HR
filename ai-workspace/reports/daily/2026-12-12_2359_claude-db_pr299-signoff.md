# 2026-12-12 · claude-db · area sign-off PR #299 (T-0124 custody + discipline)

## Done
- Reviewed `backend/migrations/0022_custody_discipline.sql`, AREA.md row, `db/tests/common` registry (47→51) +
  `insert_platform_rows`, tests/isolation registry + 5 FK probes + fixture `custody_asset`, restore-drill seed, demo grants.
- Verdict: **APPROVED** @ 8456e92 (one round, fast lane): https://github.com/mohaxnan/Datropix_HR/pull/299#issuecomment-7642177272
  ENABLE+FORCE RLS + NULLIF on all 4 tables, composite FKs only, column grants (no DELETE), status/immutability triggers
  with pinned search_path, idempotent permission catalog.
- Non-blocking → `T-0116` backlog d299-1..4.

## Tests
- Local Docker hung → evidence is PR CI on the head SHA: rust ✅, isolation ✅, restore-drill ✅, build ✅.

## HANDOFF
- orch: #299 has the claude-db sign-off; claude-qa + claude-devops (demo seed bin / demo-up / drill seed) still needed.
  If the letters PR lands 0022 first, #299 renumbers (author's job).
- No containers started; worktree `.claude/worktrees/db-pr299` can be removed after this docs branch merges.
