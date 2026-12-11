# T-0121w — Payroll screens (web part of T-0121)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (payroll) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (one PR; the backend T-0121 PR carries the contract) |
| Priority | P1 |
| Depends on | T-0121 backend (`/v1/payroll/*`, worktree `backend-t0121`, not pushed when this was built), T-0117 people, T-0120w (time UI helpers), T-0113 approvals |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional |
| File locks | `web/src/modules/payroll/**` (new), `web/src/mocks/{payrollHandlers.ts (new),mockApiClient.ts}`, `web/src/app/{App.tsx,layout/NavLinks.tsx,layout/AppShell.tsx}`, `web/src/lib/{permissions.tsx,useAdminTranslation.ts (new)}`, `web/src/components/states/ApiFailureState.tsx`, `web/src/modules/people/{EmployeeProfilePage.tsx,JisrImportPage.tsx}`, `web/src/modules/{audit,company,settings,home}/*.tsx` (admin strings hook only), `web/src/styles/globals.css` (print rule), `packages/i18n/{locales/*/payroll.json (new),locales/*/common.json,locales/*/people.json,src/admin.ts (new),src/payroll.ts (new),src/index.ts,package.json,test/i18n.test.ts}` |
| Created | 2026-12-12 (claude-web, on orch/Owner instruction "PAYROLL screens") |
| Started | 2026-12-12 (claude-web) |

## Goal
Payroll screens on the `/v1/payroll/*` contract of T-0121, Arabic RTL first: pay components per employee (profile
tab), runs per legal entity + month, run detail (table per employee, filters, change vs previous month), actions by
status (calculate, review + send for approval, lock with confirm), one-off additions / deductions / overtime, payslip
(Arabic, A4 print), WPS file download. Money in SAR with 2 decimals from integer halalas.

## Acceptance criteria
- [x] Employee profile → new tab "Pay" (`الراتب ومكوناته`): contract components (basic, housing, other — edited in the
      Contract tab), recurring components (name ar/en, code, monthly SAR, from / until), add dialog (checks: code
      format + reserved system codes, amount ≤ 2 decimals, dates), delete with confirm, monthly total. Lazy chunk.
- [x] `/payroll/runs`: runs newest first, legal-entity filter (kept in `?entity=`), month filter, status badge
      (icon + text), employees, gross / net (SAR), warnings; "New run" dialog (entity + month, not a future month;
      409 / DUPLICATE → "already has a run for this month") → opens the new run.
- [x] `/payroll/runs/<id>`: stage line DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED; totals (employees, gross,
      deductions, net, employer GOSI) + net change vs the previous month; warnings count; actions by status AND
      permission: Calculate / Recalculate (DRAFT, CALCULATED), "Reviewed — send for approval" (CALCULATED; server
      does both in one step), REVIEWED → "waiting" + link to the approval request, Lock (APPROVED) behind a confirm
      dialog (final, corrections go to next month), WPS download (APPROVED / LOCKED) with records, total and the
      employees left out + reason.
- [x] Table per employee (every payslip page, 200 each): basic, allowances + additions, overtime, deductions,
      GOSI employee share, net, change vs previous month (signed SAR, "New this month"); changed rows highlighted
      (tint + the signed amount + sr-only "increase/decrease", never colour alone); filters: search name / code,
      "only changed", "only with warnings"; totals row; name → payslip.
- [x] Additions / deductions / overtime tab: list + add (employee, type, amount SAR or overtime `H` / `H:MM`,
      optional code, note) + delete while DRAFT / CALCULATED; "recalculate" reminder.
- [x] Payslip `/payroll/runs/<id>/payslips/<employee>`: entity, month, period, employee, code, paid days, GOSI
      scheme, earnings / deductions with quantities (days, hours) and GOSI rates, net, month facts (absent, late
      minutes, unpaid leave, overtime), employer share, warnings (screen only), "provisional" banner before approval;
      Print → A4 (`@page A4`, app shell + buttons hidden in print).
- [x] Every screen: loading / empty / error (retry) / denied (`ApiFailureState`); ar + en strings (lazy `payroll`
      namespace, key-parity + Arabic test); logical CSS + tokens only (lint).
- [x] MSW mock (`vite --mode mock` + tests) with the backend paths and the main rules.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- W1 Contract: the backend had not pushed T-0121 when this was built. Types in `payrollTypes.ts` mirror the Rust
  structs of `backend-t0121` (runs.rs, components.rs, payslips.rs, calc.rs, wps.rs) and the paths of its
  `routes/payroll.rs` (read, not edited). `payrollApi.ts` uses the SAME generated client instance through one
  typed cast (`DraftClient`) until `contracts/openapi.yaml` + `schema.d.ts` carry the payroll block; then the cast
  and `payrollTypes.ts` become `Schemas['…']` (small follow-up, backlog w121-1).
- W2 "Mark reviewed" and "send for approval" are ONE action: the backend `POST …/review` marks REVIEWED and opens the
  approval request in the same transaction (T-0121 card). The button says both.
- W3 Money: integer halalas end to end; `formatSar` splits riyals / halalas with integer arithmetic; `parseSar`
  parses the typed text (Arabic-Indic digits, `٫`, commas) without floating point; 2 decimals max.
- W4 Table columns from payslip lines: BASIC → basic; OVERTIME → overtime; GOSI_EMPLOYEE → GOSI; other DEDUCTION →
  deductions; every other EARNING (housing, other, recurring, additions) → "allowances and additions"; EMPLOYER lines
  only on the payslip and in totals.
- W5 "Changed" row = comparison `NEW` / `CHANGED` or a non-zero net difference.
- W6 Runs list has no server month filter (backend `RunFilter` = entity + status) → the month filter is client-side
  over the loaded pages.
- W7 Names come from one people page of 200 (same as w120-2); the payslip carries `employee_code` itself.
- W8 WPS file: `POST …/wps-file` returns JSON (`file_name`, `content`, …); the browser saves it (no URL with personal
  data, nothing cached); the screen shows only employee codes of the skipped (no IBAN / ID shown).
- W9 Shell bundle was at 499.6 / 500 kB → the `admin` strings (26 kB) became a lazy namespace (`useAdminTranslation`
  in the 9 admin files, like the other modules); the 7 shell strings it held (nav + save failure) moved to `common`.
  Main chunk now 481.3 kB.
- W10 Print: `@media print { @page { size: A4 } }` + `print:hidden` on side nav / top bar; payslip warnings never print.

## Evidence (2026-12-12, worktree `.claude/worktrees/web-t0113b`, branch `task/T-0121-web-payroll` = main 5a3dc45)
- `npm run typecheck -w @datropix/web` → clean. `npm run lint -w @datropix/web` → 0 problems.
- `npm run build -w @datropix/web` → OK; check-built-css OK; bundle budget: main chunk 481.3 kB (was 499.6);
  payroll chunks: PayrollRoutePage 25.0 kB, payrollUi 26.7 kB, PayTab 7.2 kB, PayrollRunsPage 5.2 kB.
- `npm test -w @datropix/i18n` → 19 passed (admin + payroll lazy namespaces: key parity, Arabic in ar).
- `npx vitest run src/modules/payroll` → 49 passed: `payrollModel.test.ts` 41 (money format / parse incl. Arabic
  digits and no-float cases, overtime hours, line → column grouping, status → actions, changed rows, entry and
  component validation, server errors, paths) + `payroll.test.tsx` 8 (runs list in Arabic; duplicate → new run →
  navigates; 403 denied; overtime entry → calculate → 5 rows + totals, +300.00 change, warnings, "only changed"
  filter; review → approval link → lock confirm → WPS download with skipped employee; read-only user sees no
  actions; payslip lines + GOSI rate + print; pay tab add (errors first) + delete).
- Full web suite `npx vitest run --maxWorkers=3` → 29 files, 557 tests passed (admin pages still pass with lazy strings).
- NOT done: real-browser RTL / print check and a run against the real API (backend not pushed yet) — backlog w121-2.

## Log
- 2026-12-12 claude-web: card created and claimed on orch/Owner instruction; worktree `.claude/worktrees/web-t0113b`
  (reused, merged branch) → branch `task/T-0121-web-payroll`. Built on the backend worktree's types + routes.
