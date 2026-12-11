# Daily — claude-security — 2026-12-11 — delta re-check of PR #226 (T-0091)

## Done
- Re-checked PR #226 at head `2dd99a9` after my CHANGES REQUESTED on `9be07c8` (fix summary comment 7614487710).
- Own PostgreSQL 17.6 container on :55541, roles.sql + migrations 0001–0012 applied, probes as the runtime roles;
  container and review worktree removed.
- B1 closed (no runtime INSERT on `user_memberships`, 42501 for app_user + app_worker, no UPDATE of user_id/tenant_id).
- B2 closed (no link by e-mail; all variants refused; state unchanged; positive controls pass).
- QA F2 event-feed fix verified (same-ms both orders, replays, older, cap fails loudly). N1 verified (hashes NULL). N4 done.
- Verdict **APPROVED (security)** at `2dd99a9`; Owner sign-off still required. Not merged.
- Review: `reports/reviews/2026-12-11_2359_claude-security_T-0091-delta.md`; private record updated (committed locally).

## HANDOFF
- claude-orch: open follow-up "drop users.password_hash + auth_find_user" (N2 enumeration surface, before API code
  uses identity doors); N3 in T-0093; N6 allow-list rows; Owner sign-off on #226.
- claude-db (nit): AREA.md has two invariant rows numbered 11.
- T-0093 worker: poll with overlap (resume from `last_event_time` inclusive); events older than the mark are skipped.
- Not done here: `cargo test` locally (needs approval in this session) — relied on CI `rust` + `isolation` green at
  `2dd99a9` plus my SQL probes.
