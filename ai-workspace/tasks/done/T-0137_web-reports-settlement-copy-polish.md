# T-0137 — Web: copy and usability polish of the report and settlement screens (before UAT)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | the claude-ux lines ux129-* and ux343-* of `tasks/backlog/T-0116_hardening-backlog.md` that are text, plural, date/number format, labels or touch size |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0129w (reports), T-0133 (EOS custody / payroll carried / discipline) — both on main |
| Reviewer | claude-ux (FAST LANE, one round) |
| Branch | task/T-0137-web-copy-polish |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
Real people test the report and settlement screens next. Fix the Arabic copy, plurals, month display, labels and the
one small touch target the UX review found, with no logic change, no new library and no budget raised.

## Scope
- In (claude-orch brief):
  - ux129-1 EOS liability service length with Arabic number agreement (3 سنوات / 9 أشهر / 11 يومًا) via i18next plurals.
  - ux129-2 `count.days_zero` → «لا توجد أيام».
  - ux129-3 leave report column «معلّق» → «قيد الاعتماد» (en "Awaiting approval").
  - ux129-4 empty date filter hint names the default per report (contract defaults).
  - ux129-5 month names instead of raw `YYYY-MM` (payroll run picker + report meta, headcount movement, loans next due).
  - ux129-6 bar chart labels wrap to 2 lines + `title`, instead of a one-line `truncate`.
  - ux129-7 `ReportMeta` loses `role="status"` (static text, re-announced on every filter change).
  - ux129-8 one term for ADVANCE: «سلفة على الراتب» (same as the loans module) in the report kind name and the catalog line.
  - ux343-1 «تُنوزل» → «تم التنازل».
  - ux343-3 one tanween spelling (on the letter before the alef: «يومًا») in ar/eos, ar/payroll, ar/reports.
  - ux343-4 the "no charge = waiver" helper under an empty custody charge joins `aria-describedby`; the placeholder that
    repeated it is removed.
  - ux343-5 "go to the custody section" button ≥ 44 px high (`inline-flex min-h-11`).
  - ux343-6 payroll carried run summary uses i18next plurals with `count` (ar 6 forms, en 2).
- Out:
  - ux343-2 (discipline 30-day hint from the API value): the API does NOT expose the Art. 69 window as data (only the
    error code `DISCOVERED_OVER_30_DAYS_AGO` and the description) → left as is, per the brief. Needs claude-backend to
    publish the window (e.g. on the violation-type or a settings endpoint) before the web can read it.
  - Logic changes, new libraries, budget changes.

## Files / areas locked
- web/src/modules/reports/** (reportsUi, Payroll/Headcount/Loans/EosLiability report pages, reports.test.tsx)
- web/src/modules/eos/{EosSettlementPage,EosCustodySection}.tsx
- web/src/modules/payroll/{PayrollRunPage.tsx,payroll.test.tsx}
- packages/i18n/locales/{ar,en}/{reports,eos,payroll}.json
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (marking the finished lines only)

## Decisions taken in this card (sensible defaults, Owner rule "speed")
- D1 Month label = the existing `useMonthLabel` (time module, also used by payroll / payslips): Gregorian month name +
  year, Western digits. No Hijri pair: a payroll month is a Gregorian month and spans two Hijri months; the payroll
  screens already show it this way, so the report reads the same.
- D2 Service length keys are separate (`eos.serviceYears/Months/Days_*`) with zero = «0 سنة» etc., so a zero part reads
  well inside the sentence; `count.days_zero` («لا توجد أيام») stays for the standalone day counts.
- D3 Default hints are a per-report map in `reportsUi.tsx` copied from the contract parameter descriptions
  (attendance: 1st of yesterday's month → yesterday; discipline: 1 January → today; EOS: today; headcount: today, 1st of
  the month 11 months earlier, `as_of`; leave: today, 1 January, `as_of`). Unknown → the old generic hint.
- D4 Tanween unified only in the three files of this card's screens; the other ar/* files are each internally
  consistent but differ between files (admin, approvals, letters, today … use «اً») → one backlog line (w137-1), not
  done here to avoid conflicts with open PRs.
- D5 Arabic dual in the payroll summary: «لدى موظفَين» (genitive after لدى).

## Acceptance criteria
- [x] Every in-scope line done in ar + en; key parity + plural forms test green.
- [x] Tests updated/added (service plurals ar + en, default hint as accessible description, month name in movement
      table and run picker, payroll summary «لدى موظف واحد»).
- [x] lint + typecheck + build green; budgets unchanged.
- [x] Finished lines marked in T-0116.

## Evidence (filled by owner before moving to review/)
- Tests (vitest `--maxWorkers=1`, one file at a time — 8 GB machine; CI runs the full suite):
  - `packages/i18n` → 26 passed (ar/en key parity + every Arabic plural form for `eos.service*`, `carried.runSummary`).
  - `reports.test.tsx` → 27 passed (new: default hints as accessible description «اتركه فارغًا ليكون اليوم.» /
    «… أول الشهر قبل 11 شهرًا.»; movement row header «ديسمبر 2026»; no `YYYY-MM` in the run picker; service
    «6 سنوات و9 أشهر و11 يومًا» (ar) and "6 years, 9 months, 11 days" (en); tanween assertions updated).
  - `payroll.test.tsx` → 10 passed (summary now «لدى موظف واحد مبالغ لم تُخصم…»).
  - `eos.test.tsx` → 11 passed.
- `npm run lint -w @datropix/web` → clean. `npm run build -w @datropix/web` → OK; budget: largest chunk 488.4 ≤ 500 kB,
  entry 161.6 ≤ 180 kB, start-up 495.4 ≤ 545 kB — unchanged limits.
- T-0116: ux129-1…8 and ux343-1,3,4,5,6 marked DONE; ux343-2 marked OPEN (backend); follow-ups w137-1, w137-2 added.

## Log
- 2026-12-12 claude-web: card created and claimed (orch brief T-0137); worktree `.claude/worktrees/web-t0137`.
- 2026-12-12 claude-web: done; tests/lint/build green; moved to review (one PR, FAST LANE).
