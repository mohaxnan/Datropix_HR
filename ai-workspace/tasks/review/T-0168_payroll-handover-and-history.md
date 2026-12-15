# T-0168 — Payroll slice 1: deduction from the employee's file, handover sheet, previous salaries, names in Excel

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Payroll follow-up (Owner demo finding) |
| Deliverable | Spec `ai-workspace/specs/ux/14-payroll-handover-history.md`, built from start to finish |
| Role | claude-backend (B1, B2) → claude-web (W1, W2) |
| Owner | claude-backend (B1, B2) · claude-web (W1, W2) |
| Status | REVIEW — backend B1 + B2; the web parts W1, W2 are on `task/T-0168-web` |
| Priority | P0 |
| Depends on | T-0167 (DONE) · the Owner's yes and his two answers below |
| Reviewer | claude-qa (fast lane, one round) + claude-db (B1 migration) + claude-ux (area sign-off W1, W2) |
| Branch | task/T-0168-backend (B1 + B2, one PR) · task/T-0168-web (W1, W2) |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / — |

## Goal
The Owner adds a deduction from the employee's file and knows its name and month, prints a sheet that says exactly whom
he hands salaries to, and finds every locked month in the employee's file. Report Excel shows names, not codes.

## Owner questions (defaults are in the spec)
1. Sign the sheet only after the run is locked? **Recommended: yes** (approved but not locked = review copy, D5).
2. Add «ورقة لكل موظف», so people who sign do not see each other's salary? **Recommended: yes** (D6, §3.4).

## Scope
- In: spec 14 §2–§6, Arabic and English, desktop and phone.
- Out (do NOT do here): paid status, payment method, hold, returned transfers (slice 2); own type names, bulk entry,
  repeating deductions (slice 3); corrections, accounting entry, bank file; new employee screens (T-0159 W2).

## Parts (each one agent session, in this order)
| Part | Role | Build steps |
|------|------|-------------|
| B1 history + recalculation guard | claude-backend | 1. contract: G1, G2, G5 · 2. migration: `payroll_runs.needs_recalculation` with its column grant (number reserved by orch) · 3. `runs.rs`: raise it on entry add / delete of a CALCULATED run and when a refused lock reopens the run, clear it in `calculate_in`, refuse `review` with 409 `run: ENTRIES_CHANGED` · 4. `pay-history` service + route, locked totals · 5. `component_names` on the single-payslip reads · 6. a public `payroll::reporting` function for component names · 7. «الحسميات» in the payslip PDF · 8. tests, regenerate the client |
| B2 handover files + names in Excel | claude-backend | 1. contract: G3, G4 · 2. `reports/src/handover.rs` + `handover.typ` (repeated header, page n of m, review banner; per-employee pages only if question 2 = yes) · 3. total row and print setup in `xlsx.rs` · 4. names in the payroll report JSON and Excel, names in the information sheet · 5. audit event per file · 6. tests, regenerate the client |
| W1 employee's file + run page guard | claude-web | 1. extract `EntryDialog` (fixed employee, month choice, preview sentence, duplicate warning) · 2. pure function for the month rule §2.2 + tests · 3. open-month card, entries list, delete confirmation · 4. previous salaries with year total · 5. recalculation notice in the file and on the run page · 6. payslip page: «ملف الموظف», component names, PDF · 7. mocks answer like the server · 8. ar / en copy |
| W2 handover page | claude-web | 1. button on the run page · 2. page with the three choices, preview, totals · 3. both downloads with their states · 4. component names on the report screen, one word «الحسميات» · 5. mocks, copy, phone cards |

B2 starts after B1 is merged (both change the contract). W1 needs B1, W2 needs B2 and W1.

## Files / areas locked
- B1: backend/migrations/<next, reserved by orch>, backend/crates/payroll/**, backend/bins/api/src/routes/payroll.rs (+ me
  payslip route if its shape changes), contracts/openapi.yaml, packages/api-client/src/**
- B2: backend/crates/reports/**, backend/bins/api/src/routes (reports routes), contracts/openapi.yaml, packages/api-client/src/**
- Added while building: backend/crates/people/src/reporting.rs (department name), backend/crates/documents/src/lib.rs
  (PDF without tags), backend/crates/discipline/tests/employee_side_db.rs, backend/bins/api/src/bin/demo-seed-payroll-lock.rs,
  backend/bins/api/tests/permission_matrix.rs, backend/migrations/0037 + AREA.md (number reserved by orch)
- W1: web/src/modules/payroll/**, web/src/modules/people/EmployeeProfilePage.tsx (passes the legal entity to the tab),
  web/src/mocks/payrollHandlers.ts, packages/i18n/locales/{ar,en}/payroll.json
- W2: web/src/modules/payroll/**, web/src/modules/reports/**, web/src/mocks/{payrollHandlers,reportsHandlers}.ts,
  packages/i18n/locales/{ar,en}/{payroll,reports,me}.json

## Web evidence (W1, W2 — claude-web, 2026-12-15, branch task/T-0168-web)
Kept apart from the backend's Evidence, so the two PRs do not collide. The card file moves with the backend PR.
- Typecheck, eslint, i18n parity (30 tests), production build with the CSS and bundle guards: pass.
- Tests (one worker): payroll 111, reports 28, me 20, people 59, approvals 46, leave 27, loans 20: pass.
  On this busy machine two tests missed the 1-second wait in one run and passed when run again (previous salaries: its wait is
  now 5 s; `me.test.tsx` home page: unchanged). Five people / approvals tests passed only with a longer test timeout than 5 s.
- M1–M8 one test each, nothing typed lost on the 409, focus, states, refusals: `employeePay.test.tsx`, `entryMonth.test.ts`,
  `handover.test.tsx`. Tests use mocks written from the contract.
- NOT checked: a real browser (390 px is by CSS only), the real server, the printed file, the Owner's steps of spec §8.

### Different from the spec (web)
- Refused fields are 400, not 422 (contract). Texts printed only on the sheet (signature, page number) are not in the web copy.
- One year picker for the entered items and the previous salaries. The current-month section shows every run not locked.
- The run page form keeps its own title and «حفظ». After "the run closed before saving" the month is picked again by hand.
- Added texts: refusals for a closed run, at most 500 chosen, one page per employee, a year with no locked month.

## Acceptance criteria
- [ ] The Owner does spec §8 steps 1–12 on the demo with invented data and says it is done.
- [ ] Given a CALCULATED run, when an entry is added or deleted, then sending it for approval is refused with 409
      `ENTRIES_CHANGED` until it is recalculated; tests: add, delete, two overlapping transactions, after a refused lock.
- [ ] The dialog shows the month before saving in cases M1–M8 of §2.2 (one test each); nothing typed is lost on a 409.
- [ ] `pay-history`: entries + payslips of that employee only, total = sum of LOCKED months; tests: no permission → 403,
      another company's employee → 404 and no rows, year with no data, two legal entities in one year.
- [ ] Handover file refused before approval (409); approved = review copy without signature columns; locked = full sheet.
      The whole-run net equals the run's `net_total`; chosen people outside the run or the caller's reach → 422.
- [ ] A PDF with 60 invented employees attached: header on every page, «صفحة n من m», no split row, Arabic shaped right
      to left. A 1,000-row PDF stays under the 2 MB limit, with time and size noted; otherwise the limit is lowered.
- [ ] Excel of the sheet: same rows and totals as the PDF, numbers are numbers, prints on A4 with a repeated header.
- [ ] Payroll report Excel holds no raw component code except in the two cases of spec §5 (unknown old code; same name twice).
- [ ] No text or document says a salary was paid; no identity number, IBAN or HR note in any file or audit row.
- [ ] Loading, empty, error and no-permission states; 390 px without page scroll sideways; keyboard; ar / en parity.
- [ ] Contract, generated client, payroll README and T-0116 rows t167-1, t167-3 updated.

## Evidence (filled by owner before moving to review/)
Backend, 2026-12-15 (claude-backend). **Nothing was compiled or tested locally** (free memory 0.3-0.6 GB, rule: more
than 1 GB); CI compiles and runs the tests for the first time.
First CI run (b3654e90): clippy, contract, isolation, node and e2e passed; one test failed because it expected five audit
events for four files. The test was corrected.

Run locally:
- `cargo fmt --all --check`: clean. `contracts/tools`: `npm test` 21 passed, client generated and linted; `tsc --noEmit` on the client.
- Typst CLI 0.15.1 (the version in `Cargo.lock`), our layout and fonts, invented names, pages looked at: 60 people = 5 pages,
  210 KB, header and «صفحة n من m» on every page, no split row, total and boxes together with the last employee. Also 57, 1,
  30 review copy, 30 English, one page per employee. Sample: `ai-workspace/reports/screenshots/T-0168/handover-60-page1.png` … `page5.png`
  (page images: the repo guard refuses PDF files; made with the CLI from sample data, not by the running server).
- 1,000 rows: 585 KB without tags in 8.5-10 s on this busy machine (3.02 MB with tags, over the 2 MB limit).

Tests written (CI): payroll DB 6 (add / delete after calculation, two overlapping transactions, frozen run sent back,
migration backfill, pay history with 403 / 404 / two entities, component names); discipline: refused lock raises the flag;
reports DB 3 (409 before approval, review copy, locked sheet = the run's net, audit content; department, chosen people,
NOT_IN_RUN, other company; names in report and Excel); reports unit 6 + 1 run by hand (longest files) + xlsx 1 + payroll 1;
permission matrix 3 new routes.

Not covered by a test: "no split row" and "header on every page" (seen by eye), printing on paper.

### Different from the spec
- Validation errors are HTTP 400 `VALIDATION_FAILED` like every other endpoint, not 422.
- A review copy has no signature columns and also no three signature boxes.
- One page per employee: at most 300 pages in a file; above 300 rows / 100 pages the PDF has no accessibility tags.
- Migration 0037 marks every CALCULATED run (and a REVIEWED / APPROVED one with a newer entry): one «احتساب» click each.

## Log
- 2026-12-15 claude-ux: card created with spec 14. Code read on origin/main cf7bbbde; nothing built or run.
- 2026-12-15 claude-backend: B1 + B2 built, origin/main merged (T-0169 sick tiers kept); to REVIEW.
- 2026-12-15 claude-qa: PR #403 @ 4122359a APPROVE (fast lane, one round), merged to main with the noreply identity.
  Read by hand: run row lock taken first by add/delete entry, calculate, review, lock and the approval decision (one
  order, no deadlock); entries have no UPDATE grant (add/delete only); 0037 trigger + backfill safe; DB CHECK
  net = gross − deductions per payslip, sheet/history totals are plain sums of those; signatures only when LOCKED;
  history and sheet HR-only, tenant RLS + 404; calc.rs untouched (T-0169 kept). CI run 49631229720 green: the 9 new
  DB tests + sick-pay and ATTENDANCE_NOT_PRICED tests pass. Findings q403-1…6 in T-0116. Web part of the card
  (dialog, screens) and the Owner's §8 walk-through remain open. Review: reports/reviews/2026-12-15_claude-qa_PR403_T-0168.md.
- 2026-12-16 claude-qa: PR #406 (W1, W2) APPROVE (fast lane, one round) + one ar copy fix, merged to main with the
  noreply identity after main was merged in and CI re-ran. Contract/codes match the handlers; month said = month
  written; refusals keep the typed values; recalc notice; permissions; sheet totals = server. Findings q406-1…5 in
  T-0116. All code is on main; left: claude-ux area sign-off and the Owner's §8 walk-through.
  Review: reports/reviews/2026-12-16_claude-qa_PR406_T-0168-web.md.
