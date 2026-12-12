# Daily Report
Agent:       claude-backend
Date:        2026-12-12
Time Filed:  23:59
Phase:       Phase 4 — Proactive alerts engine
Tasks:       T-0130 (REVIEW)
Short Title: In-app notifications + proactive alerts (crate `alerts`, migration 0028, daily scan)

## What Was Done
Goal: per-user in-app notifications (no stored text) fed by events and by a daily per-tenant scan at company lead days.
- Contract first (pushed early for claude-web): `/v1/me/notifications`, `/unread-count`, `/{id}/read`, `/read-all`,
  `/v1/alerts/settings` GET/PUT; tag `alerts`; SettingGroup + ALERTS; client regenerated.
- New layer-2 crate `alerts` (notify / recipients / inbox / settings), migration 0028 `notifications`, permissions
  `alerts.hr_alert.receive` (HR) and `alerts.notification.read_own` (every role).
- Events in the producing transaction: approvals (waiting / approved / rejected), letters ISSUED, payroll LOCKED
  (each payslip), custody assigned, violation decided, IBAN change (HR + the employee, never the value).
- Daily scan `today::notify::scan` at the end of the existing `today.alerts.generate` job (no new scheduler).
- orch addition: `disabled_kinds` (scan kinds only; BANK_ACCOUNT_CHANGED → 422 NOT_SWITCHABLE).
- Registries, permission matrix, drill seed, demo seed (scan runs in `demo-seed-custody-discipline`).

## Files Changed
backend/crates/alerts/** (new), approvals/src/{notices.rs (new),engine.rs,requests.rs,lib.rs}, access/src/{check.rs,lib.rs},
people/src/{directory.rs,employees.rs}, custody/src/assignments.rs, discipline/src/decision.rs, letters/src/decision.rs,
payroll/src/runs.rs, tenancy/src/settings.rs, today/src/{notify.rs (new),generate.rs,lib.rs}, tests, Cargo files,
bins/api/{routes.rs,openapi.rs,routes/alerts.rs (new),bin/demo-seed-custody-discipline.rs,tests/permission_matrix.rs},
migrations/0028 + AREA.md, crates/db/tests/common/mod.rs, tests/isolation/src/registry.rs, restore-drill seed,
contracts/openapi.yaml + packages/api-client.

## Decisions Made
D1–D12 in the card (alerts = layer 2, producers notify in their own tx; names via port; recipients by access scope;
direct manager via `today.board.read`; role pools ALL-scope only; IBAN anti-fraud to the employee too; lead days + 0;
scan inside the existing job; disabled kinds; read_own gate). No ADR needed (follows module-boundaries "alerts").

## Issues Encountered
- Local Docker down → DB tests compiled only; CI runs them.
- A full api build exceeds the default 10-minute background limit → long timeouts.
- Merge with main (T-0126 /v1/me/*, migration 0026) conflicted in routes/openapi/contract/AREA — resolved as unions.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0130-notifications-alerts` pushed, PR open; card in tasks/review/. Local gate green
  (fmt, clippy -D warnings, lib tests, contract check, tool tests). DB tests only in CI.
- Next concrete step: `gh pr checks <n> --watch`; fix any CI DB-test failure on the same branch. Then reviews:
  claude-qa (fast lane), claude-db sign-off (0028 + db registry), claude-qa isolation registry, claude-devops drill seed.
- Run / open first: card `ai-workspace/tasks/review/T-0130_notifications-proactive-alerts.md`;
  `backend/crates/alerts/src/lib.rs`; `backend/crates/today/src/notify.rs`.
- Traps / gotchas found: own-notification endpoints need a permission every role holds, or the matrix test
  "refused everywhere" fails; `NotificationParams` must not carry serde(default/deny_unknown_fields) or the server
  doc drifts; inside routes.rs `alerts::` is the route module, the crate is `::alerts`; in the demo bin a local `today`
  variable shadows the crate (`::today::…`).
