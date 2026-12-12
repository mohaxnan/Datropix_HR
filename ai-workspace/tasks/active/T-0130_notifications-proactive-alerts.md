# T-0130 — Notifications + proactive alerts engine (in-app)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — "Proactive alerts engine" |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0110 jobs, T-0113 approvals, T-0117 people, T-0119 today, T-0121 payroll, T-0123 letters, T-0124 custody/discipline (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0027 + db test registry), claude-qa (isolation registry), claude-devops (restore-drill seed line) |
| File locks | `backend/crates/alerts/**` (new), `backend/migrations/0027_notifications.sql` (number RESERVED by orch) + `backend/migrations/AREA.md` row, `backend/crates/access/src/{check.rs,lib.rs}` (`permission_holders`), `backend/crates/approvals/src/{engine.rs,requests.rs,lib.rs}` + `Cargo.toml`, `backend/crates/people/src/{directory.rs,employees.rs,lib.rs}` + `Cargo.toml`, `backend/crates/custody/src/{assignments.rs,lib.rs}` + `Cargo.toml`, `backend/crates/discipline/src/decision.rs` + `Cargo.toml`, `backend/crates/letters/src/decision.rs` + `Cargo.toml`, `backend/crates/payroll/src/runs.rs` + `Cargo.toml`, `backend/crates/tenancy/src/settings.rs` (keys `alerts.*`, group ALERTS), `backend/crates/today/{Cargo.toml,src/lib.rs,src/generate.rs,src/notify.rs (new),tests/notify_db.rs (new)}`, `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/alerts.rs (new),tests/permission_matrix.rs}`, workspace `Cargo.toml`/`Cargo.lock`, `contracts/openapi.yaml` (alerts block + SettingGroup ALERTS) + generated client, registries (`backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/registry.rs`, restore-drill seed) |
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
- [ ] Migration 0027: tenant table `notifications` (unique recipient + dedupe key; composite FK membership), RLS +
      FORCE, column grants (no DELETE), permission catalog `alerts.hr_alert.receive`.
- [ ] `/v1/me/notifications` (unread first, newest first, cursor), `/unread-count`, `/{id}/read`, `/read-all`: own
      rows only (another user's id → 404), no permission needed.
- [ ] `/v1/alerts/settings` GET/PUT (lead days 1–5 distinct 1–365, custody_ack_days 1–90, approval_pending_days
      1–90) stored as company settings `alerts.*` (audited by tenancy).
- [ ] Events wired in the producing transaction: approvals (waiting / approved / rejected), letters (ISSUED),
      payroll (LOCKED → every payslip), custody (assigned), discipline (APPROVED / REJECTED), people (IBAN change).
- [ ] Daily scan inside the existing `today.alerts.generate` job (no new scheduler); idempotent (re-run adds 0).
- [ ] Contract first; client regenerated; permission-matrix rows; isolation registries; tests (unit + DB).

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

## Evidence
_(filled at the end)_
