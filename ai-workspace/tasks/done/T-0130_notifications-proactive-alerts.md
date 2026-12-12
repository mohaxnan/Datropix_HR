# T-0130 — Notifications + proactive alerts engine (in-app)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — "Proactive alerts engine" |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0110 jobs, T-0113 approvals, T-0117 people, T-0119 today, T-0121 payroll, T-0123 letters, T-0124 custody/discipline (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0028 + db test registry), claude-qa (isolation registry), claude-devops (restore-drill seed line) |
| File locks | `backend/crates/alerts/**` (new), `backend/migrations/0028_notifications.sql` (reserved 0027; renumbered to 0028 after #332 took 0027 — content unchanged) + `backend/migrations/AREA.md` row, `backend/crates/access/src/{check.rs,lib.rs}` (`permission_holders`), `backend/crates/approvals/src/{engine.rs,requests.rs,lib.rs}` + `Cargo.toml`, `backend/crates/people/src/{directory.rs,employees.rs,lib.rs}` + `Cargo.toml`, `backend/crates/custody/src/{assignments.rs,lib.rs}` + `Cargo.toml`, `backend/crates/discipline/src/decision.rs` + `Cargo.toml`, `backend/crates/letters/src/decision.rs` + `Cargo.toml`, `backend/crates/payroll/src/runs.rs` + `Cargo.toml`, `backend/crates/tenancy/src/settings.rs` (keys `alerts.*`, group ALERTS), `backend/crates/today/{Cargo.toml,src/lib.rs,src/generate.rs,src/notify.rs (new),tests/notify_db.rs (new)}`, `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/alerts.rs (new),tests/permission_matrix.rs}`, workspace `Cargo.toml`/`Cargo.lock`, `contracts/openapi.yaml` (alerts block + SettingGroup ALERTS) + generated client, registries (`backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/registry.rs`, restore-drill seed) |
| Created | 2026-12-12 (claude-backend, on orch instruction "NOTIFICATIONS + PROACTIVE ALERTS", new card T-0130) |
| Started | 2026-12-12 (claude-backend) |

## Goal
In-app notifications per user (list unread-first with cursor paging, unread count, mark read / mark all read, own
only; no text stored — kind + entity reference + minimal params, the UI renders ar/en), fed by events (approval
waiting for me, my request approved/rejected, letter ready, payslip available, custody assigned, violation decided,
IBAN changed → HR) and by a daily per-tenant scan (documents expiring, contracts ending, probation ending, custody
not acknowledged, approvals pending too long) at tenant lead days (default 60/30/7), idempotent per entity +
threshold. Recipients of the scan: holders of the HR alert permission whose scope covers the employee + the direct
manager when his scope allows. In-app only, no PII in payloads/logs. `/v1/me/notifications/*`, `/v1/alerts/settings`.

## Acceptance criteria
- [x] Migration 0028 (renumbered from 0027): tenant table `notifications` (unique recipient + dedupe key; composite FK membership), RLS +
      FORCE, column grants (no DELETE), permission catalog `alerts.hr_alert.receive`.
- [x] `/v1/me/notifications` (unread first, newest first, cursor), `/unread-count`, `/{id}/read`, `/read-all`: own
      rows only (another user's id → 404), no permission needed.
- [x] `/v1/alerts/settings` GET/PUT (lead days 1–5 distinct 1–365, custody_ack_days 1–90, approval_pending_days
      1–90) stored as company settings `alerts.*` (audited by tenancy).
- [x] Events wired in the producing transaction: approvals (waiting / approved / rejected), letters (ISSUED),
      payroll (LOCKED → every payslip), custody (assigned), discipline (APPROVED / REJECTED), people (IBAN change).
- [x] Daily scan inside the existing `today.alerts.generate` job (no new scheduler); idempotent (re-run adds 0).
- [x] Contract first; client regenerated; permission-matrix rows; isolation registries; tests (unit + DB).

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- D1 Crate `alerts` = layer 2 (module-boundaries "alerts: alert instances, notification delivery (in-app)"). It
  depends only on layers 0–1 (+ tenancy settings). Producers call `alerts::notify` INSIDE their own transaction, so
  a notification commits or rolls back with its cause (a transactional outbox of its own; no extra job hop).
  approvals (layer 2) → alerts (layer 2) is the one same-layer edge; alerts never calls approvals (no cycle).
- D2 Names are never stored: the list reads employee names live through a port (`alerts::EmployeeNames`,
  implemented by `people::directory::PeopleDirectory`, the same pattern as the approvals `OrgDirectory`).
- D3 New permission `alerts.hr_alert.receive` (owner, hr_admin, hr_officer) = "the HR permission". Scan recipients =
  its holders whose grant scope covers the employee (access `Grants::covers`) + the DIRECT manager (manager chain
  level 1) when he holds `today.board.read` covering the employee. CUSTODY_UNACKNOWLEDGED also goes to the employee
  (only he can acknowledge in the app). APPROVAL_PENDING_LONG goes to the current approver(s) + HR recipients.
- D4 Approval role pools: APPROVAL_WAITING goes to the members holding the step's role with scope ALL (narrower
  role scopes are not resolved at notify time; they still see it in their inbox) — no leak of out-of-scope requests.
  Delegates are not notified (backlog).
- D5 REQUEST_APPROVED / REQUEST_REJECTED go to the requester and to the subject (when he has a user and differs).
  RETURNED / CANCELLED notify nobody.
- D6 BANK_ACCOUNT_CHANGED goes to HR recipients covering the employee AND to the employee himself (anti-fraud: the
  owner of the account learns of the change); never to the person who made the change; never the IBAN value.
- D7 Thresholds: tenant lead days (`alerts.lead_days`, default [60, 30, 7]) + 0 (the date has come) for documents,
  contracts and probation (probation: no alert after it passed). One notification per (recipient, entity, due date,
  threshold) via `UNIQUE (tenant, recipient, dedupe_key)` + `ON CONFLICT DO NOTHING`; a renewed document (new due
  date) alerts again. Custody: one per assignment; approvals pending: one per (request, activation).
- D8 The scan runs at the end of the existing daily job `today.alerts.generate` (same schedule, same transaction):
  no new scheduler. The schedule is still registered on the first Today-board call AND on `GET/PUT
  /v1/alerts/settings`.
- D9 Mark read is not audited (per-user UI state). Settings changes are audited by tenancy (one event per key).
- D10 Params are a closed typed struct (codes, dates, small ints, ids) — free text cannot enter a notification.
- D11 (orch addition 2026-12-12, web issue `2026-12-12_1900_claude-web_T-0130w-alert-toggles.md`)
  `AlertSettings.disabled_kinds` = company setting `alerts.disabled_kinds` (string list, default []): only the 5
  daily-scan kinds may be switched off; BANK_ACCOUNT_CHANGED → 422 NOT_SWITCHABLE, any other kind → 422
  INVALID_VALUE. Optional in the PUT body (omitted = none) so a client without the field keeps working. A switched-off
  kind is not even read by the scan. Personal events are unaffected.
- D12 Own-notification endpoints are gated by `alerts.notification.read_own` (every default role): a member without
  a role or a suspended one is refused like everywhere else (permission-matrix rule). Marking ONE notification read
  is excluded from the matrix (`SELF_OWNED`: it needs a notification of the caller) and tested in the alerts DB test.

## Evidence (2026-12-12; local Docker down → DB tests compiled only, run by CI)
- `cargo fmt --all -- --check` (backend + tests/isolation) → clean.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` (private target dir, -j 4) → Finished, 0 warnings.
- `cargo test --lib -p alerts -p tenancy -p today -p approvals -p access` → all pass (alerts 9: kinds / params /
  dedupe keys / recipients by scope / cursors / field renaming; tenancy lead-days + disabled-kinds checks; today buckets).
- `npm --prefix contracts/tools run check -- --server-json <dump-openapi>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `npm --prefix contracts/tools test` → 21/21.
- DB tests written (CI): `crates/alerts/tests/notifications_db.rs` (idempotent notify, inactive / foreign / free-text
  skipped, own-only list + cursor + count + mark read / all, 404 for another's id, suspended / role-less → 403,
  cross-tenant, HR recipients by scope, settings permissions + validation + audit + NOT_SWITCHABLE),
  `crates/today/tests/notify_db.rs` (HR / direct manager only / employee for custody / approvers, re-run adds 0,
  lower threshold later = new, lead days setting, disabled kinds), approvals_db (APPROVAL_WAITING to step assignee and
  role pool, REQUEST_APPROVED to requester), custody_discipline_db (CUSTODY_ASSIGNED), permission matrix (+5 rows,
  `SELF_OWNED` exclusion), isolation registries (+1 table, +1 FK probe), db registry (54 tables), drill seed.
- NOT verified locally: any DB test (Docker down); IBAN-change path has no DB test (people tests use fake principals
  without roles) — covered by review + the shared `notify` tests.

## Merge (claude-qa, 2026-12-12)
- Delta since db/web/devops sign-offs @ bd6fa28: 0028 = pure rename (100%), product code unchanged (2 comment lines), test-only fixes (alerts settings by OWNER, two real legal entities, db isolation seed row, jobs qa5 lower bounds 24→22 / 48→46 s). No new sign-off needed.
- Main merged in @ 0cf0750 (stale vs #339/#343/#348) → ci-gate green; merged to main 5335373 (no-ff, noreply identity). Review: `reports/reviews/2026-12-12_claude-qa_T-0130-T-0135-merges.md`.
