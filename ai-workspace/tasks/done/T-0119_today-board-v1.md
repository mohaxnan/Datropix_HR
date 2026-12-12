# T-0119 — Today board v1 (alerts / "Today" API for HR and managers + daily alert job)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — build-order step 7 "FIRST VALUE" |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0117 people, T-0118 leave, T-0113 approvals, T-0110 jobs (all merged); T-0118b (stacked: shares `settings.rs` + the contract) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0018 + db test registry), claude-qa (isolation registry), claude-devops (restore-drill seed lines) |
| File locks | `backend/crates/today/**` (new), `backend/migrations/0018_today_alerts.sql` + `AREA.md` row, `backend/crates/people/src/{insights.rs (new),lib.rs,documents.rs (visibility only)}`, `backend/crates/leave/src/{absences.rs (new),lib.rs}`, `backend/crates/approvals/src/requests.rs` (inbox rule as a shared macro + `waiting_counts` + `overdue`), `backend/crates/jobs/src/{schedule.rs,lib.rs}` (`schedule_exists`), `backend/crates/tenancy/src/{settings.rs,legal_entities.rs}` (setting `today.show_birthdays`, group TODAY, `names`), `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/today.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs}`, workspace `Cargo.toml`/`Cargo.lock`, `contracts/openapi.yaml` (today block) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation`, restore-drill seed) |
| Created | 2026-12-11 (claude-backend, on orch/Owner instruction "TODAY BOARD v1") |
| Started | 2026-12-11 (claude-backend) |

## Goal
An alerts / "Today" API for HR and managers on existing data: documents expiring (30/60/90 days, by type), contracts
ending / probation ending, pending approvals for me + overdue ones, employees on leave today and this week, new hires
and birthdays this week (birthdays opt-in), headcount by legal entity / org unit. A daily scheduled job (jobs crate)
creates alert rows (tenant table, RLS) with read / dismiss state. `/v1/today/*` contract-first.

## Acceptance criteria
- [x] Migration 0018: tenant tables `today_alerts` (unique kind + subject + threshold; composite FK employee) and
      `today_alert_receipts` (per user read / dismissed; composite FKs alert ON DELETE CASCADE + membership);
      RLS + FORCE, column grants, permission catalog `today.board.read`.
- [x] Live sections scoped by the caller's grants of `today.board.read` (ALL / legal entity / org-unit subtree /
      team / self): summary, documents, contracts, absences, people-events, headcount.
- [x] Birthdays opt-in: company setting `today.show_birthdays` (default false, settings group TODAY).
- [x] Daily job `today.alerts.generate` on schedule `today.alerts.daily` (05:00 Saudi time), registered per company
      on the board's first use; idempotent; removes stale alerts and replaces a higher bucket by a lower one.
- [x] Alerts list (not dismissed, optional unread only, cursor paging) + read / dismiss per user (403 out of scope,
      404 unknown, idempotent).
- [x] Contract first: 9 operations `/v1/today/*` + 19 schemas; client regenerated; permission-matrix rows.
- [x] Tests: unit (week, buckets, birthdays incl. 29 Feb + new year, windows, cursors, kinds) + DB (scope per role,
      opt-in, job idempotency / stale removal / bucket replacement, per-user receipts, 403/404, cross-tenant).
      Registries: db test list (+2), isolation suite (+2 tables, +3 FK probes, `FkTarget::TodayAlert`), drill seed.

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- D1 One permission `today.board.read` (owner, hr_admin, hr_officer, manager); EMPLOYEE has none (self-service has
  `/v1/leave/me` and the approvals inbox). Scope from the grants, resolved in people (`insights::scope_of`): TEAM =
  employees under the caller's own employee record via `manager_id` (10 levels).
- D2 The job writes alerts for the whole company; the board filters by the reader's scope at read time (one row
  per alert, per-user receipts) — no per-recipient fan-out.
- D3 Buckets: documents 90/60/30/0, fixed-term contract end 90/60/30/0 (only the employee's LATEST contract;
  0 = ended up to 365 days ago while still ACTIVE), probation 30/7 (nothing after it passed), approval overdue 0.
  The lower bucket replaces the higher one, so a dismissed 60-day alert comes back at 30.
- D4 Alert rows hold ids, codes, dates only (no names / numbers); names are read live. No FK to the subject
  record: the job deletes alerts whose record changed or disappeared.
- D5 Pending/overdue approvals = the caller's inbox rule (shared SQL macro with `/v1/approvals/inbox`); the board
  shows counts, the list stays `/v1/approvals/inbox` (no second list endpoint).
- D6 "This week" = the company week (`work.week_start`, Sunday by default) containing today (Asia/Riyadh).
- D7 Read / dismiss are not audited (per-user UI state, no business data changes).
- D8 Lists are capped at 1000 rows (board, not a report); summary counts are computed from the same capped lists.
- D9 The schedule is registered lazily on the first board call of a company (no tenant enumeration in the worker).

## Evidence (2026-12-11, own Postgres 17.6 container `datropix-backend-t0119-pg` on 127.0.0.1:55519, debug info off — disk)
- `cargo fmt --all` (backend + tests/isolation) applied; `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  → 0 warnings (backend and tests/isolation).
- `npm --prefix contracts/tools run check -- --server-json <dump-openapi output>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `npm --prefix contracts/tools test` → 21/21.
- `cargo test --workspace --all-features --no-fail-fast -- --test-threads=3` → 78 test binaries, 431 tests, 0 failed
  (first run). New: today 8 unit + 2 DB (`the_board_shows_each_reader_his_scope`,
  `the_daily_run_writes_alerts_once_and_each_user_reads_his_own`), people insights 2 unit, leave carry-over 1 unit +
  DB assertion, tenancy setting cases; `permission_matrix` (9 new rows × 5 roles) green; db isolation guard green.
- `cargo test --manifest-path tests/isolation/Cargo.toml` → 38 passed (2 new tables, 3 new FK probes).
- NOT run: `npm run typecheck` (root `npm ci`, CI runs it — disk), the restore drill (seed SQL written; devops sign-off),
  the worker binary end to end (handler run directly in the DB test).

## Deviations from the brief
- Approvals: counts only on the board (D5), not a third approvals list.
- The web draft (`origin/task/T-0119-web-today-board`, MSW) uses other paths/fields (`expiring-documents`,
  `contract-endings`, `approvals`, `on-leave`, `new-hires`, alert `title/severity/link`). This contract is the
  source of truth (ADR-0005); claude-web aligns (their card already plans "align when the backend lands").

## Log
- 2026-12-11 claude-backend: card created + claimed on orch/Owner instruction; worktree `.claude/worktrees/backend-t0119`,
  branch `task/T-0119-today-board` stacked on `task/T-0118b-leave-carry-over`. Built migration + crate + API + job +
  registries; one test run at the end. → REVIEW.
