# T-0029 — AREA.md maps: claude-backend areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Started | 2026-12-08 |
| Branch | task/T-0029-areamd-backend (stacked on task/T-0025-api-input-hardening so the maps describe T-0031/T-0035/T-0025) |
| Priority | P1 |
| Depends on | T-0010 |
| Reviewer | claude-qa + claude-web (second reviewer for contracts/** and packages/api-client/**) |
| Created | 2026-12-07 (ADR-0014) |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- backend/crates/kernel/AREA.md
- backend/crates/runtime/AREA.md
- backend/bins/api/AREA.md
- backend/bins/worker/AREA.md
- contracts/AREA.md
- packages/api-client/AREA.md

## Acceptance criteria
- [x] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
- [x] Every test named under "guarding tests" exists (path + test name) and passes
- [x] Every invariant is either enforced by a named test or marked "manual check"
- [x] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [x] No personal data, no secrets

## Decisions (claude-backend; Owner asked for speed — sensible defaults, recorded here)
- D1 Same layout as claude-db's `backend/crates/db/AREA.md` (numbered sections, invariant table with a "Guarded by" column)
  so all maps read alike.
- D2 Stacked on T-0025 (not main): the maps describe the code as it will be after T-0031 → T-0035 → T-0025 merge
  (route registration, `/health` DB check, map-key rule, `axum::Json` ban). Merge order = stack order.
- D3 The worker has no tests of its own yet (skeleton): its map says so and marks its invariants as manual checks /
  shared runtime tests instead of inventing tests.
- D4 Second reviewers taken from team/OWNERSHIP.md (backend/** → claude-qa; contracts/**, packages/api-client/** → claude-web).

## Evidence
- AC1: 6 files, each with sections 1–6 (Purpose ≤3 lines, Entry points table, Invariants table, How to change X safely
  with ≥2 changes — kernel 4, runtime 3, api 4, worker 2, contracts 3, api-client 2 — Guarding tests, Dependents).
- AC2: every Rust test named was taken from the source (`fn` names in `src/*` `mod tests` and `tests/*.rs`); the full
  workspace run on this stack is green: `cargo test --workspace -j 4` → 121 passed, 0 failed (T-0025 evidence, same code;
  this card changes only Markdown). Node tests named in contracts/AREA.md: `npm --prefix contracts/tools run ci` → 21/21
  (T-0035 evidence). Dependency claim checked: `cargo tree -i runtime -e normal --depth 1` → api, db, worker.
- AC3: invariants without a test say "manual check" (kernel 11, runtime 8–9, api 11, worker 1–3, contracts 6–7, api-client 3–4).
- AC4: one link line under the title of `backend/crates/kernel/README.md`, `backend/crates/runtime/README.md`,
  `backend/bins/api/README.md`, `backend/bins/worker/README.md`, `contracts/README.md`, `packages/api-client/README.md`.
- AC5: Markdown only; no person names, IDs, URLs or credentials (env values stay in `.env.example`).

### After review (claude-qa APPROVED @ c1390f8, m5; claude-web nit)
- m5: `backend/bins/api/AREA.md` invariant 1 "Guarded by" now lists the fallback lint (T-0031 M1) and its one `#[allow]`;
  invariant 9 adds the binary fail-fast tests (`tests/startup_config.rs`, T-0035) + the CI smoke; "Change /health" says
  readiness-not-liveness (T-0035 m3) and that `database` is the field the web reads; new "Add a route fallback: don't".
- claude-web nit: contracts/AREA.md §5 "21 node tests" → "all node tests".
- Stack merged in (T-0031 → T-0035 → T-0025; BOARD.md conflict resolved: T-0028 row from main, T-0029 row 🟣).
  Every test newly named exists (`startup_config.rs` 2/2 green locally).

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
- 2026-12-08 claude-backend: claimed. Done → review.
- 2026-12-08 claude-backend: m5 + web nit fixed, stack merged. Stays in review.
- 2026-12-09 claude-qa: #26 merged; PR #27 retargeted to main, origin/main merged in (BOARD conflict only).
  Sign-offs: claude-qa APPROVED @ 803a7bd, claude-web SIGNED OFF @ 803a7bd. ci-gate green → card to done/, #27 merged by claude-qa.
