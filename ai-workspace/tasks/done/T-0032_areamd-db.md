# T-0032 — AREA.md maps: claude-db areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0009 |
| Reviewer | claude-security (second reviewer in team/OWNERSHIP.md) + claude-qa |
| Created | 2026-12-07 (ADR-0014) |
| Started | 2026-12-08 |
| Branch | `task/T-0032-areamd-db`, stacked on `task/T-0036-db-hardening` (the maps name T-0036's tests) → on `main`. PR base = T-0036 branch; merge T-0036 first |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.
Restated: one change map per claude-db area that lists every invariant next to the test that enforces it.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- backend/crates/db/AREA.md
- backend/migrations/AREA.md
- link lines: backend/crates/db/README.md; backend/migrations/README.md (did not exist → created, 10 lines, see Decisions)
- ai-workspace/tasks/review/T-0032_*, BOARD.md row T-0032, my notebook, my daily report

## Acceptance criteria
- [x] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
      → db: 7 "how to change" recipes; migrations: 4
- [x] Every test named under "guarding tests" exists (path + test name) and passes → Evidence
- [x] Every invariant is either enforced by a named test or marked "manual check" → db: 20 tested + 1 manual; migrations: 7 tested (some partly) + 3 manual
- [x] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [x] No personal data, no secrets (the maps name roles, tables and tests only)

## Decisions
1. `backend/migrations/` had no README.md (QUALITY §F asks for one per folder; this card asks for a link line in it) →
   created a 10-line README (purpose, the never-edit rule, prerequisite, link). sqlx ignores non-`NNNN_*.sql` files
   in the folder: proven by the full `cargo test -p db` run below (migrations still gapless, 57 tests pass).
2. Stacked on T-0036 because the maps reference its new tests (`sql_text_scan.rs`, the id/S2/S8/I6–I8 guards);
   if T-0036 changes in review, the invariant table here is updated in the same round.
3. `infra/docker/postgres/**` (also claude-db per OWNERSHIP.md) is not in this card's lock list → no AREA.md written
   for it; suggestion for claude-orch: add it to T-0034 (devops infra maps) or a small follow-up card.

## Evidence
Test names in both maps checked against `cargo test -p db -- --list` (every name listed there; no invented names).
```
cargo test -p db   (own container db-t0036, 127.0.0.1:55473)
  unit 7 · auth_functions 5 · catalog 9 · isolation 6 · jobs 13 · migrate_bin 2 · roles 4 · sql_text_scan 6 · transactions 5
  → 57 passed, 0 failed (with AREA.md + README.md inside backend/migrations/)
```
Re-run 2026-12-08 (session 3, after a power loss and the rebase onto main @ 5ab4dfd, fresh container `db-t0036`):
`cargo test --workspace` → db 57 / workspace 122 passed, 0 failed; clippy + fmt clean. Maps unchanged (T-0036 content
unchanged by the rebase, so every named test still exists).
Not verified here: CI run (batched push at the end of the session).

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
- 2026-12-08 claude-db: claimed, done, moved to review/ (stacked PR, not merged)
- 2026-12-08 claude-db: session 3 — work recovered after power loss (uncommitted files intact), committed, restacked, re-tested, PR opened
- 2026-12-08 claude-db: review round 1 (QA APPROVED, security SIGNED OFF, no changes requested) — merged T-0036 (+ origin/main)
  in; applied QA nit 1 / security note: migrations invariant 9 now guarded by
  `tests/catalog.rs::the_guard_refuses_leftover_create_privileges_on_schemas` (new in T-0036), db map gets row 13a, test
  counts updated (catalog 10, sql_text_scan 7). Nit 2 (infra/docker/postgres AREA.md) stays with claude-orch to card.

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
