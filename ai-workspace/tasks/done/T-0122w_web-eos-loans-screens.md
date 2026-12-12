# T-0122w — End-of-service + loans screens (web part of T-0122)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (end of service, loans) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE — claude-qa APPROVED (fast lane) 2026-12-12, PR #296 |
| Priority | P1 |
| Depends on | T-0122 backend (`/v1/eos/*`, `/v1/loans/*`, worktree `backend-t0122`, NOT pushed when this was built), T-0117 people, T-0118 leave (`/v1/leave/me`), T-0120w/T-0121w (UI helpers), T-0113 approvals |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional |
| File locks | `web/src/modules/{eos,loans}/**` (new), `web/src/mocks/{eosHandlers.ts,loansHandlers.ts (new),mockApiClient.ts}`, `web/src/app/{App.tsx,layout/NavLinks.tsx}`, `web/src/lib/permissions.tsx`, `web/AREA.md`, `packages/i18n/{locales/*/eos.json,locales/*/loans.json (new),locales/*/common.json,src/eos.ts,src/loans.ts (new),src/index.ts,package.json,test/i18n.test.ts}`, `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md` (append w122-*) |
| Created | 2026-12-12 (claude-web, on orch/Owner instruction "EOS + LOANS screens") |
| Started | 2026-12-12 (claude-web) |

## Goal
End-of-service and loans screens on the T-0122 API, Arabic RTL first: EOS calculator (employee, termination type,
last working day → breakdown by years with fractions, award share by article, leave encashment, loans deducted,
net), saved as a draft, sent for approval, printable Arabic A4 settlement; loans: request (amount, installments,
first month), my loans, HR list with outstanding balance, installment schedule, early settlement.

## Acceptance criteria
- [x] `/eos/new[?employee=]` calculator: employee (active), reason (8 types, each with its law hint), last working day,
      note; checks first (required, before hire date); the server calculates and saves a DRAFT → opens the settlement.
      409 OPEN_SETTLEMENT → "already has an open settlement" + link; 422 BEFORE_HIRE_DATE → field error. Denied
      without `eos.settlement.manage`.
- [x] `/eos/settlements/<id>`: status badge; actions while DRAFT (recalculate with optional new reason / last day,
      send for approval, cancel with confirm); PENDING_APPROVAL → link to the approval request; "provisional" banner
      until CONFIRMED. Breakdown: service (hire, last day, years/months/days + counted days), wage base, award per
      period (first 5 years / after — days, years with 3 decimals, rate), full award, share (none / ⅓ / ⅔ / full)
      with article, award due, leave encashment (days), loans deducted, installments already in payroll, NET (or
      "the employee still owes" when negative), warnings (screen only).
- [x] Printable settlement (A4, from `GET …/document`): employer, title, reference, date, employee + code, service,
      breakdown, note, acknowledgement text, three signature lines (employee / HR / finance), rules date footer.
      Print hides the shell, buttons and warnings (existing `@page A4` rule).
- [x] `/eos/settlements`: list with status filter (all / draft / waiting / confirmed / cancelled), employee, reason,
      last day, net; "New calculation".
- [x] `/loans/mine`: my loans (via `/v1/leave/me`), "Request a loan"; not-linked account → explanation.
- [x] Request dialog (self or on behalf): type (loan / salary advance), amount SAR (Arabic digits ok), installments
      (advance defaults to 1), first month (not past), note; live plan "N installments from … to …, each X, last Y";
      server codes mapped (TOO_MANY_FOR_PRINCIPAL, IN_THE_PAST, INACTIVE, NOT_LINKED, …).
- [x] `/loans/manage` (HR): every loan, status filter, employee + code, type, amount, N × installment, first month,
      status, repaid bar (+ % in text), outstanding, total outstanding row; "Loan for an employee".
- [x] `/loans/<id>`: summary (status + how completed, amount, plan, outstanding, repaid, note, completed on),
      installment schedule (month, amount, status, "in a calculated payroll run"), early settlement (HR, ACTIVE with
      scheduled installments) with the amount to pay; partial result (left in payroll) and NOTHING_TO_SETTLE handled.
- [x] Every screen: loading / empty / error (retry) / denied; ar + en (lazy `eos` + `loans` namespaces, parity +
      Arabic test); logical CSS + tokens only (lint); status = icon + text.
- [x] MSW mocks with the backend's paths, shapes and main rules (`vite --mode mock` + tests).

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- E1/L1 Contract: the backend had NOT pushed T-0122 (worktree `backend-t0122`, uncommitted). Started from a web draft,
  then ALIGNED to the worktree's Rust structs (`crates/eos/src/{settlements,rules}.rs`, `crates/loans/src/loans.rs`)
  and routes (`bins/api/src/routes/{eos,loans}.rs`) — read only. `eosApi.ts` / `loansApi.ts` use the SAME generated
  client through one typed cast until `contracts/openapi.yaml` has the blocks (backlog w122-1).
- E2 "Save as draft" = "Calculate": the backend has no unsaved preview; `POST /v1/eos/settlements` calculates and
  stores a DRAFT. The calculator says so ("saved as a draft for you to review") and opens the settlement page.
- E3 The settlement document follows the UI language (Arabic by default) — one layout for both languages.
- E4 Years with fractions = period days ÷ 365 with 3 decimals (default rules use 365-day years).
- E5 Article shown from the termination type on the web (ART_85 resignation, ART_87 force majeure, ART_80 dismissal,
  else ART_84); the server's fraction (`award_fraction`) is what is shown as the share.
- E6 Mock arithmetic mirrors the backend `calculate` (round half away from zero, wage base basic + housing, leave
  wage + other, /30) in `eosModel.calculateSettlement`, tested with exact halalas.
- L2 Installment plan preview = backend `schedule::plan` (equal, rounded down, last takes the remainder).
- L3 My loans = `GET /v1/loans?employee_id=<me>` with "me" from `/v1/leave/me` (no `/mine` endpoint).
- L4 No loan policy in the UI (backend has none): only the hard limits 1 SAR … 10 M SAR, 1–120 installments (w122-6).
- Nav: payroll group + "Loans" (`/loans/manage`) and "End of service" (`/eos/settlements`); requests group + "My
  loans" (`/loans/mine`). Main chunk 484.4 kB (≤ 500).

## Evidence (2026-12-12, worktree `.claude/worktrees/web-t0113b`, branch `task/T-0122-web-eos-loans` off main 514f7c0)
- `npm run typecheck -w @datropix/web` → clean. `npm run lint -w @datropix/web` → 0 problems (ESLint + Stylelint).
- `npm run build -w @datropix/web` → OK; check-built-css OK; bundle budget OK, main chunk 484.4 kB.
- `npm test -w @datropix/i18n` → 21 passed (new `eos` + `loans` lazy namespaces: key parity, Arabic in ar).
- `vitest run src/modules/eos src/modules/loans` → 33 passed: `eosModel.test.ts` 8 (days inclusive, calendar
  y/m/d, mul_div rounding, Art. 85 fractions, full calculation with exact halalas, negative net + warnings, display
  helpers, form) + `eos.test.tsx` 8 (validation + BEFORE_HIRE_DATE; Arabic save → draft → URL; second draft refused;
  denied; breakdown ⅔ + loan + net + recalculate with new reason → full + print + submit → approval link; cancel;
  negative net "owes"; confirmed read-only; list empty → rows → filter; 403) + `loansModel.test.ts` 7 (plan with
  remainder, limits, advance default, Arabic digits, helpers) + `loans.test.tsx` 10 (my loans row 50 % / 6,000.00;
  request with plan preview 428.57 / 428.58 → PENDING → opens; advance; not linked; empty; HR list + total + filter;
  on-behalf; 403; schedule + early settlement → COMPLETED; pending → approval link, approved read-only).
- Full web suite `vitest run --maxWorkers=3` → 33 files, 590 tests passed.
- NOT done: real-browser RTL / print check and a run against the real API (backend not pushed) — w122-2.

## Log
- 2026-12-12 claude-web: card created + claimed on orch/Owner instruction; worktree `.claude/worktrees/web-t0113b`
  (reused) → branch `task/T-0122-web-eos-loans` off origin/main. Built on a web draft, then aligned to the backend
  worktree once its routes appeared (uncommitted there). → REVIEW.
- 2026-12-12 claude-qa: fast-lane review of PR #296 at 3307d3e merged onto main d95e7c4 (#295 backend in):
  typecheck clean, lint 0, web 33 files / 590 passed, i18n 21 passed, build + CSS + budget OK (main 484.4 kB);
  paths + Settlement/Document fields match merged `routes/{eos,loans}.rs` + `crates/eos`. Nothing blocking →
  APPROVED; q296-1/2 to backlog. claude-ux sign-off optional per this card (fast lane). → DONE.
  Review: `ai-workspace/reports/reviews/PR-296_T-0122w_review.md`.
