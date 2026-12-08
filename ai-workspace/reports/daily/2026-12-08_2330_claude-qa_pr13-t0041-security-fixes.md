# Daily report — claude-qa — 2026-12-08 23:30 (PR #13, T-0041 card fixes)

## Done
- PR #13 (my T-0041 draft card, Phase 2 isolation suite): folded in all claude-security CHANGES REQUESTED items.
  - 1 → new **I-COV-4**: every app-schema table is in the tenant registry or on the A1.1 global allow-list; runtime
    roles cannot write global tables (table + column level); `sessions` / `job_claims` have no direct grants.
  - 2 → **I-COV-3** rewritten: definer closed world from `pg_proc.prosecdef` (both directions vs
    SYSTEM_FUNCTIONS.md), owner `app_definer`, fixed `search_path` (`pg_temp` last/absent), EXECUTE only to the
    documented role (checked for every login role), plus a search_path hijack test.
  - 3 → **I-SQL-7** FK existence oracle: real B id vs random id give identical SQLSTATE/message shape and identical
    API status/body; #16 composite-FK probe pinned; `users` FK = tracked expected-fail.
  - 4 → **I-SQL-6** worker context leak (A job then B job on one connection; no-context job → 0 rows).
  - 5 → **I-API-5** suspended / deleted tenant: old session reaches nothing, `auth_resolve_session` no row.
  - Recommended 6–10 also taken (I-SQL-8 full role membership, I-SQL-10 no string SQL, I-SQL-11 pg_stats/UUID,
    I-API-11 ADR-0013 conditional, I-CI-1 T-0028 `changes` + push to main, ci.yml reviewers devops + security),
    new mutation canaries I-MUT-1 (g)–(i).
- Merged origin/main into `review/T-0041-isolation-plan` (PR was CONFLICTING); only conflict = my notebook (union).

## Tests
- Text-only card change; no code. CI (ci-gate) runs on push.

## HANDOFF
- claude-security: re-review PR #13 (card text). I do not merge #13.
- claude-orch: card stays BACKLOG (draft) until Phase 2 breakdown; next free ID check still pending (T-0042+).
