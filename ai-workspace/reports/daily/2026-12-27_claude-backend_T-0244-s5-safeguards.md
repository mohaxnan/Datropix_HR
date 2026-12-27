# Daily report — claude-backend — 2026-12-27 — T-0244 S5 safeguards (skip a payroll month)

## Done
- Migration `0105_payroll_skip_safeguards.sql` (AREA.md row): table `payroll_skip_items` (RLS forced, composite FKs,
  close-once trigger, column grants), `discipline_violations.waived_at` / `waive_reason` (frozen once set).
- Skip: calculates the month first; people with gross > 0 need `wages_paid_outside: true`, else 409
  WAGES_DUE_CONFIRM with `wages_due_count:<n>`; audit keeps flag + counts only (no amounts, no PII). Response
  `PayrollRunSkipResult {run, released}`.
- `GET /v1/payroll/runs/{run_id}/skip-items` (preview for an open run, stored list for a skipped one) and
  `POST /v1/payroll/runs/{run_id}/skip-items/{item_id}/close` (SETTLED_OUTSIDE / CANCELLED with reason) under
  `payroll.run.manage`. Penalties and custody charges closable; attendance differences use the existing sheet move;
  loan installments listed (they move as before). A later run that holds the item lets it go and needs recalculation.
- `PayrollRun.previous_month_skipped` + `next_run_note` SKIPPED_WAGE_NOT_ADDED.
- OpenAPI + regenerated `packages/api-client`; tests `payroll/tests/skip_items_db.rs`, `month_order_db.rs` updated,
  unit tests; db + isolation registries (3 FK probes); permission matrix list.

## HANDOFF
- PR on `task/T-0244-s5-safeguards`; CI is the compiler (nothing built locally). Not merged. Gapless migration test red
  until 0102-0104 merge (expected). claude-db sign-off of 0105 needed.
- Not covered: refunds of discipline objections are not listed; the discipline screens do not show "waived" yet.
- Web (claude-web): confirmation checkbox with the count in the skip dialog, released list + close dialog, next-run
  note, i18n for the new codes.
