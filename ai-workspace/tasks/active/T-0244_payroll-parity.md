# T-0244 — Payroll run at parity: summary, reopen, cell-edit right, background actions, period order, exclusions

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | payroll: the gaps of the run lifecycle and run screen against the reference product, as ordered build slices |
| Role | claude-backend (each slice server first) → claude-web; claude-db for every migration; claude-research for official file layouts |
| Owner | claude-backend (S1, claimed 2026-12-21) |
| Status | ACTIVE — S1 server in review (branch task/T-0244-s1-run-summary); S2 server merged (#776); S7 server in review (#779, task/T-0244-s7-exclusions); S2 web, S3–S6, S8, S9 not started |
| Priority | P1 |
| Depends on | T-0121, T-0150, T-0185, T-0198, T-0235 (all DONE). Slice-level dependencies are in each slice. |
| Reviewer | claude-qa (never the owner); payroll slices also need Owner sign-off (PROTOCOL §7) — routine ones decided by claude-orch under the 2026-12-11 delegation |
| Branch | task/T-0244-s<N>-<slug> (one branch per slice) |
| Created / Started / Done | 2026-12-21 / 2026-12-21 (S1) / — |
| Source | (private: Datropix_HR-private/ai-workspace/knowledge/jisr/live/22-payroll-run.md) · (private: Datropix_HR-private/ai-workspace/knowledge/jisr/understanding/payroll.md) — features only, our own design; nothing from there is copied here |

> 2026-12-28 (claude-orch): the page design of this card is replaced by **T-0278**. The server rules here stay.

## Goal
A payroll officer runs the month in our product with nothing missing that the reference product's run offers:
a summary that approvers read in one glance, a controlled and audited way to reopen a locked run, a separate right
to edit amounts in the table, long actions that never time out or run twice, months that close in order, and
every left-out employee named with a reason.

## Gap table (code read at main `8cb26c67`, nothing run)
Legend: **have** = built and tested · **partial** = the core exists, a named piece is missing · **missing**.

| # | Point | Verdict | What we have (code) | What is missing | Slice |
|---|-------|---------|---------------------|-----------------|-------|
| 1 | Run stages and statuses (calculate → review → pay) | **partial** | `DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED` (`backend/migrations/0020_payroll.sql:76`, trigger `payroll_runs_check_status`; `0032` adds APPROVED → CALCULATED); `RunStatus` in `backend/crates/payroll/src/runs.rs:78`. "Changes required" = approval RETURNED → run back to CALCULATED (`decision.rs`, T-0185; `web/src/modules/payroll/ReturnedRun.tsx`). Paid / handed over / received / carried is tracked **per employee** (`0056`, `0057`, `0063`, `payments.rs`), not on the run. Steps of the month: `GET /v1/payroll/months/state` (`month.rs`). | A **skipped** month; a run-level **paid / completed** reading (derived from the per-employee places, not a stored status); an explicit three-stage reading (calculate / review / pay) on the run read model; a LOCKED run can never be reopened (see 9). | S2, S5, S7 |
| 2 | Approval reuses our approvals engine, no fixed approver | **have** | Request kind `payroll_run` (`backend/crates/approvals/src/kinds.rs:171`, `money: true`, decision job `payroll.run.decided`, `on_returned: true`); the chain is the company's own (designer, T-0147 / T-0236): ordered steps, conditions on totals, reminders (`approvals/src/remind.rs`, T-0206), return for changes (T-0185), timeout rules; sending submits in the same transaction (`runs.rs:2176 review_with`). Screen: `ApprovalProgress.tsx`. | Nothing in the engine. Keep. (Only: the summary of S1 should be what an approver reads.) | — |
| 3 | Attendance review as a separate gate before payroll (and before final / vacation settlements) | **partial** | The company picks the source (`payroll.attendance_source`: CONFIRMED sheet / LIVE / NONE, `attendance_month.rs`); with CONFIRMED an open sheet makes the calculation a trial and sending is refused (409 `ATTENDANCE_NOT_CONFIRMED` / `ATTENDANCE_CHANGED`, `runs.rs` doc of `review_with`; sheet confirmation `0042`). Final settlement refuses while attendance differences are open (`backend/crates/eos/src/settlements.rs:201`). | The sheet is confirmed by one click of one right, not reviewed through an **approval chain** (ordered reviewers, return, reminders); no gate for **leave pay in advance** (T-0205 not built); final settlement checks differences, not a confirmed sheet of its last month. | S6 |
| 4 | Heavy actions as background jobs with idempotency keys | **partial** | PostgreSQL job queue (`backend/crates/jobs`, ADR-0010); the approval decision is applied by a job (`decision.rs`, idempotent by row lock); bulk entries carry a client key (`runs.rs:753 stored_with_bulk_key`, `:989 entry_with_key`); external writes have `IdempotencyKey` (`jobs/src/external.rs`). Calculate / send / lock run **inside the HTTP request** (409 `PAYROLL_BUSY` after retries, T-0223). | Calculate, send, lock, reopen, PDF-of-all-payslips and exports as **queued operations**: `Idempotency-Key` header, `202` + operation id, a status read, the screen polls. No `202` pattern exists in `contracts/openapi.yaml` yet. | S4 |
| 5 | Company-defined pay items fed by leave, absence, overtime, loans, violations, assets, expenses, GOSI | **partial** | Recurring components effective-dated (`components.rs`, `payroll_pay_components`); the company's own entry names with legal basis, rename / stop / join (`company_names.rs`, `entry_names.rs`, `0041`, `0044`, `0054`); kinds ADDITION / DEDUCTION / OVERTIME (`0020:156`). Feeders: unpaid and sick leave (`leave::payroll`, `sick_review.rs`), absence and late (`attendance_month.rs`, `calc.rs`), overtime Art. 107 (`overtime.rs`), loans (`inputs.rs`, eos loans `0021`/`0036`), violations (`discipline::payroll`, caps `0024`), custody damage (`custody_damage.rs`, `0059`), GOSI (`gosi.rs`, rates as data), corrections of earlier months (`corrections.rs`). | **Expenses** feed (T-0177, backlog). A company-defined **category** per item (earning / addition / deduction) used by the summary and exports is implicit in the kind, not a setting. | (T-0177) |
| 6 | Run summary by item type, payment method, full / part time, and vs last month | **partial** | Group and per-item totals that add up to the run (`columns.rs:70 RunGroupTotals`, T-0235); comparison with the previous month per person (`payslips.rs:903-1010`, `GET …/comparison`); payment method on the table row: only `BANK_TRANSFER` / `NO_BANK_ACCOUNT` (`payslips.rs:271`). | One **summary** read: totals + per item, per payment method (count + net), per employment kind, included / left-out counts, previous run's totals and the change. People has no part-time field (only `weekly_hours` on the contract, `0015_people_core.sql:168`) and no cash / international payment method. "Why the total changed" belongs to T-0204 slice 1. | S1, S8 |
| 7 | Exclusions with reason; exports PDF / Excel / WPS / Mudad / GOSI; test payroll | **partial** | Before the run: who will not be paid, or not rightly, with the place to fix it (`month.rs check`, `GET /v1/payroll/months/check`); bank file skips with a reason (`wps.rs:40 SkipReason`); salary carried to a later run (`carry.rs`, `0063`). Exports: run table Excel (`run_table.rs`, rust_xlsxwriter), payslip PDF one / many (`payslip_pdf.rs`, Typst), WPS SIF (`wps.rs`; the user uploads it to the bank / Mudad himself, `wps.rs:5`). A dry run that always rolls back (`month.rs check`). | Left-out people **stored on the run** with a typed reason and counted in the summary; a **manual salary hold** with a reason; run **summary PDF**; **GOSI** monthly file and a **Mudad**-specific layout (official layouts UNVERIFIED — research first); a **trial run** that can be calculated and exported but never sent (before a company's first live month). | S7, S8, S9 |
| 8 | Editable payroll table with a cell-edit permission, every edit audited | **partial** | A cell opens its entries and edits them in place (`web/src/modules/payroll/CellEntriesDialog.tsx`, `RunTableView.tsx`); entries carry `version` (409 `STALE_VERSION`) and every write is audited (`runs.rs:55-57 ENTRY_CREATED/UPDATED/DELETED`). Gated by `payroll.run.manage` (`backend/crates/access/src/catalog.rs:109`). | A **separate right** to change amounts in the table (an officer who prepares the run is not always the one who may change money); the audit row should say the change came from a table cell. "What happened on this run" (per-run activity) is T-0201 slice 3 — not repeated here. | S3 |
| 9 | Who may reopen a confirmed (locked) run | **missing** | A LOCKED run never changes (`0032` trigger first line); a wrong locked payslip is fixed by a correction paid in the next open run (`corrections.rs`, T-0203). The reference product has no customer-side reopen at all (support does it, whole run only). | **Decision (claude-orch delegation, this card):** a dedicated right `payroll.run.reopen`, held by nobody by default, a written reason, audited, only while nothing has been paid or corrected from the run; the run goes back to CALCULATED and needs a new approval. | S2 |

Ours beyond the reference (keep): approval by our engine with money guards (T-0160), attendance-source choice and
attendance differences paid later (T-0149), legal limits on deductions (T-0229), corrections of locked payslips
(T-0203), salary carried to a later run (T-0150), a run that was ever sent is never deleted (`0058`).

Out of scope here (own cards if wanted): pay groups / several pay schedules per legal entity (today one run per legal
entity and month, `0020` UNIQUE); outsourcing costs; accounting journal (T-0204 slice 3); own bank layouts (T-0204
slice 2); the second, client-side grid layout of the table (the reference offers it as a per-user preference — ours is
already one table with chosen columns, T-0201 slice 1).

## Build slices (smallest valuable first; server first in every slice)
Migration numbers are assigned by claude-orch when a slice is claimed (0070–0074 are taken by in-flight PRs on
2026-12-21: take the next free one at claim time); each migration needs
claude-db sign-off, RLS + isolation test for any new tenant table (CONSTRAINTS rules 5–7), and its `AREA.md` row.

### S1 — Run summary (server → web). No migration.
- **Endpoint:** `GET /v1/payroll/runs/{run_id}/summary` → `{ totals {gross, additions, deductions, net, employer_contribution}, by_item [{code, name_ar, name_en, group, amount, people}], by_payment_method [{method, people, net}], counts {included, left_out}, previous {run_id, month, totals} | null, change {gross, deductions, net} }` — integer halalas; `previous` = the latest LOCKED run of the same legal entity before this month.
- **Rights:** `payroll.run.read`; the same pay-facts band rule as the approval request (`approvals/src/kinds.rs:174`) so an approver without the payroll right sees bands only.
- **Reuse:** `columns::run_columns` group / item sums, `payslips::compare`, `PaymentMethod` — no second calculation. `left_out` = 0 until S7 (field present).
- **Files / locks:** `backend/crates/payroll/src/summary.rs` (new), `lib.rs` (one `pub mod`), `columns.rs` (the run's
  columns and totals readable inside a transaction, no change of behaviour), `backend/bins/api` (route + permission matrix row), `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts`, `backend/crates/payroll/tests/summary_db.rs` (new); web: `web/src/modules/payroll/RunSummary*.tsx` (new) + mock in `web/src/mocks/payrollHandlers.ts`.
- **Libraries:** none new.
- **Acceptance:** sums of `by_item` per group equal the run totals; `by_payment_method` people add up to `employee_count`; first run → `previous: null`; DRAFT run → 409 `NOT_CALCULATED`; tenant B's run → 404 (isolation); a reader without `payroll.run.read` → 403; web: the four cards + per-item list + "vs last month" with arrows, RTL / LTR, loading / empty / error / no-right states.

### S2 — Reopen a locked run, by its own right (server → web). Migration.
- **Migration:** permission row `payroll.run.reopen` (granted to no role); trigger `payroll_runs_check_status` gains exactly LOCKED → CALCULATED, allowed only when no `payroll_salary_places` row of the run's payslips exists, no payslip correction was made from it, and no later run of the same legal entity was sent; columns `reopened_at timestamptz`, `reopen_count integer NOT NULL DEFAULT 0`; `locked_at` / `locked_by` cleared (the `0020` CHECK stays true); the `0058` never-delete rule still holds (the run was sent).
- **Endpoint:** `POST /v1/payroll/runs/{run_id}/reopen` body `{reason (10–500 chars), expected_version}`; 409 `RUN_NOT_LOCKED`, `RUN_HAS_PAYMENTS`, `RUN_HAS_CORRECTIONS`, `LATER_RUN_SENT`; 403 without the right; audited `payroll.run.reopen` with before / after and the reason (the existing `RUN_REOPENED` action, `runs.rs:54`, `reason: "REOPENED_BY_HAND"`).
- **Effects:** employees no longer see that month's payslip (own payslips read LOCKED runs only, `payslips.rs list_own`) until it is locked again; the next send creates a new approval request; locking again notifies once more (acceptable, the notice says "updated").
- **Files / locks:** migration file + `backend/migrations/AREA.md` row, `backend/crates/payroll/src/runs.rs` (reopen fn), `backend/crates/access/src/catalog.rs` (one row), `backend/bins/api`, OpenAPI + client, `backend/crates/payroll/tests/reopen_db.rs` (new); web: `ReopenRun.tsx` (new) on the locked run page, reason dialog.
- **Libraries:** none new.
- **Acceptance:** reopen with the right + reason → CALCULATED, audit row with reason; without the right → 403 and nothing changes; with one payment recorded → 409 `RUN_HAS_PAYMENTS`; the trigger refuses the same move by SQL with a payment present (DB test, not only API); reopened then re-sent → new `approval_request_id`, old request kept; isolation test; role × action matrix row.

### S3 — A separate right to change amounts in the run table (server → web). Migration (permission data only).
- **Migration:** permission row `payroll.run.edit_amounts` (implies `payroll.run.read`), granted to every role that holds `payroll.run.manage` today, so nobody loses a right on deploy.
- **Server:** entry create / update / delete / bulk / Excel import require `payroll.run.edit_amounts` (instead of `payroll.run.manage`); calculate / send keep `payroll.run.manage`. Audit `after` gains `source` (`TABLE_CELL` / `ENTRY_LIST` / `EXCEL` / `BULK`) from a request field the screen sends.
- **Files / locks:** `backend/crates/payroll/src/runs.rs` (entry fns), `entry_import.rs`, `lib.rs` (const), `access/src/catalog.rs`, migration + AREA row, `backend/bins/api` permission matrix, OpenAPI + client, tests in `payroll_db.rs` / `entry_import_db.rs`; web: `CellEntriesDialog.tsx`, `EntryDialog.tsx` (hide edit without the right).
- **Acceptance:** a role with `manage` but not `edit_amounts` can calculate and send but gets 403 on an entry write; deploy keeps every existing role able to edit (migration test); every entry write has `source` in its audit row; matrix test.

### S4 — Long run actions as queued operations with an idempotency key (server → web). Migration.
- **Migration:** generic tenant table `async_operations (tenant_id, id, kind, idempotency_key, requested_by_membership_id, status QUEUED|RUNNING|SUCCEEDED|FAILED, result jsonb ≤ 8 KiB ids/codes only, error_code, created_at, finished_at, UNIQUE (tenant_id, kind, idempotency_key))`, RLS + isolation test; owned by the `jobs` crate (Layer 1), used by payroll first.
- **Endpoints:** `POST /v1/payroll/runs/{run_id}/calculate|review|lock|reopen` and `…/payslips/pdf` accept `Idempotency-Key`; with `Prefer: respond-async` → `202 {operation_id, status}` + `Retry-After`; same key again → the same operation (never a second run); `GET /v1/operations/{operation_id}` (caller's own or with the action's read right). Synchronous form stays until the web has moved, then is removed in the same card.
- **Server:** the job runs the existing function (`calculate_run`, `review_with`, `lock`, …) under the requester's rights re-checked at run time; PAYROLL_BUSY becomes a retry of the job, not an error to the user.
- **Files / locks:** `backend/crates/jobs/**` (operations module), migration + AREA row, `backend/crates/payroll/src/runs.rs` (job handlers), `backend/bins/api`, `backend/bins/worker` (registry), OpenAPI + client; web: `payrollApi.ts` + one polling hook.
- **Libraries:** the `jobs` crate (ADR-0010) only; no new queue. Web polling with the existing fetch client (no new dependency).
- **Acceptance:** two POSTs with one key → one job, one audit row, same operation id; a failed job → `FAILED` + error code, run unchanged; key reused for another run → 422 `IDEMPOTENCY_KEY_REUSED`; isolation test on `async_operations`; worker restart mid-job → the stale claim is retried and the result is still single.

### S5 — Months close in order: skip a month, an open earlier month blocks a new one (server → web). Migration.
> 2026-12-29 (claude-orch): the effect of a skipped month on loans is replaced by T-0279 S1 (K11): one month is added at the end, the others stay.

- **Migration:** status `SKIPPED` (+ `skipped_at`, `skip_reason`); trigger: DRAFT / CALCULATED → SKIPPED (only with no entries and never sent) and SKIPPED → DRAFT (undo); `0058` delete rule unchanged.
- **Endpoints:** `POST …/runs/{id}/skip {reason}`, `POST …/runs/{id}/unskip`; `POST /v1/payroll/runs` refuses 409 `PREVIOUS_UNCLOSED` (detail = the earlier month) when an earlier run of the same legal entity exists that is neither LOCKED nor SKIPPED. A company's first run is never blocked.
- **Decided by claude-orch (2026-12-21):** skipping a month postpones that month's loan instalments by one month
  (each later instalment moves one month on); the next month deducts only its own instalment, never two. Needs a
  public function in the loans area (`loans::postpone_month`), so S5 locks that crate's file too.
- **Acceptance:** create Jan, leave it CALCULATED, create Feb → 409 `PREVIOUS_UNCLOSED`; skip Jan → Feb allowed; skip with an entry → 409 `HAS_ENTRIES`; a sent run cannot be skipped (DB test); audit rows; isolation.

### S6 — Attendance review through an approval chain, as the gate (server → web). Migration (request kind data) — after T-0237.
- **Server:** new approvals request kind `attendance_review` (module `attendance`, entity = the month's sheet, `money: false`); confirming the sheet becomes "send the sheet for review" when the company setting `attendance.review_by_chain` is on (default off = today's one-click confirm, so nothing changes for existing companies); APPROVED = confirmed (the payroll gate in `attendance_month.rs` reads "confirmed" as today); RETURNED reopens the sheet.
- **Same gate elsewhere:** final settlement refuses while the sheet of its last month is not confirmed (`eos/src/settlements.rs`, new 409 `ATTENDANCE_NOT_CONFIRMED`); leave pay in advance follows when T-0205 builds it.
- **Acceptance:** setting on → payroll send refused until the chain approves; returned → sheet open again, payroll still refused; setting off → today's behaviour (regression test); the chain is the company's own (no fixed approver), tested with a two-step chain.

### S7 — Left-out employees stored with a reason, and a manual salary hold (server → web). Migration.
- **Migration:** `payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, detail, created_at)` written by the calculation (reasons from today's `month.rs` / `wps.rs` rules: `SERVICE_ENDED` (paid in the final settlement), `NO_SALARY`, `NOT_STARTED`, `SALARY_HELD`, `WITH_LATER_SALARY`); `payroll_salary_holds (tenant_id, employee_id, from_month, to_month null, reason, created_by, released_at)` with right `payroll.salary.hold`. RLS + isolation tests on both.
- **Endpoints:** `GET …/runs/{id}/exclusions` (grouped by reason with counts); `POST /v1/payroll/employees/{id}/salary-holds`, `POST …/salary-holds/{hold_id}/release`; S1 `counts.left_out` filled.
- **Acceptance:** a held employee gets no payslip and appears once with `SALARY_HELD`; releasing before the calculation brings him back; held amounts are never lost. **Decided by claude-orch (2026-12-21):** releasing a hold pays the withheld net of
  every held month in the run of the release month, as a separate line per held month labelled with that month
  (not folded into the month's own pay); every hold / release audited.

### S8 — Summary by employment kind and more payment methods (claude-db → server → web). Migration in people.
- Needs people fields first: `employment_kind` (FULL_TIME / PART_TIME; legal definition UNVERIFIED → claude-research checks the official text before the migration) and `payment_method` (BANK / CASH / INTERNATIONAL_TRANSFER) per employee; WPS keeps skipping non-bank people with a reason. Then S1 gains `by_employment_kind` and the new methods.
- Coordinate with T-0204 (bank layouts) so the payment method is defined once.

### S9 — Exports: run summary PDF, GOSI file, Mudad layout, trial run (research → server → web).
- **Research first (claude-research, own card):** official layouts of the GOSI monthly contribution file and of the Mudad WPS upload (sources + access dates); until then both are UNVERIFIED and not built.
- **Run summary PDF:** Typst via `documents` (existing `payslip_pdf.rs` pattern), Arabic / English; `GET …/runs/{id}/summary/pdf`, right `payroll.run.export`.
- **Trial run:** `payroll_runs.is_trial boolean` — calculated and exported, never sent / locked, never paid, deletable; allowed only while the legal entity has no LOCKED run; payslips of a trial run are never shown to employees.
- Every export audited (who, which run, which format), no personal data in logs.

## Files / areas locked
- This card only: `ai-workspace/tasks/backlog/T-0244_payroll-parity.md`, one row in `ai-workspace/tasks/BOARD.md`.
- Each slice adds its own locks (listed above) when claude-orch dispatches it; `backend/migrations/` and
  `contracts/openapi.yaml` are serialized hot spots (PROTOCOL §3).

## Acceptance criteria (this card as a whole)
- [ ] S1–S4 built, reviewed and merged (each with its own acceptance list above and evidence in the Log).
- [ ] S5–S7 built or explicitly moved to their own cards by claude-orch.
- [ ] S8–S9 started only after their research / people dependencies are DONE.
- [ ] Every new tenant table has RLS + an isolation test; every money write is audited; payroll slices have Owner (or delegated claude-orch) sign-off.
- [ ] The private gap map row for payroll is updated in the private repo (claude-jisr / claude-research), not here.

## Evidence (filled by owner before moving to review/)
- S1 server (claude-backend, branch task/T-0244-s1-run-summary): `GET /v1/payroll/runs/{run_id}/summary`
  (`backend/crates/payroll/src/summary.rs`). Shape as built: `{run_id, month, status, totals: RunGroupTotals
  {fixed_pay, additions, gross, deductions, net, employer}, by_item: RunColumn[], by_payment_method:
  [{method, people, net}] (both methods always, fixed order), counts {included, left_out (0 until S7)},
  previous {run_id, month, included, totals} | null, change {gross, deductions, net, included, people_new,
  people_removed, people_changed} | null}`. `employer` (not `employer_contribution`) because the totals ARE the
  existing `RunGroupTotals` (no second type, no second sum).
- Reading rule (the approval request's rule, T-0206): `payroll.run.read` company-wide, or a party to the run's
  approval request (requester, whoever acted, whoever it waits for now) — then `breakdown_withheld: true` and only
  `run_id, month, status, totals, counts` (by_item / by_payment_method empty, previous / change null; claude-security
  on #594: an item or method held by few people shows one person's pay);
  anyone else 403, also for an unknown run (no probing); 404 unknown run for a payroll reader; tenant B → 404.
- Tests: `crates/payroll/tests/summary_db.rs` (3 DB tests: sums = payslips and stored run totals, by group / item /
  method; first run → previous null; DRAFT → 409 NOT_CALCULATED; previous = latest LOCKED, an unlocked later month
  skipped; change; isolation 404; manager / employee 403 until the request waits for the manager), unit test
  `summary::tests`, permission matrix row (HR). Contract lint clean; client regenerated.
- Local compile / test: not run (shared target lock held 30+ min). CI on PR #594 @83b19038: ci-gate, rust, contract,
  node, isolation green; `summary_db` 3/3 ok, `summary::tests` ok (run 50724967162).
- S1 web (claude-web, branch task/T-0244-s1-web): `web/src/modules/payroll/RunSummary.tsx` (new) on the run page, an
  on-demand section read with the generated client; totals + counts, items by group with people, payment methods,
  comparison with the previous locked run (arrows + words, people new / removed / changed) or "first run";
  `breakdown_withheld` → totals + counts only with a one-line note; states loading / 403 hidden / 404 / 409
  NOT_CALCULATED / error + retry / outdated. Mock `runSummaryOf` in `web/src/mocks/payrollHandlers.ts`; AR/EN
  `runSummary.*`. Locks used beyond the slice list (claude-web zone): `PayrollRunPage.tsx` (mount, 3 lines),
  `packages/i18n/locales/{ar,en}/payroll.json`, `runSummary.test.tsx`. Tests: runSummary 14 cases + freeNames,
  payRunTable, runSelection = 72/72; tsc clean; ESLint clean on changed files.
- S8 + S9a server (claude-backend, branch task/T-0244-s8-wps, PR #788, migration 0100, SQL hash `d1d4cd73f50cdad9`
  comments stripped): contracts `employment_kind` (PART_TIME only FIXED: CHECK + 400 PART_TIME_FIXED_ONLY, also when an
  update keeps PART_TIME), `work_days_per_week`, `eos_applies` (default false for part time, follows a kind change),
  `hours_warning` (warning only, from legal entity `usual_daily_hours`); legal entity `usual_daily_hours`,
  `bank_establishment_id`; employee `salary_destination` + sealed card number / foreign account (no blind index),
  BIC, bank name, `gosi_prior_periods`, registered GOSI wage, via `GET/PUT /v1/people/employees/{id}/payroll-details`
  (employee read / write rights; CASH 409 CASH_NOT_EXEMPT without the recorded exemption; audit = changed field names;
  bank-change notice). GOSI regime reads `gosi_prior_periods`. Summary `by_salary_destination` (4 + MISSING_ACCOUNT),
  `by_employment_kind`; payslip employee `salary_destination`. `wps.rs`: Saudi WPS layout (§3.1) replaces the UAE SIF;
  WAGES / SETTLEMENTS, AR / EN, value date (400 IN_THE_PAST), deterministic `file_reference`, `header_gaps`; skips CASH,
  MISSING_ACCOUNT, SPLIT_MISMATCH. `GET /v1/payroll/runs/{id}/mudad-check` (payroll.run.read). Contract + client updated.
- Tests (S8/S9a): unit tests in contracts, payroll_details, wps, mudad, gosi, summary, legal_entities;
  `crates/people/tests/payroll_details_db.rs` (2 DB tests); `crates/payroll/tests/payroll_db.rs` (Saudi file, Mudad,
  summary); permission matrix rows for the 3 routes. No local cargo (machine limit): CI on PR #788 is the build.

- S2 server (claude-backend, branch task/T-0244-s2-reopen, PR #776, migration 0097): `POST /v1/payroll/runs/{run_id}/reopen`
  (`backend/crates/payroll/src/reopen.rs`), body `{reason (10-500, trimmed), expected_reopen_count}` (the run's new
  `reopen_count`; named so instead of `expected_version` because payroll_runs has no version column and the count is what
  changes on each reopening). Right `payroll.run.reopen`, no default role (OWNER implicitly, as every right). 409 codes as the
  card plus `run` RUN_SETTLED_DEDUCTIONS (see the decision below). Audit `payroll.run.reopen`: before {status, locked_at,
  approval_request_id, net_total, reopen_count}, after {status, reason REOPENED_BY_HAND, written_reason, needs_recalculation,
  reopen_count, later_runs_to_calculate}. Later open runs (all legal entities, as corrections do) get needs_recalculation.
  Migration 0097: `reopen_count` / `reopened_at` + CHECKs, UPDATE grant app_user only, status trigger = 0037 + one way out of
  LOCKED with the same four checks; payments_tracked reset by the trigger; no new table. SQL sha256 (comments stripped)
  `f01beaff554ed3001c759e7926746c68028277c144d97378e2ce9f9de4436f48` (first version, APPROVED by claude-db, records #783).
- S2 review round (claude-db d776-1/2/5, claude-security s776-1/2/3/5), one push, 0097 edited in place, new SQL sha256
  (comments stripped) `c923c321ac3b03b94811dbb9ebf06431ee71b970e8cfe773d5e20adbb9f460b2`:
  d776-1 the trigger sets `reopened_at = now()`; d776-2 new tenant table `payroll_reopened_payslips` (insert-only copy of each
  locked payslip with the approval and lock it had, per `reopen_count`; RLS FORCE, isolation registry + FK probe,
  TENANT_TABLES 140) and `GET /v1/payroll/runs/{run_id}/reopened-payslips?reopen_count=n` (`payroll.run.read`);
  d776-5 / s776-2 `wps_exported_at` stamped by the WPS export (LOCKED -> LOCKED allows only that column), reopen after an
  export since the last reopening = 409 `acknowledge_bank_file` BANK_FILE_EXPORTED unless `acknowledge_bank_file: true`
  (audited `bank_file_acknowledged`); s776-1 the reopening locks every later run of the legal entity FOR UPDATE in month
  order before the checks, test = a sending that commits REVIEWED while the reopening waits -> 409 LATER_RUN_SENT;
  s776-3 the demo payroll officer does not get `payroll.run.reopen`; s776-5 tests: custom role with the right -> 200,
  whitespace reason -> 400. s776-4 (residual window) not changed.
- Decision taken in the build (for claude-orch): the lock confirms loan installments, penalties / refunds and custody charges
  for good and keeps no per-run record (custody and partial penalties even clear `payroll_run_id`), so a reopened run could not
  give them back exactly; a recalculation would then drop the loan line and pay it out. Such a run stays locked (409
  RUN_SETTLED_DEDUCTIONS; same line codes in the trigger, a unit test keeps both lists equal). Carried amounts still waiting for
  the run (open CARRIED place with home = this run) do not block; anything paid with it does.
- Tests: `crates/payroll/tests/reopen_db.rs` (6 DB tests), `reopen::tests` (2), permission matrix row (owner only; a run of a
  second legal entity locked in the fixture), permission catalog test (migration row = PermissionDef). Contract lint 0 problems;
  client regenerated with the repo generator. No local cargo; CI = the build (see the log).
- Locks used beyond the slice list: `payroll/src/reopen.rs` (new, instead of growing runs.rs past 2770 lines), `lib.rs`,
  `payroll/README.md`, struct literals in `month.rs`, `payslips.rs`, `payslip_pdf.rs`, `reports/src/handover.rs`,
  `packages/i18n/locales/{ar,en}/roles.json` (the web test needs a label for every catalog code).
- Not done in S2 server: web `ReopenRun.tsx` (claude-web). Employees who got PAYSLIP_AVAILABLE keep that notice; opening it
  answers 404 while the run is open (no "withdrawn" notice).
- S3 server (claude-backend, branch task/T-0244-s3-cell-right, migration 0099, SQL hash `d6952fbb09635d07`): right
  `payroll.run.edit_amounts` (name of this card; requires `payroll.run.read`, not scoped, sensitive; default HR_ADMIN
  (+ OWNER), as `payroll.run.manage`; template PayrollMaker includes it). Needs it: POST / PATCH / DELETE entries, `…/entries/bulk`,
  the four Excel steps, the files of an entry (change; open stays `payroll.run.read`), `GET /v1/payroll/entry-names`.
  `payroll.run.manage` keeps create / calculate / send / delete run / company names / corrections / payments. 0099: catalog
  row, `payroll.run.manage` description narrowed, every `role_permissions` row of manage gets a sibling edit_amounts grant
  with the same reach (all tenants, all roles; FORCE RLS lifted for the file's transaction only, 0033 pattern).
  Audit `source` (in `after`; a delete has `after = {source}`): `TABLE_CELL` / `ENTRY_LIST` from the optional query
  `?source=` of POST / PATCH / DELETE (left out = ENTRY_LIST), `BULK` for bulk, `EXCEL` for the file. Query, not a body
  field: the delete has no body, and the input structs stay as they are (no test literal churn). Library: `add_entry_from`
  / `update_entry_from` / `delete_entry_from` take the source; `add_entry` / `update_entry` / `delete_entry` = ENTRY_LIST.
- S3 tests: `crates/payroll/tests/edit_amounts_db.rs` (manage without edit_amounts: 403 on single (both places), bulk,
  change, delete, Excel begin, names, nothing written; still calculates and sends; edit_amounts without manage: writes,
  403 on calculate; audit (action, source) rows exactly; other company 404 on every write; migration from 0098: manage
  roles (default ASSIGNED, company role TEAM) get it with the same reach, a read-only role does not, FORCE back on);
  `entry_import_db.rs` (3 rows `source` EXCEL); permission matrix POST / PATCH / DELETE with `?source=` (roles unchanged:
  ADMINS); `catalog.rs` template test. Contract + client regenerated (node generator, junction, lint clean). Local
  compile / test: not run (no local cargo); CI is the build.
- S3 review adds (claude-orch on #775): s775-1 payslip correction store / cancel, difference consent, court decision
  create / end need `payroll.run.manage` AND `payroll.run.edit_amounts` (preview stays manage only; test
  `money_moving_payroll_writes_need_both_rights`); s775-3 `source` is documented as informational only, never used for
  authorization; s775-2 company names / name join stay on manage.
- S2 web (claude-web, branch task/T-0244-s2-web, PR #810): folder `web/src/modules/payroll/reopen/` instead of one
  `ReopenRun.tsx` (lazy chunks from `PayrollRunPage`): `ReopenRunDialog` (only LOCKED + `payroll.run.reopen`; reason 10-500
  trimmed code points; bank file: known from `wps_exported_at` after `reopened_at`, or 409 `acknowledge_bank_file`
  BANK_FILE_EXPORTED -> explicit checkbox, same reason sent again with `acknowledge_bank_file: true`, hint names the bank
  file), one ar + en sentence per refusal (`reopen.refused.*`, the four "stays locked" ones point to the payslip
  correction; RUN_SETTLED_DEDUCTIONS explains loan / penalty / custody / court-hold months, q776-4), `ReopenHistory`
  (count, last reopening, steps while open again, who / why from `GET /v1/audit/events` with `platform.audit.read`),
  `LockedVersionDialog` (read only, `reopened-payslips?reopen_count=n`, all pages, totals). Old approval progress hidden
  while reopened and not sent again (`reopenedSinceSent`). Body sends the run's `reopen_count` (q776-5).
  Mock `web/src/mocks/payrollReopenHandlers.ts` (reopen.rs checks in order); WPS mock stamps `wps_exported_at`.
  Tests `reopen/reopen.test.tsx` (12 incl. a 4-row refusal table), `reopen/reopenModel.test.ts` (6). No local npm; CI.
  Locks used (claude-web zone): `PayrollRunPage.tsx`, `payrollApi.ts`, `payrollTypes.ts`, `lib/permissions.tsx`,
  `mocks/payrollHandlers.ts`, `packages/i18n/locales/{ar,en}/payroll.json`, `web/AREA.md`.
- S5 server (claude-backend, branch task/T-0244-s5-month-order, PR #799, migration 0101): status SKIPPED (+ `skipped_at`,
  `skip_reason` 10-300); `POST /v1/payroll/runs/{run_id}/skip {reason}` / `.../unskip` (`payroll.run.manage`, audited
  `payroll.run.skip` / `payroll.run.unskip`); `POST /v1/payroll/runs` 409 `month` PREVIOUS_UNCLOSED (detail
  `previous_month:<YYYY-MM>` = its status), checked after the insert so a duplicate month still answers DUPLICATE; one advisory
  lock per legal entity for create / skip / unskip. Skip frees what a calculation held, deletes its payslips and calls the new
  public `loans::postpone_month` (after QA B1: each PENDING / ACTIVE loan of the month's people with a free installment due IN that
  month moves it and every later one + 1 month, others untouched; SHIFTED event of one month, schedule version + 1, LOAN_SHIFTED notice; no postpone limit / consent check).
  Unskip leaves installments moved (0036 forbids earlier moves). Trigger `payroll_runs_check_skip` (0101) + the 0020 trigger narrowed
  by a WHEN clause (function body untouched, so #776's 0097 body survives either merge order). SKIPPED months take no loan change
  (`time_locks::closed`). Tests: `crates/payroll/tests/month_order_db.rs` (3 DB tests), unit tests in `month_order` and `time_locks`;
  older DB tests that open a later month while an earlier one is open use a local `create_run` helper (raw insert on
  PREVIOUS_UNCLOSED / EARLIER_THAN_LATEST only). Minimal web compile fix (RunStatus + SKIPPED, badge, actions, AR/EN label) - the skip screen is claude-web's.
- u822-21 (claude-backend, branch task/T-0244-eos-full-time, migration 0106): a FULL_TIME contract always grants the
  end-of-service award (Labor Law Arts. 84 + 8, knowledge §14). `eos_applies=false` on FULL_TIME = 400 `eos_applies`
  EOS_REQUIRED_FULL_TIME on create (kind named or omitted), update (kind named or kept from the row, and PART_TIME -> FULL_TIME)
  and renewal (`renewal.eos_applies`); PART_TIME unchanged (default false, switchable). 0106: data fix (FULL_TIME false -> true,
  count raised as NOTICE, no audit pattern for migration fixes exists) then CHECK `contracts_full_time_eos_applies`.
  Tests: unit `contracts::a_full_time_contract_cannot_drop_the_award`, `contract_reviews::a_full_time_contract_renews_with_the_award`;
  DB `payroll_details_db::a_full_time_contract_always_grants_the_award` (400s, PART_TIME pass, CHECK 23514 insert + update) and
  `the_migration_gives_the_award_back_to_full_time_contracts` (run_to(105), void row, run -> true; part-time stays false).
  OpenAPI: description of `ContractInput.eos_applies` only; client regenerated (node generator); contract lint 0 problems.
  rustfmt --check clean; cargo not run locally (CI).
- S5 safeguards server (claude-backend, branch task/T-0244-s5-safeguards, migration 0105 given by claude-orch; decided by
  claude-orch 2026-12-27 from knowledge/payroll-exports-and-part-time.md §13: warn, never refuse). Skip calculates the month first:
  gross > 0 on any payslip needs `wages_paid_outside: true`, else 409 `wages_paid_outside` WAGES_DUE_CONFIRM (detail
  `wages_due_count:<n>`); the audit row keeps the flag, the count and item counts per kind, no amount. Response
  `PayrollRunSkipResult {run, released}`; `GET /v1/payroll/runs/{run_id}/skip-items` (open run: calculation rolled back; SKIPPED:
  stored rows) lists PENALTY / SUSPENSION / CUSTODY_CHARGE / ATTENDANCE_DIFFERENCE / LOAN_INSTALLMENT with totals and
  `next_run_note` SKIPPED_WAGE_NOT_ADDED; `POST .../skip-items/{item_id}/close {outcome SETTLED_OUTSIDE|CANCELLED, reason}`
  (`payroll.run.manage`, audited `payroll.skip_item.close`): penalty settled = `deducted_total` + the month's share (DEDUCTED with
  the skipped run when whole), cancelled = `waived_at` (0105); custody settled = deducted (RECOVERED when whole), cancelled = WAIVED
  (employee told); a calculated later run that holds it lets it go and is marked for recalculation; NOT_WAITING / IN_RUN /
  OBJECTION_OPEN / PAYROLL_BUSY. Attendance differences: listed, settled outside with the existing 0065 move (time.sheet.manage);
  a difference added to a skipped month now goes to the next run (`locked_months` counts SKIPPED). Loan installments: listed, moved
  as before. `PayrollRun.previous_month_skipped` (YYYY-MM) on the next run. Tests `crates/payroll/tests/skip_items_db.rs` (2),
  `month_order_db.rs` updated (skips confirm), unit tests in `skip_items`. Isolation registries + 3 FK probes. Web screen is claude-web's.
- S3 web (claude-web, branch task/T-0244-s3-web): `web/src/modules/payroll/editAmounts.test.tsx` 9/9 (TABLE_CELL from
  the cell and the row "+", ENTRY_LIST from the entries tab, manage-only = no add / Excel / cell edit + the one line +
  send still offered, amounts-only = add without send, 403 → missing-right sentence, court decision with both / either
  alone, `mayCorrect`, roles reach `notYet`). Local: `tsc -p web` 0 errors, `eslint src` 0, vitest payroll + roles +
  settings + components 46 files / 888 tests green after one text fix (sending.test `stops.who`), `packages/i18n` 32/32.
- S4 server (claude-backend, branch task/T-0244-s4-operations, migration 0102): table `async_operations` (jobs crate,
  `jobs::operations`: start / find / begin_attempt / succeed / fail / requeue), `payroll::run_operations` (start, read,
  `RunActionHandler` registered in `bins/worker` for `payroll.run.calculate|review|lock`, 5 attempts, backoff 10 s..2 min,
  15 min timeout). `POST …/calculate|review|lock` with `Prefer: respond-async` + uuid `Idempotency-Key` → 202 `AsyncOperation`
  + `Retry-After: 2`, `Location`, `Preference-Applied`; same key → same operation; another run / `accept_repeats` / person →
  422 `idempotency_key` IDEMPOTENCY_KEY_REUSED; `Prefer` without key → 400 `idempotency_key` REQUIRED, key without `Prefer` →
  400 `prefer` REQUIRED. `GET /v1/operations/{operation_id}` (own, or `payroll.run.read`; else 404). The job runs the same
  functions as the synchronous endpoints as the member who asked (rights re-checked; suspended → FAILED FORBIDDEN);
  PAYROLL_BUSY / 5xx → job retry; other refusals → FAILED with code + details; a lost worker after the commit → the next
  attempt reports the move made since the operation was asked (no second result). Synchronous form kept (web not moved).
  NOT in this PR: reopen (PR #776 not merged), payslips/pdf (open question: where the PDF bytes live), web polling.
  Tests: `crates/payroll/tests/run_operations_db.rs` (7), unit tests in `jobs/src/operations.rs`, `payroll/src/run_operations.rs`,
  `api/src/routes/operations.rs`, worker wiring test; db `TENANT_TABLES` (140) + platform seed; restore-drill seed.
  Local compile / test: not run (no local cargo, machine limit); rustfmt run on every changed Rust file; contract lint +
  client generation run (node). CI: see the PR.
- S5 web (claude-web, branch task/T-0244-s5-web, PR #831): `web/src/modules/payroll/skip/` (skip dialog with reason 10-300 and
  the hint that the skipped month's wage is not added to the next run, skipped block with taking the skip back, refusal sentences),
  the reason in the run list, the new-run EARLIER_THAN_LATEST / PREVIOUS_UNCLOSED sentences, mock `mocks/payrollSkipHandlers.ts`,
  tests `skip/skip.test.tsx` + `skip/skipModel.test.ts`; plus u810-8 (reopen refusal focus). CI green on 14cbbbc2 (node, e2e, guards). Not built: the
  "paid outside" confirmation and the released-items list (they wait for the server PR).

- S9 web (claude-web, branch task/T-0244-s9-web from main 00ec4225, contract + client taken from #821 @0c2685fa):
  `web/src/modules/payroll/trial/` — `trialModel.ts` (refusal of each code read from its own field, `trial_month:` detail,
  entities that ever locked), `TrialUi.tsx` (TRIAL badge on the run + list, run page note, refusal sentences with the way to
  the entity's runs), lazy `SummaryPdfButton.tsx` (AR / EN menu, `payroll.run.export`, calculated runs only, 403 / 409
  NOT_CALCULATED sentences). Runs list: «إنشاء مسير تجريبي» only for entities without a known locked run, 409
  LIVE_RUN_LOCKED → field sentence + entity hidden for the visit; DUPLICATE → «takes the month's place». Run page: no send /
  lock (no skip button exists yet) for a trial run + one line why; lock 409 TRIAL_RUN_EXISTS → sentence + trial month + link,
  confirm hidden; calculate 409 LIVE_RUN_LOCKED sentence; delete dialog trial wording. Mock `mocks/payrollTrialHandlers.ts`
  (first in the payroll handlers: create / calculate / review / skip / lock / summary PDF refusals as `trial.rs`).
  Tests `trial/trial.test.tsx` (model, list, run page, lock, calculate, send, mock, PDF). NOT run locally (machine rule).
  CI PR #829 @59581336 (run 52060440050): node green (trial.test 17/17, web 203 files / 3074 tests, budget entry 93.3 kB
  ≤ 101, start-up 449.7 kB ≤ 495); e2e, isolation, guards green; `contract` red = drift only (the two #821 routes are not on
  the server of main yet) → green after the rebase on #821.
- S9 web ux round (claude-ux comment 8112951441, CHANGES REQUESTED, records #834) + orch B1 update (#821 refuses every
  entry write on a trial run, 409 `status` TRIAL_RUN): a trial run is left out of every entry / move target list
  (`planEntryMonth` open runs, `laterMonths().open`; it still holds its month, `trial.entryWhy` when it is the newest run);
  run page: no entry forms / row "+" / bulk / Excel on a trial run (`mayEditAmounts` false) + `trial.noEntries`;
  `entryRefusalOf` → 'trial' mapped to `trial.noEntries` in add / bulk / edit / delete / move / Excel commit; mock refuses
  POST entries, bulk, Excel commit. `CurrentMonthCard` TRIAL badge + `trial.employeeCard`. u829-1..10 applied (copy,
  `trial.printNote`, RunSteps DRAFT/CALCULATED for a trial run, `trial.err.monthHeld`, `summaryPdf.denied`, aria-disabled PDF
  trigger, `trial.err.calcLocked`, TRIAL_RUN_EXISTS wording). Tests: entryMonth + laterMonths units, PayTab trial card +
  dialog, run page line, mock entry refusal, monthHeld. u829-11..16 → T-0116 (orch).
- S9 web after #821 merged (main 14d4f7b3): origin/main merged into #829 (conflicts with S5 web resolved: skip hidden on a
  trial run, `whyNoSend` names skip again, list keeps the skip reason beside the TRIAL badge); contract + client now equal
  to main (out of the diff, no regeneration needed). CI @9a6ba270 (run 52069054885): ci-gate green, node green
  (trial.test 19/19, web 3140 tests), e2e green; `contract` not triggered (no contract change left).

- S4 follow-ups server (claude-backend, branch task/T-0244-s4-followups, migration 0107 given by claude-orch; 0103-0106 open PRs,
  gapless check red until they merge): (1) queued reopen: `POST …/reopen` with `Prefer: respond-async` + uuid `Idempotency-Key`
  → 202 `AsyncOperation` (`payroll.run.reopen`); 403 / 400 `reason` LENGTH / 404 before anything is queued; the written reason
  goes to the audit entry `payroll.run.reopen_requested` (once, `jobs::operations::start_new` says `created`), the operation keeps
  `expected_reopen_count` + `acknowledge_bank_file` only; the worker runs the same `reopen` (`reopen_queued`) as the member who
  asked, every guard unchanged (STALE_VERSION, RUN_NOT_LOCKED, payments, corrections, later sent, settled deductions incl.
  SALARY_HELD, bank file); its audit entry names the operation (`reason_asked_with_operation`); `already_done` reads
  `reopened_at`. 0107 (1): `UPDATE (reopen_count, reopened_at) ON payroll_runs TO app_worker`. Without `Prefer`: unchanged.
  (2) queued payslip files: `POST …/payslips/pdf` with `Prefer` (no `employee_ids`, 400 NOT_ALLOWED) → 202
  (`payroll.run.payslip_files`, `payroll.run.read`, 409 NOT_CALCULATED at once); worker `PayslipFilesHandler`: one PDF per
  payslip (same layout as the single download) kept by the new `files::store_generated` (existing files store: tenant-key
  encryption, object storage, CLEAN with scanner `generated`, owner type `payroll_payslip_file`), recorded in the new tenant
  table `payroll_payslip_files` (0107 (2), RLS + FORCE, operation / employee / file FKs, `run_calculated_at`,
  `made_while_locked`, `owner_ref`); resumes on retry; RECALCULATED when the run is calculated again meanwhile; audited once
  `payroll.payslip.files_made`. `GET /v1/operations/{id}/files` (`listAsyncOperationFiles`, `payroll.run.read`, else 404);
  files open through the existing 10-minute per-membership link with the owner `PayslipFiles`: payroll reader → current file;
  employee → only his own current file of a LOCKED run made while locked, never a trial run; anyone else 404; any change
  403; recalculated → 409 RECALCULATED. `ExpireHandler` removes the files 7 days (`KEPT_DAYS`) after the operation was asked.
  Tests: `crates/payroll/tests/payslip_files_db.rs` (3), `crates/payroll/tests/reopen_db.rs` (+2 queued), unit tests in
  `run_operations.rs`, `payslip_files.rs`; db `TENANT_TABLES` (144) + platform seed; `tests/isolation` registry + 3 FK probes
  (new target AsyncOperation); restore-drill seed; worker wiring test. Local compile / test: not run (no local cargo, machine
  limit); rustfmt run on every changed Rust file; contract lint + client generation run (node). CI: see the PR.

### Evidence — S6 server (claude-backend, 2026-12-27, branch `task/T-0244-s6-attendance`) — WIP, CI not seen yet
- Built as the card's S6 says (review of the monthly sheet through an approval chain, as the pay gate). The dispatch brief
  listed pricing of late / early / absence minutes, the monthly late allowance and recalculation: those exist already
  (`payroll/src/attendance_month.rs`, `calc.rs` `LateRule`, 409 `ATTENDANCE_CHANGED`) and were not touched.
- Setting `time.sheet_review_by_chain` (boolean, default false; the card's name `attendance.review_by_chain` was changed to
  the `time.sheet_*` family). Request kind `attendance_review` (module `time`, not money, facts: month, legal entity names,
  employee_count; returned = final, a new confirmation sends a new request). Migration `0116_attendance_sheet_review.sql`,
  stripped sha256 `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3` (since 2026-12-28; the first version was `420f5924...`).
- Confirm with the setting on = version written + request sent in one transaction; `review_request_id` on the sheet and on
  the confirm answer. While it waits: days frozen, manual reopen 409 `month` IN_REVIEW, pay reads the sheet as not
  confirmed (`sheet::pay::versions_in_force`, `pay_month`, `confirmed_at`), so payroll needs no change: trial calculation,
  send 409 `ATTENDANCE_NOT_CONFIRMED`, after approval `ATTENDANCE_CHANGED` until calculated again.
- Decision job (`sheet/review.rs`, wired in the worker under the attendance decision job, which now also hears RETURNED):
  APPROVED = confirmed + employees told; RETURNED / REJECTED / CANCELLED = open again (history REOPENED with reason code
  `REVIEW_*`); if the run was sent meanwhile or a difference was settled, the sheet stays confirmed (audited).
- Tests written, NOT yet run (no local cargo; CI is the first run): `attendance/tests/sheet_review_db.rs` (4), kinds /
  money / request_names lists, `approvals_db.rs`, `permission_matrix.rs` fact check + `ops/builtin_request_facts.sql`,
  `money_types.rs`, worker wiring tests, tenancy settings lists, FK probe in `tests/isolation`.
- NOT done: (1) the payroll-level test "send refused until the chain approves" in `payroll/tests/sheet_pay_db.rs` (the
  mechanism is tested at the attendance boundary only); (2) the same gate in the final settlement (`eos/settlements.rs`):
  left out on purpose, it needs a decision: a sheet cannot be confirmed before its days are over (409 NOT_OVER), so a leaver
  in mid-month would wait for the month end, and companies with attendance source LIVE / NONE must not be blocked;
  (3) web: setting row, "in review" state of the sheet, labels of the new request kind and of the `REVIEW_*` reason codes
  (claude-web card needed; `packages/i18n` is not in the backend zone); (4) spec `ux/15` §8 does not list the new key yet.
- q864-3 and q864-7 do not belong to this slice (excuse figures and excuse limits); they stay in T-0116.

### Evidence — S6 server, first compile and tests (claude-backend, 2026-12-28, branch `task/T-0244-s6-attendance`)
- Merged `origin/main` (0112); AREA.md rows in number order; client regenerated (no diff). Migration 0116 unchanged in that
  step (changed later the same day, see the next evidence block).
- Compile errors fixed (2): `tenancy` `SETTINGS` length 76 -> 77 (main added a setting); `attendance/src/sheet/confirm.rs`
  `confirmed_notice` returned the count of `alerts::notify` where `()` was declared.
- Payroll-level tests added in `backend/crates/payroll/tests/sheet_pay_db.rs` (3): setting on (trial + 409
  `ATTENDANCE_NOT_CONFIRMED` while open, in review, returned, in review again; approved -> 409 `ATTENDANCE_CHANGED` ->
  calculated from version 2 -> sent); setting off (one confirmation, no request, sent); two-step chain (first step alone
  keeps the trial, the run goes through after the second step only). The decision job runs with the real
  `payroll::time_locks::LockedMonths`. No wrong-pay path found; no product code changed for these tests.
- Run locally (Postgres 17), one crate at a time: `cargo nextest run -p payroll --test sheet_pay_db` 25/25;
  `-p attendance` 263/263; `-p approvals` 79/79; `-p tenancy` 36/36; `-p worker` 7/7; workspace clippy (`--all-targets --all-features -D warnings`) clean; `cargo check --workspace --all-targets --locked` clean;
  `cargo fmt --all --check` clean; web `npm run typecheck --workspaces` and `npm run lint --workspaces` exit 0;
  `contracts/tools` generate: no diff.
- NOT run locally (disk limit of the machine, stopped under 12 GB free on claude-orch's rule): the rest of `-p payroll`,
  `-p reports`, db (incl. `bootstrap_master`), api (`permission_matrix`, `money_types`), the isolation suite,
  `contracts/tools` `npm run ci`. The full workspace suite was not run locally at all.

### Evidence — S6 server, CI isolation fixes (claude-backend, 2026-12-28)
- CI of `50c61e74` : backend tests green apart from the two expected gapless reds; the isolation job found two defects:
  (1) `sql7` FK probe: `app_worker` had no INSERT on `time_sheet_versions.review_request_id` (42501). 0116 edited in place:
  `GRANT INSERT (review_request_id) ... TO app_user, app_worker` (as the table's other INSERT columns in 0039; only the api
  code writes it). New stripped sha256 `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3` (claude-db signs this one).
  (2) static scan: `sheet/review.rs` `waiting` passed `if lock { LOCKED } else { READ }` to `sqlx::query_as`; now one
  `query_as` per branch, same behaviour. No other case of either pattern in the diff of the slice.
- Merged `origin/main` again (#880).
- Run locally after the fixes, one crate at a time: fmt clean; workspace clippy clean; isolation suite 38/38 with its fmt and
  clippy clean; `-p attendance` 263/263; `-p payroll --test sheet_pay_db` 25/25; `-p db` without `bootstrap_master` 108/110
  (the 2 reds are the expected gapless ones: `versions_are_a_gapless_sequence_from_one`,
  `migrate_runs_up_from_an_empty_database_and_is_idempotent`); `-p api --test permission_matrix --test money_types` 10/10;
  `-p reports` 72/72 (2 skipped by the suite); `npm --prefix contracts/tools run ci` exit 0; client regenerated, no diff.
  Not run locally: the full workspace suite, `bootstrap_master`, the other payroll test binaries (CI runs them).

### Evidence — S6 server, review answer (claude-backend, 2026-12-28) — written first without a build (compiled later: next block)
Review of PR #879 at `0d8c0b752`: changes requested, one blocker (a rejected or cancelled review could leave the sheet
confirmed for pay when a difference had been settled meanwhile). Written without a build slot; local commit only.
- Blocker: `sheet/differences.rs` `decide_difference` answers 409 `difference_id` IN_REVIEW while the sheet of the
  difference is in review, under the legal entity's lock (the lock the decision job takes too); `move_difference` has the
  same guard; the pay reader `sheet/pay.rs` `added_differences` leaves out a difference measured against a version in
  review. Other writers of `time_sheet_differences` (`reconcile.rs`, `confirm.rs` `open_again`) only open, change or
  void a waiting difference; payroll has no writer of its own.
- `sheet/review.rs` `apply`: only an approval confirms. A decision that is not an approval either opens the sheet or
  holds it (`ReviewApplied::Held`, audit status `NOT_APPROVED_HELD`): the mark `review_pending` stays, pay does not read
  the sheet, nobody is told it is confirmed. Held when the pay run was sent meanwhile (q879-1, done without SQL: the
  mark is `review_pending` itself) and when a settled difference is met all the same (error logged).
  `sheet/confirm.rs` `reopen`: 409 IN_REVIEW only while the request still waits (`approvals::requests::status_of`); a
  sheet whose request is decided is opened by hand under the usual rules (PAYROLL_SENT, DIFFERENCE_SETTLED).
- s879-1: `RequestKindDescriptor.needs_person` (true for `attendance_review` only); `approvals::money::needs_person`
  (money type, or the kind's own code) now decides the step rules when a chain is saved, created with the type,
  published, tried, at an automatic step and at a timeout. `is_money_type` is unchanged, so money types and pay facts
  behave as before. The field code stays `NOT_ALLOWED_FOR_MONEY` (no contract or web change; wording for the web card).
- Contract: text of `decideTimeSheetDifference` and `reopenTimeSheet` only; client regenerated.
- Tests written: `attendance/tests/sheet_review_db.rs` (+3, one rewritten: run sent then rejected never confirms and is
  opened by hand later; settling refused in review in three ways + reject; sender settles + cancels; a difference
  settled around the rule never confirms), `payroll/tests/sheet_pay_db.rs` (+1: cancelled review never lets the run
  through, the day is paid once), `approvals/tests/approvals_db.rs` (+1) and a unit test in `approvals/src/money.rs`.
- 0116 SQL not changed (signed `175f59b5...`).
- Open point for q879-1: a sheet held after a rejection while the run is sent AND later locked has no way out today
  (reopen answers PAYROLL_SENT; its differences answer IN_REVIEW). Before this change it counted as confirmed. Needs a
  product decision; d879-1 and q879-2 stay as their T-0116 rows.
- Waiting: the merge of main (after #881 and #876) with the `BUILTIN_FACTS` row in `approvals/src/fact_catalog.rs`
  (`month`, `legal_entity_name_ar`, `legal_entity_name_en`, `employee_count`, equal to `kind.condition_facts`), and the
  new descriptor field `needs_person: false` on any kind those PRs add (`resignation` will say `true` in its own PR).

### Evidence — S6 server, review answer compiled and tested (claude-backend, 2026-12-28) — local commit, not pushed
- Proof of the blocker, before the fix: with the changes of `sheet/differences.rs`, `sheet/pay.rs` and `sheet/review.rs`
  reverse-applied (tests kept), `cargo nextest run -p attendance --test sheet_review_db`: 3 passed, 4 failed.
  `a_difference_is_not_settled_while_its_sheet_is_in_review_and_a_reject_opens_it` and
  `the_sender_cannot_confirm_a_sheet_by_settling_a_difference_and_cancelling` fail because settling SUCCEEDS during the
  review (`unwrap_err` on `Ok`: status ADDED to 2026-12, and SETTLED_OUTSIDE); the two "held" tests fail because the
  mark is cleared (`review_request_id` None where the request was expected), which is the sheet read as confirmed.
  After restoring the fix: 7 of 7 pass.
- No red in the first build: nothing had to be fixed after compiling.
- Run, one cargo command at a time, 2 test threads: `cargo fmt --all --check` clean; workspace clippy
  (`--all-targets --all-features --locked -D warnings`) clean; `-p approvals` 81/81; `-p attendance` 266/266;
  `-p payroll --test sheet_pay_db` 26/26; `-p api --test permission_matrix --test money_types` 10/10; `-p worker` 7/7;
  `-p reports` 72/72 (2 skipped by the suite); `-p db` without `bootstrap_master` 108/110 (the two expected gapless reds);
  isolation suite 38/38 with its fmt and clippy clean; `npm --prefix contracts/tools run ci` exit 0.
  Not run locally: the full workspace suite, `bootstrap_master`, the other payroll test binaries.
- Decided by the area lead (2026-12-28): "only an approval confirms" stays, with no exception for a locked run.
- Row to add to T-0116 at the merge of main (the q879 rows live on main only, so adding it on this branch now would
  conflict): **q879-3 (claude-backend): a sheet held after a review that was not approved has no way out once the pay run
  of its month is locked.** Steps: source of pay is LIVE or NONE; setting `time.sheet_review_by_chain` on; HR confirms
  the sheet (request sent); the pay run of the month is sent, approved and locked while the request waits; the reviewer
  rejects (or returns, or the sender cancels). The decision job holds the sheet: version in force, `review_pending` true,
  request decided. From then on: reopen answers 409 `month` PAYROLL_SENT for good; `decide_difference` answers 409
  `difference_id` IN_REVIEW for every late day of that month; pay never reads the sheet as confirmed. Wanted: HR sends
  the SAME version for review again (a new request for the version in force, without reopening), and once it is approved
  the mark is cleared and its differences can be settled. Needs: a new request per version is refused today by the
  unique index `time_sheet_versions_review_request` (one request per version, written with the version, no UPDATE
  grant), so this needs SQL (a link table or a second column) and a claude-db sign-off.

### Evidence — S6 server, final head prepared (claude-backend, 2026-12-28) — local commits, not pushed
- Merged `origin/main` twice (it now has #868, #881, #883, #902, #908, #911) and #876's final head `5ece8b35` (0115).
  Conflicts kept both sides: AREA.md rows 0113, 0114, 0115, 0116 in number order; `builtin_request_facts.sql` (both
  SELECTs); `permission_matrix.rs` (both requests); `sheet_pay_db.rs` (both sets of tests); `SETTINGS` and
  `TENANT_TABLES` are slices since #911 (no count). Client regenerated: no diff.
- Added for the merge: `BUILTIN_FACTS` row `attendance_review` in `approvals/src/fact_catalog.rs` (month,
  legal_entity_name_ar, legal_entity_name_en, employee_count = the kind's `condition_facts`); `needs_person: false` on
  `resignation` (15 kinds, 15 fields); worker `wired_kinds` length 14 (13 + `resignation`, found by clippy).
- #902 (`payroll/src/attendance_difference.rs`, `runs.rs`): read, not only compiled. `due` still takes what
  `attendance::sheet::added_differences` gives (so the review filter comes first) and then asks whether the month has
  passed per pay group; the send gate (`attendance_month::gate`) is untouched; a difference is priced with the default
  day rules (30 days), so the amounts of the sheet tests are the same (200.00 a day, 70.83 for two hours).
- 0116 SQL unchanged: stripped sha256 `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3` recomputed.
- T-0116: row q879-3 added (a held sheet whose run is locked; needs a new migration); q879-1 and s879-1 marked done in #879.
- Run on the merged tree, one cargo command at a time, 2 test threads: fmt clean; workspace clippy clean; `-p approvals`
  89/89; `-p attendance` 283/283; `-p payroll --test sheet_pay_db --test calculation_settings_db --test carry_db --test
  pay_groups_db` 52/52; `-p eos` 89/89; `-p reports` 73/73 (2 skipped by the suite); `-p worker` 7/7; `-p db` without
  `bootstrap_master` 110/110 (gapless green now); `-p api --test permission_matrix --test money_types` 10/10; isolation
  suite 38/38 with its fmt and clippy clean; `npm --prefix contracts/tools run ci` exit 0; web typecheck exit 0.
  Not run locally: the full workspace suite, `bootstrap_master`, the other payroll and api test binaries.

### Evidence — S6 server, final head pushed (claude-backend, 2026-12-28)
- Merged `origin/main` three more times before the push (#876 as merged, #905, #914; then the people file-update slice
  with records; then web-only #929 with records). Only the notebook conflicted. Checked by reading after the first:
  15 kind literals / 15 `needs_person`; worker `wired_kinds` 14 of 14; `attendance_review` in `BUILTIN_FACTS`; no new
  counted array broke (clippy compiles every target). #905 `approvals::requests::cancel_by_module`: its only caller
  (`attendance/src/roster_requests.rs`) passes requests of short absences and overtime requests, and it ends a request
  through `engine::finish`, which publishes `request.cancelled`: a sheet review ended that way would be opened by the
  decision job, so it cannot leave a sheet in review.
- 0116 unchanged: `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3`. Client regenerated: no diff.
- Full ordered run on the tree with #876, #905, #914 (`d50d5faa3`): fmt clean; workspace clippy clean; `-p approvals`
  92/92; `-p attendance` 287/287; `-p eos` 89/89; `-p db` without `bootstrap_master` 110/110 (catalog and gapless
  included); `-p api --test permission_matrix --test money_types` 10/10; `-p payroll --test sheet_pay_db` 28/28;
  `-p worker` 7/7; isolation suite 38/38 with its fmt and clippy clean; contract ci exit 0; web typecheck exit 0.
- Repeated after the second merge (people crate, api routes, `permission_matrix.rs`, contract, web): fmt, workspace
  clippy, the two api tests 10/10, contract ci, web typecheck: all green. After the third merge (web and records only):
  web typecheck, green. NOT repeated after those two merges: approvals, attendance, eos, db, payroll, worker, isolation
  (none of their code changed). Never run locally: the full workspace suite, `bootstrap_master`.

## Log
- 2026-12-27 claude-backend: S7 hardening on branch task/T-0244-s7-hardening from main a4813b93, PR #842, migration 0108 (given
  by claude-orch; 0105-0107 open PRs, gapless red until they merge; stripped sha256 `5ed813f2...`; claude-db sign-off needed).
  T-0116 d779-10 (CHECK `payroll_salary_holds_release_to_month`, existing rows checked first, none changed), q827-2 (`blocked_by`
  = `SalaryHoldReleaseBlock` with `code` HELD_RUN_SENT / TOO_MANY_CORRECTIONS, HELD_RUN_SENT first as the release), q827-4
  (`PayrollExcludedPerson.held_amount` required nullable), q827-5 (`held_amount` = what this run kept; new `given_back` bool),
  q827-6 (holds_db: preview writes no audit row, STOP keeps a sent-not-locked month; + TOO_MANY_CORRECTIONS, given_back, 0108
  refusal), q827-7 (`holds::open_hold(.., lock)`). Client regenerated, web mock follows. Open for claude-web: dialog text for
  TOO_MANY_CORRECTIONS (today the HELD_RUN_SENT text shows for any `blocked_by`) and showing `given_back` on the exclusions row.
- 2026-12-27 claude-web: S7 web follow-ups on branch task/T-0244-s7-web-2 from main ca27fdee, PR #838 (T-0116 u811-16, u811-17).
  `ReleaseHoldDialog` reads `previewSalaryHoldRelease` per mode (old pay history + 36 payslip read removed): STOP `to_month` /
  `stops_from` / `kept` / `recalculate`; GIVE_BACK `given_back` + total, `paid_in` (null = next run once it exists), `recalculate`,
  `blocked_by` one line + confirm disabled (`FormDialog submitDisabled`). `held_amount` on the exclusions row and under the payslip
  net. MSW: preview + release share `fateOf`; `held_amount` on mock payslips / exclusions. Tests in holds.test.tsx,
  runExclusions.test.tsx, holdsModel.test.ts (ar keys hold Arabic letters). Nothing run locally; CI on the PR.
- 2026-12-27 claude-backend: S7 follow-ups on branch task/T-0244-s7-preview, PR #827, no migration (T-0116 u811-16, u811-17).
  `GET /v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release-preview?mode=STOP|GIVE_BACK` (read only, right
  payroll.run.manage, 404 / 403 OWN_PAYSLIP / 409 ALREADY_RELEASED as the release). The release loop and the preview share
  one rule `holds::fate` + `held_months` + `last_sent` (legal entity's last sent run). STOP: `to_month`, `stops_from`, `kept`,
  `recalculate`; GIVE_BACK: `given_back` (+ `given_back_total`, `paid_in` = first open run after them), `recalculate`,
  `blocked_by` (HELD_RUN_SENT month). `held_amount` (nullable) on `PayrollExcludedPerson` (always sent) and on `Payslip`
  (left out without a hold). Tests: holds_db.rs (both modes = what the release does, read-only checks, cross-tenant 404,
  held_amount), fate unit test, matrix row. Web (claude-web) can now replace the 36-payslip read in `ReleaseHoldDialog`.
- 2026-12-27 claude-web: S7 web on branch task/T-0244-s7-web from main 6e576c7c, PR #811 (CI: see PR). `web/src/modules/payroll/holds/`:
  run page `RunExclusions` (exclusions by reason in the server's order, count, ar + en explanation, link per person: SALARY_HELD →
  Pay tab, NO_CONTRACT / CONTRACT_ENDED → contracts, NET_ZERO / NET_NEGATIVE → payslip; hidden on 403 / 404 / NOT_CALCULATED / none);
  Pay tab `SalaryHoldsSection` (list under payroll.run.read; form under payroll.run.manage: reference, debt kind NAFAQA / OTHER with
  its cap line, from month, share % or monthly amount (one), reason 10–300); `ReleaseHoldDialog` (STOP default / GIVE_BACK with
  cancel reference; preview read from his payslips from `from_month`: stays held / given back / calculated again / blocked by a sent
  unlocked month; then the response's `given_back[]` and `recalculate[]`); a sentence for every hold / release / exclusions code
  (`holdsModel.ts`); SALARY_HOLD_LIMITED text names the debt-kind cap. Mock `mocks/salaryHoldsMock.ts` (holds.rs / exclusions.rs
  order and codes); summary `left_out` from it. Open: no preview endpoint on the server (the dialog reads pay history + payslips,
  at most 36 months), see PR questions.
- 2026-12-27 claude-backend: merged main (a2018b06, #776 / 0097) into #779, client regenerated. Reopen guard: a locked
  run with a SALARY_HELD line is refused (409 `run` RUN_SETTLED_DEDUCTIONS), in the service only (claude-orch OK; the DB
  trigger of 0097 gets it in a later migration, T-0116 row). Test in holds_db.rs. TENANT_TABLES 142.
- 2026-12-27 claude-backend (q779-B1, claude-orch decision): a month keeps the hold it was sent with. A plain release
  sets `to_month` = the last month of his legal entity whose run was sent / approved / locked (the month before
  `from_month` when none; open runs are row-locked first); the calculation and the exclusions apply a hold to month m
  when `from_month <= m` and it was not cancelled and (`released_at IS NULL` or `m <= to_month`). A cancelled release
  clears it for every month. Open runs after `to_month` are recalculated, those up to it keep the hold. 0098 stripped
  sha256 `e72d51d6a6215939627ed08ce968f6f5b5e8cd62e245ec15c2f59631abe3f723`. Reopen guard: after #776 merges.
- 2026-12-27 claude-backend (claude-orch decisions after d779, and claude-research PR #802, unverified, strict reading):
  **a plain release only stops the hold**; what sent or locked months kept is court / creditor money and stays kept.
  Release input `give_back` (default false) + `cancel_reference` (required with it, refused without; the court document
  that cancelled or annulled the order): only then are LOCKED months given back as corrections, and only then does a
  sent-not-locked month block (409 HELD_RUN_SENT). Open runs are recalculated in both cases. The cancel reference is
  stored on the hold (`cancel_reference`), NOT in the audit row (which says `order_cancelled: true`): court references
  are never in audit rows (0060 / 0098 rule). **Debt kind** (Enforcement Law 1447 H Art. 26(3)): `debt_kind` NAFAQA /
  OTHER required; the hold's room = min(Art. 93 room as before, half (NAFAQA) or a third (OTHER) of the wage due; the
  wage due is never above the gross, so this is the stricter base); SALARY_HOLD_LIMITED when cut. Over half of the wage
  due still needs a recorded court decision (orch: keep). 0098 edited in place, stripped sha256
  `3ef30fd9ef703a8fa9085b1aaeab2750afde0b1ca0e7282df9c33a20c8e63a18`. Web texts for SALARY_HELD /
  SALARY_HOLD_LIMITED added under a one-time zone extension; no web hold form yet, so no debt-kind label.
- 2026-12-27 claude-backend (later, d779 from claude-orch after claude-db approved #779 and qa started): **the hold now
  stores what the court document orders and keeps back only that part.** 0098 edited in place (not merged): `share_bp`
  1-10000 OR `month_amount` 1..1e11 halalas, exactly one (CHECK, as `payroll_court_decisions` of 0060; that table is a
  limit raise, not a deduction, so it is reused for its logic and type `deduction_limit::Allowance`, not as the store);
  d779-1 the exclusion→hold FK is (tenant_id, hold_id, employee_id) on a new UNIQUE (tenant_id, id, employee_id); d779-3
  the trigger sets `released_at = now()`. New stripped sha256 `b7fb441fb4805fb06a5a55359afe614813ebce837728508384aff78869c85889`
  (was 174ff7ca...). Calculation: a SALARY_HELD deduction line = min(order, the half of Art. 93 or a court decision less
  everything else taken, net) via `holds::withhold` (2 small edits in runs.rs); SALARY_HOLD_LIMITED when less than ordered
  fits; the rest is paid as usual (payment / WPS / carry refusals of the first version removed, back to main). Exclusion
  SALARY_HELD only when the hold kept the whole net. Release: open runs marked stale; each LOCKED month's kept part comes
  back as a payslip correction (0055, `corrections::give_back_held`, standing lines less the SALARY_HELD line, net
  difference = kept) that the next run pays once as CORRECTION_ADDED; response `given_back` / `recalculate` with amounts.
  SALARY_HELD is a never-calculated-again line in corrections (HR cannot type it, a data recalculation keeps it).
- 2026-12-27 claude-backend: S7 server on branch task/T-0244-s7-exclusions (migration 0098 reserved by claude-orch; 0097 =
  S2 reopen, in parallel, merges first). **Decided by claude-orch 2026-12-27 (legal, claude-research D15,
  knowledge/saudi-labor-rules.md §14 row 7c):** withholding a wage without a court instrument is a listed violation, so
  there is NO free "manual salary hold": option (a)+(c) = stored left-out people with typed reasons + exclusions endpoint +
  summary count, and the hold gated to one ground `COURT_ORDER` with the court document reference (DB CHECK, API enum).
  Built: `payroll::exclusions` (calculation writes one row per unpaid payslip: SALARY_HELD / NO_CONTRACT / CONTRACT_ENDED /
  NET_ZERO / NET_NEGATIVE, from month.rs's own helpers `ended_before` / `net_code` and wps `skip_reasons`; `GET
  /v1/payroll/runs/{run_id}/exclusions` grouped with counts; S1 `counts.left_out` filled), `payroll::holds` (list / hold /
  release under `payroll.run.manage`, OWN_PAYSLIP refused, audited with ids / months / reason_code only). A held payslip is
  still calculated (amount known), payment record / carry refused 409 SALARY_HELD, WPS skips SALARY_HELD; release: open
  held runs marked for recalculation, each LOCKED held month carried with the next salary by the 0063 path
  (`carry::carry_released`, one amount per month beside the net), or `due_now` when all later runs were sent; a held month
  REVIEWED/APPROVED blocks release (409 HELD_RUN_SENT). Deviations from the S7 text: reason names (see PR questions), the
  held employee keeps a payslip (needed so the money is known and carried), right = payroll.run.manage (not a new
  `payroll.salary.hold`).
- 2026-12-21 claude-backend: claimed S1; built the summary server side (no migration). Recorded claude-orch's S5 / S7
  decisions and the migration-number rule. `columns.rs` gained `columns_in` / `totals_in` (same code, inside a
  transaction) so the summary reuses the run's columns. Web part of S1 is for claude-web.
- 2026-12-21 claude-research: gap analysis from the private payroll-run notes (live round 22, read-only) and the private payroll understanding note, against main `8cb26c67` (backend payroll / eos / approvals / jobs / access crates, migrations 0020–0069, web `src/modules/payroll`, cards T-0121, T-0150, T-0185, T-0198, T-0201, T-0204, T-0205, T-0177). Docs only; nothing built or run. Point 9 decided under the claude-orch delegation: a dedicated, audited reopen right (S2).
- 2026-12-27 claude-backend: S2 server built (PR #776, migration 0097); a run whose lock settled loans, penalties or custody charges stays locked too (RUN_SETTLED_DEDUCTIONS). Web part for claude-web.
- 2026-12-27 claude-backend: S2 review round on #776 (d776-1/2/5, s776-1/2/3/5) in one push; 0097 edited in place (sha `c923c321ac3b03b9`); payslip copies table + bank file flag + later-run row locks.
- 2026-12-27 claude-backend: built S3 server (branch task/T-0244-s3-cell-right, migration 0099 reserved by claude-orch).
  Web part (send `?source=TABLE_CELL` from CellEntriesDialog, hide entry edits without `payroll.run.edit_amounts`) is for claude-web.
- 2026-12-27 claude-backend: built S8 + S9a server side (PR #788, migration 0100). Decisions taken in the build: the foreign account has its own sealed column (the IBAN stays Saudi-only); the destination is edited through its own `payroll-details` sub-resource; `[FILE-REF]` is derived (no new table); `[57-BANK]` empty for Saudi IBANs and `[BANK-ACC]` reported as a header gap; `eos_applies` is stored but the EOS crate does not read it yet. Open questions with a recommendation in the PR report to claude-orch.
- 2026-12-27 claude-backend: review adds on PR #788 (security #791, db #792 approved): s788-2 `Cache-Control: no-store` on payroll-details GET/PUT, WPS export and Mudad pre-check; s788-5 bank-name field documented as clear text (no numbers); d788-4 PART_TIME + INDEFINITE answers 400 `contract_type` PART_TIME_FIXED_ONLY on create, update and renewal (`renewal.contract_type`), with tests; d788-3 CASH without the recorded exemption = Mudad finding CASH_NOT_EXEMPT (ERROR) and month-check stop CASH_NOT_EXEMPT. 0100 SQL unchanged.
- 2026-12-27 claude-backend: S8 follow-ups (T-0116 s788-1, q788-1, q788-2), PR #818, branch task/T-0244-s8-followups, migration
  0103 (SQL hash `e4bf9763cfa8c015`, comments + blank lines stripped; 0101 #799 / 0102 #801 open → gapless red until they merge).
  s788-1: payroll-details GET/PUT return `iban_masked` / `payroll_card_number_masked` / `foreign_account_masked` (last 4);
  `POST …/payroll-details/reveal` {field} needs the new right `people.payroll_details.reveal` (no default role; `people.personal.read`
  is home/family data, so it did not fit) + `people.employee.read`, audited `people.employee.payroll_details.reveal` (field + recorded,
  never the value); no-store kept; PUT keeps an omitted sealed number while the destination stays its own (else a masked read could
  not be saved back). q788-1: `gosi_registered_basic/_housing/_commission` (total = their sum, DB CHECK + API codes), Mudad +20 % band on
  the GOSI basic, 50 % band on the total, old total-only rows → GOSI_WAGE_UNKNOWN for the +20 % band; the four §11.3 tests. q788-2:
  `PUT /v1/tenancy/legal-entities/{id}/payroll-iban` seals the 0008 columns (tenancy → secrets dependency), WPS `[BANK-ACC]` filled.
  s818-1 (security on #818): the employee record, drafts and pre-hire review show the IBAN masked; echoing the mask keeps it.
  s818-3: shared `kernel::iban` mod-97 helper. Orch decisions: reveal goes to HR admin by default (registry only, no migration;
  existing companies get it at the next `sync_system_roles`); identity numbers masking -> T-0116 q818-1.
- 2026-12-27 claude-backend: T-0116 q818-1 built (branch task/T-0244-identity-mask, no migration): national ID, iqama, passport and
  identity document numbers masked (last 4) on every read (record, answers, drafts, pre-hire review, list + file, PDF, documents),
  echo keep on every write (before the format check), audited reveal `POST …/identity-numbers/reveal` and
  `POST …/documents/{document_id}/reveal` with the reveal right of #818; search / duplicates on the blind index unchanged.
- 2026-12-27 claude-web: S2 web built (PR #810, branch task/T-0244-s2-web): reopen dialog, refusal sentences, reopen history, read-only locked versions.
- 2026-12-27 claude-web: built S8 + S9a web (branch task/T-0244-s8-web): payroll details form in the Pay tab (destination fields, GOSI wage, CASH_NOT_EXEMPT), contract employment kind / work days / EOS flag + hours warning + PART_TIME_FIXED_ONLY, legal entity `usual_daily_hours` + `bank_establishment_id`, bank file (WPS) dialog with options, header gaps and skipped people, Mudad pre-check by level, run summary by destination and kind; `WpsSkipReason` now the generated type; MSW mocks mirror the server rules. Nothing run locally (CI only).
- 2026-12-27 claude-backend: S9 server (without the GOSI file: knowledge/payroll-exports-and-part-time.md §12, no upload file exists) on branch task/T-0244-s9-summary-trial, migration 0104 (reserved by claude-orch; 0101-0103 open PRs, gapless red until they merge; stripped sha256 `2475329ab7f2ac8da4dc4c3307fef2df08b3d7de9199936b5e953b84f4fc552c`). **Summary PDF** `GET /v1/payroll/runs/{run_id}/summary/pdf` (right `payroll.run.export` reused, catalog description widened in 0104), Typst `summary.typ` via `documents`, AR / EN; content = `summary::build` (S1 + S8 groups) + left out per reason; audited `payroll.run.export_summary` {format PDF, language, status, is_trial}. **Trial run** `POST /v1/payroll/trial-runs` (`payroll.run.manage`; a separate route so the 43 `PayrollRunInput` literals in tests and the open S4 / S5 PRs stay untouched): `payroll_runs.is_trial`; never sent (409 `status` TRIAL_RUN), so never locked or paid; deletable (0058); only while no run of the legal entity was ever locked (LOCKED or reopened: 409 `legal_entity_id` LIVE_RUN_LOCKED at create and calculate); employees' own payslip reads exclude it; DB trigger `payroll_runs_check_trial`. **S5 rule (to build after #799 merges):** a trial run never counts for PREVIOUS_UNCLOSED / EARLIER_THAN_LATEST (neither as the earlier open run nor as the latest run), and creating a trial run is itself not blocked by them; test with a trial month before and after a live month. Web part (summary PDF button, trial run create + TRIAL badge) is for claude-web.
- 2026-12-27 claude-backend: S5 server built (PR #799, migration 0101 given by claude-orch). Open questions with recommendations in the
  PR / daily report (skip right, sheet and leave reading of a SKIPPED month, unskip and moved loans, other carried deductions).
- 2026-12-27 claude-backend: #799 QA round (comment 8109373033): B1 `postpone_month` moves only loans with a free installment due IN
  the skipped month (that one and every later one), so a later loan is untouched and skip / undo / skip never moves twice (DB tests);
  B2 reports `status_label` arm for SKIPPED; q799-2 409 `month` EARLIER_THAN_LATEST (detail `latest_month:<YYYY-MM>`) before the
  latest run, first run any month (DB test); q799-1 unskip keeps installments moved, the screen must say so (web issue);
  q799-3 not done: going through the service would need every older test to close its earlier months, which changes what they
  test; the raw-insert fallback stays, only on the two order codes. 0101 unchanged (sha `0e7841f09f5c232d`).
- 2026-12-27 claude-backend: #799 merged origin/main (0097, 0098 / #779); fixed E0063 (second `PayrollIds` literal from #776 missing
  `fresh_entity`) and payroll_db (create audit checked on October, the run the service made). #779 exclusions cascade on
  payslip delete, so skip clears them. 0101 unchanged (signed sha f2cea713...).
- 2026-12-27 claude-backend: u822-21 built (branch task/T-0244-eos-full-time, migration 0106 given by claude-orch): FULL_TIME
  refuses `eos_applies=false` (400 EOS_REQUIRED_FULL_TIME) + data fix + table CHECK. Web (disabled box + refusal sentence) is claude-web's (#822).
- 2026-12-27 claude-backend: S5 safeguards server built (branch task/T-0244-s5-safeguards, migration 0105, stripped sha
  `35635aef5c66aa27`). Gapless test red until 0102-0104 merge (expected). Web part (confirmation checkbox, released list, close
  dialog, next-run note) for claude-web.
- 2026-12-27 claude-backend: S5 safeguards = PR #828; CI green except the expected gapless pair (0103 / 0104 open); restore-drill
  seed got `payroll_skip_items` rows.
- 2026-12-27 claude-web: S3 web (branch task/T-0244-s3-web from main 7155b39f). `PERMISSION.payrollRunEditAmounts`.
  Run page: the table cell, the "+" in a row, the entries tab, the Excel file, half-moves and sending stops follow
  `payroll.run.edit_amounts`; calculate / send keep `payroll.run.manage`; a manager without the amounts right reads one
  line (`amountsRight.noRight`) instead of "nothing can be changed". The cell's entry list and the row's "+" send
  `?source=TABLE_CELL`; every other single write sends `ENTRY_LIST` (payrollApi default); bulk / Excel send nothing (the
  server sets BULK / EXCEL). Employee pay tab: add / delete / entry files on the amounts right, recalculate on manage.
  Both rights (s775-1): difference consent (run attendance block), court decision record / end (pay tab + sending stops),
  payslip correction link, close buttons and the store button of the correction page (disabled + reason without both);
  `correctionModel.mayCorrect`. A plain 403 on these writes shows the missing-right sentence (`SaveFailureMessage` /
  `FormDialog` prop `denied`; a 403 with details, e.g. OWN_PAYSLIP, keeps its own text). Roles: `payroll.run.edit_amounts`
  in `REACH_NOT_YET_CODES` (company-wide only on the server, as manage); its ar + en label was already there (#775).
  Mock role payroll_maker gets it. Tests: `payroll/editAmounts.test.tsx` (9); every payroll test that held manage holds
  edit_amounts too (the 0099 migration does the same for every role).
- 2026-12-27 claude-web: #816 claude-ux APPROVE (comment 8111001521); u816-1..5 applied with the review's exact ar + en:
  `amountsRight.noRight`, `closed.noRight`, `fix.refused.OWN_PAYSLIP`, roles label `payroll_run_edit_amounts` (orch: in
  #816), `UncalculatedBar` without manage → `bar.staleOther` / `bar.draftOther` (test in editAmounts.test.tsx, 10/10).
  u816-6..8 → T-0116 (orch).
- 2026-12-27 claude-backend: S4 server built (branch task/T-0244-s4-operations, migration 0102 given by claude-orch; 0097-0101
  open PRs, gapless check red until they merge). Reopen and payslips/pdf left for a follow-up (see Evidence). Touched outside
  the slice list, flagged: `web/src/modules/payroll/payrollApi.ts` (review typed as the 200 form so the web compiles with
  the 202 in the contract), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, db `tests/common/mod.rs`.
- 2026-12-27 claude-backend: S4 CI rounds on #801: secret-scan (a uuid string literal in a test, now built at runtime;
  history squashed), E0521, contract required fields, isolation registry b801-1, payroll_db worker-grant assertion,
  merge main (0097/0098). Reopen queued form not done: it needs worker grants and a decision on storing the reason.
- 2026-12-27 claude-backend (claude-qa review of #821, claude-orch decisions): B1 test fix (`&'static str`); merged main with S5 (#799). q821-1: `month_order::refuse_unclosed` ignores trial runs (`AND NOT is_trial` in the EARLIER_THAN_LATEST and PREVIOUS_UNCLOSED queries) and a trial run is never skipped (409 `status` TRIAL_RUN; the 0101 skip trigger still counts a later trial run as a later run, so a skip waits for its deletion). q821-2: no run is locked while a trial run of its legal entity exists, 409 `run` TRIAL_RUN_EXISTS (detail `trial_month:<YYYY-MM>`), in the service and in the 0104 trigger. q821-3: trial payslip PDFs and the Excel table say TRIAL. q821-6: Guards + Rollback in the AREA row. 0104 edited in place (not merged): stripped sha256 `e4bca8ee6b88266954244acbb6517b57148b90a5daaab7faeb95a33bfb5ba448` (was 2475329a...).
- 2026-12-27 claude-backend (#829 B1, question from the S9 web review): entries (`payroll_run_entries.run_id`) belong to the run and `run_delete` removes them with a trial run, so typed entries would be lost; everything a calculation holds (installments, penalties, custody charges, corrections) is released and paid by the next run. Guard added to #821: `runs::insert_entry` refuses entries on a trial run, 409 `status` TRIAL_RUN (one entry, bulk, Excel import), test in `trial_db`. No move endpoint targets an open run; carries come from LOCKED runs only, and no lock is possible while a trial run exists. 0104 unchanged (stripped sha256 e4bca8ee6b88266954244acbb6517b57148b90a5daaab7faeb95a33bfb5ba448).
- 2026-12-27 claude-backend: S5 follow-ups (q828-1/2/4/5/6/9) server written on task/T-0244-s5-followups (migration 0109,
  draft PR), stopped for the Owner's shutdown before tests and CI; the rest is in the daily report.
- 2026-12-27 claude-backend: S4 follow-ups (queued reopen, queued payslip files) built on task/T-0244-s4-followups, migration 0107
  (orch). Touched outside the slice list, flagged: `backend/crates/files/**` (`store_generated`, owner of the generated file
  rows), `tests/isolation/**`, db `tests/common/mod.rs`, restore-drill seed. Trial-run guard added after 0104 merged (s4f-1 done).
- 2026-12-27 claude-backend: S6 server written on `task/T-0244-s6-attendance` (migration 0116), pushed as a WIP draft PR
  before the move to another computer; CI not seen yet. See "Evidence — S6 server". Card stays ACTIVE.
- 2026-12-28 claude-backend: S6 server compiled for the first time (2 compile fixes), 3 payroll-level tests added, touched
  crates green locally; remaining checks stopped by the disk limit. See "Evidence — S6 server, first compile and tests".
- 2026-12-28 claude-backend: two isolation-job defects of S6 fixed (grant of `review_request_id` to `app_worker` in 0116,
  new sha256 `175f59b5...`; one `query_as` per branch in `sheet/review.rs`). See "Evidence — S6 server, CI isolation fixes".
- 2026-12-28 claude-backend: answer to the review of PR #879 written (blocker + s879-1 + q879-1), local commit, not
  compiled and not pushed (no build slot yet). See "Evidence — S6 server, review answer".
- 2026-12-28 claude-backend: review answer of PR #879 compiled and tested, all green apart from the two gapless reds;
  proof run before/after recorded; local commit, push waits for the merge of main after #881 and #876.
- 2026-12-28 claude-backend: final head of PR #879 prepared locally (main + #876 merged, fact catalogue row, checks
  green, gapless included); push waits for claude-orch's word.
- 2026-12-28 claude-backend: final head of PR #879 pushed (review answer + merges of main); waits for the review of the
  delta and CI. Card stays ACTIVE: S6 web, the final-settlement gate and q879-2 / q879-3 / d879-1 are open.
