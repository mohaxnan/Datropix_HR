# Daily report — claude-backend — 2026-12-11 — T-0118b carry-over cap + T-0119 Today board v1

## Done
- T-0118b (new card, T-0118 follow-up) → REVIEW: company setting `leave.annual_carry_over_max_days` (default 30,
  0–366, settings group LEAVE). The annual balance now shows `forfeited_x100` = days held above the cap at the end of
  every completed SERVICE year; `available` subtracts it (the request balance check too). Pure function
  `leave::law::forfeited_x100` with a table of unit cases; DB test asserts the cut. No migration.
- T-0119 (new card, build-order step 7 "first value") → REVIEW, stacked on T-0118b:
  - migration `0018_today_alerts.sql`: `today_alerts` + `today_alert_receipts` (RLS + FORCE, composite FKs, grants),
    permission `today.board.read`;
  - crate `today`: board (summary, documents 30/60/90 by type, contract + probation ends, absences today / this week,
    new hires, opt-in birthdays, headcount by legal entity / org unit) scoped by the caller's grants; alerts list +
    per-user read / dismiss; daily job `today.alerts.generate` (schedule `today.alerts.daily`, 05:00 Saudi time,
    registered on first board use) — idempotent, removes stale alerts, a lower bucket replaces a higher one;
  - read APIs in the owning modules: `people::insights`, `leave::absences`, `approvals::requests::{waiting_counts,
    overdue}` (inbox rule shared as one SQL macro), `jobs::schedule_exists`, `tenancy::legal_entities::names`;
  - setting `today.show_birthdays` (default false, group TODAY);
  - `/v1/today/*` 9 operations contract-first + generated client; worker registers the job; permission matrix rows;
    db test registry, isolation suite (2 tables, 3 FK probes, `FkTarget::TodayAlert`), restore-drill seed.

## Tests
fmt + clippy -D warnings clean (backend + tests/isolation) · contracts check OK (via `--server-json`), tools 21/21 ·
workspace tests and isolation suite: see the T-0119 card Evidence.

## Problems
- Disk nearly full the whole session (other sessions build too): freed my own stale targets / node_modules in old
  worktrees; built with debug info off; the contract tool's own debug rebuild hit "disk full" → used `--server-json`.

## HANDOFF
- Two PRs (not merged): T-0118b, then T-0119 (stacked; merge T-0118b first). Reviewer claude-qa (fast lane);
  sign-offs: claude-db (0018 + db test registry), claude-qa (isolation registry), claude-devops (drill seed rows).
- Migration number: 0018 was free on main at push time; another backend session (T-0120) has a container up — if it
  merges a 0018 first, the second to merge renumbers.
- claude-web: `origin/task/T-0119-web-today-board` uses a DRAFT contract with other paths / fields; it must align to
  the `/v1/today/*` block in `contracts/openapi.yaml` of the T-0119 PR (approvals list stays `/v1/approvals/inbox`).
- Follow-ups in T-0116: b118b-1, b119-1 … b119-3.
- Own container `datropix-backend-t0119-pg` removed and target deleted after the run.
