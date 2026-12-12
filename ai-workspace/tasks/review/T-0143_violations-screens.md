# T-0143 — Violations screens: employee side and HR case page, objections, rule options, fines register

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Violations web (spec `ai-workspace/specs/ux/09-violations.md`) on the T-0142 API |
| Role | claude-web (main) · small backend follow-up §10.2 by claude-backend (can ride on T-0142 or a T-0143b) |
| Owner | claude-web |
| Status | REVIEW |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0142 (backend employee side, in build) merged; T-0146 for the settings section (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-ux (area sign-off of web) |
| Branch | task/T-0143-violations-screens (web, based on T-0142 contract commit 6b7fea66 + main merged) · task/T-0143b-violations-api-gaps (backend, if split) |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
Employees follow their own cases with clear rights and deadlines (statement, acknowledge, object, withdraw); HR works
each case on one page with stage, legal clocks, money status and timeline, answers objections, tunes the rule table,
and keeps the fines register and penalty sheet.

## Scope
- In: spec 09 §1–§9 screens and copy; §10.2 API gaps (decision deadline, charge limit, lighter penalty, list stage,
  summary counts, fines register, notes reveal audit, one setting).
- Out: attachments (T-0111), labour-court step, incident reports from managers (later card).

## Files / areas locked
- Web: web/src/modules/discipline/**, web/src/modules/me/** (violations pages), web/src/modules/people/** (penalty tab
  only), web/src/i18n/** keys `disc.*`, `me.disc.*`, `notif.violation_*`
- Backend (if split): backend/migrations/<next> (one column), backend/crates/discipline/**, backend/bins/api/**,
  contracts/openapi.yaml, packages/api-client/src/**
- Touched outside the list (needed to ship, all small and additive — reviewer please confirm): `web/src/app/App.tsx`
  (2 routes: `/discipline/objections`, prefix `/me/violations/`), `web/src/lib/permissions.tsx`
  (`disciplineObjectionDecide`), `web/src/mocks/{discipline,me}Handlers.ts` (T-0142 fields + new endpoints),
  `web/src/modules/notifications/notificationsModel.ts` (4 new kinds: link + fixed sentence),
  `packages/i18n/locales/{ar,en}/{discipline,me,notifications}.json`. The penalty tab lives in
  `discipline/ViolationsPages.tsx` (`EmployeeDisciplineTab`), so `people/**` was not touched.

## Acceptance criteria
- [x] Spec 09 §12 checks — web part covered where the contract allows; see the table in Evidence (3, 7, 8, 9 need T-0143b)
- [~] Employee pages at 390 px: layout reviewed in code (cards, full-width buttons, stepper one-liner, scroll regions,
  no fixed widths) — **not measured in a browser** (session had ~1 GB RAM: no dev server / Playwright). Arabic + English
  done; notifications carry no free text (fixed sentences); no export built.

## Decisions taken (fast lane, recorded here)
1. **Stage S1–S8 derived in web** (`caseModel.caseStage`) from the T-0142 fields until the API sends `stage` (D1 → T-0143b).
   One function, unit-tested; never sent back.
2. **Decision limit (A1) shown as a computed date** with the note "محسوب للعرض" — later of statement date / window
   end + 30 days. Not enforced by web; the legal block is backend (`DECISION_TOO_LATE`, T-0143b).
3. **Record stays a dialog (D2 not done)**, but gets the spec copy: notice of the statement window and a second
   explicit press («تأكيد التسجيل وإشعار الموظف») because facts are frozen. The window length is not readable yet, so the
   notice names the default (5 days); the case page shows the real `statement_due_on` right after saving.
4. **Cancel a case = cancel its approval request** (`POST /v1/approvals/requests/{id}/cancel` with the reason as
   `comment`) — the contract has no violation cancel call. Shown for S1/S2 to `discipline.violation.record`.
5. **Notes reveal is client-side** (collapsed + «عرض المحضر» button); the audit of the reveal needs `?include=notes` (D4 →
   T-0143b). Today the API still sends the notes with the case.
6. **Contract wins on text limits**: statement and objection 1–4000 (spec said 1–2000); answer reasons 1–2000.
7. **Needs-action chips**: "awaiting decision" counts company-wide `PENDING_APPROVAL` (not "mine"), objections/overdue
   from `/v1/discipline/objections` (403 → chip hidden); first page only → "50+" when more. `decision_soon` chip not built.
8. **Employee refund line** = `deducted_amount − effective_amount` after ACCEPTED/AMENDED (no `me` objection call →
   `refund_due` / `refunded_amount` not visible to him). HR side uses the objection's exact `refund_due`.
9. **Notification links**: VIOLATION_RECORDED / OBJECTION_DECIDED → `/me/violations/{entity_id}`; OBJECTION_SUBMITTED /
   OBJECTION_UNANSWERED → HR case `#objection` (assumes `entity_type = VIOLATION`, `entity_id` = violation id).
   OBJECTION_UNANSWERED also goes to the employee per the contract — he lands on the HR link → 404 page (see gaps).

## Spec ↔ contract differences (contract wins)
| Spec 09 | Contract (6b7fea66) | Web does |
|---------|---------------------|----------|
| Statement / objection text 1–2000 | `StatementInput.text`, `ObjectionInput.text` 1–4000 | 4000 |
| 409 `WINDOW_CLOSED` / `DEADLINE_PASSED` | 409 `objection_deadline: OBJECTION_DEADLINE_PASSED`; statement-window code not named | maps both by `details.code`, else generic "case moved on" + reload |
| 403 `OWN_OBJECTION_DECISION` / `RECORDER_CANNOT_DECIDE`, 409 already decided | not named in the contract | mapped by `code` or `details.code`; any 409 CONFLICT → "already answered" |
| Answer: 400 when amount not lower | 422 `NOT_REDUCED`, `NOT_ALLOWED`, `outcome: AMEND_NEEDS_MONEY_PENALTY` | mapped |
| Timeline row: time + actor (or «النظام») + outcome | `ViolationEvent {kind, at, outcome, text}` — **no actor** | time + event + outcome + text (expandable); no actor |
| Money "مجدول لشهر {month}" from payroll | `deduct_month` (first month it may be deducted) | uses `deduct_month` |
| `DeductionStatus` + ON_HOLD + refund fields | `ON_HOLD` added; refund only on `Objection` | chip + notes; employee refund computed (decision 8) |
| Objections queue row shows the violation type | `Objection` has `violation_id` only | shows employee, penalty amount, dates, status; type on the case page |
| Case "المسجِّل" (recorder) | not in `Violation` | not shown |
| Cancel the case | no endpoint | approval-request cancel (decision 4) |

## Not built (needs the API, listed — not dropped)
Backend asks (T-0143b / spec §10.2) → web follow-up after the contract lands:
- Lighter penalty at recording (§2 radio + reason, D3), `allows_lighter` per type + company switch (§6.1/§6.4) — no `penalty_override` / `allows_lighter`.
- Record as a full page `/discipline/violations/new` (D2) — kept the dialog (decision 3).
- List filters: stage (multi), type, entity, unit, period, money status (§1) — list API filters by status + employee only (both built).
- `GET /v1/discipline/summary` counts for the caller; «مهلة القرار قريبة» chip (§1).
- ⋮ menu: «سجل الغرامات» page `/discipline/fines-register` + CSV export (§6.2, D5); «تصدير القائمة (CSV)» (§1).
- `decision_due_on` from the API + 409 `DECISION_TOO_LATE` (A1; web shows a computed date).
- Notes reveal audit `?include=notes` (D4).
- Settings section «المخالفات والجزاءات» (§6.4) — belongs to T-0146 settings hub; `discipline.allow_lighter_penalty` setting missing.
- Rule table additions (§6.1): «يكفي التحقيق الشفهي» (computable, not built in this round), «تم التحقق القانوني» explicit button
  (today any save clears `needs_verification`), «يطبَّق على المخالفات الجديدة فقط» review dialog (the footnote says it).
- Approvals inbox (05): `disc.inbox.window_open` on the violation request + its Approve 409 text — approvals module is
  outside this card's locks; the text is shown on the case page instead. → follow-up card for approvals (check 2).
- Timeline actor (needs `actor` on `ViolationEvent`); objection list needs the violation type name.
- Employee: `GET /v1/me/violations/{id}/objection` (or refund fields on `MyViolation`) for an exact refund line.
- OBJECTION_UNANSWERED to the employee needs a way to tell his copy from HR's (e.g. a different `entity_type`) to link him to `/me/violations/{id}`.
- Print notice (§3 [A3]) is a browser print of a hidden A4 block (`print:block`); the app shell is not yet hidden in print.

## Evidence (filled by owner before moving to review/)
- Branch `task/T-0143-violations-screens` = 6b7fea66 (T-0142 contract) + a1e09609 (web) + merge of main 53ac630a + records.
- `npx tsc -p tsconfig.json` (web) → clean.
- `npx eslint --max-warnings=0` on every changed web file → clean.
- `npx vitest run src/modules/me/me.test.tsx src/modules/discipline src/modules/notifications/notifications.test.tsx --maxWorkers=1`
  → **5 files, 82 tests passed**. `src/modules/reports/reports.test.tsx` + `disciplineModel.test.ts` → 36 passed.
  `packages/i18n` `vitest run` → 27 passed (ar/en parity incl. Arabic plural keys).
- Not run locally (CI runs them): full web suite, `npm run build` + bundle budget, contract check.

| Spec 09 §12 check | Status | Test |
|---|---|---|
| 1 employee S1 + days left, statement, HR timeline | ✅ web | me.test "S1: shows my rights and the days left, takes my statement once…"; discipline.test "shows a pending case: stage S1…" |
| 2 Approve during window → `inbox.window_open`, Reject works | ◐ text on case page (S1); inbox needs approvals card | discipline.test "shows a pending case…" (window text) |
| 3 discovered 31 days blocked, 30 allowed | ✅ (existing T-0128 web check) | discipline.test "refuses a discovery date more than 30 days ago…" |
| 4 acknowledge (not agreement), one objection, day after deadline → too late | ✅ web (holiday skipping is server-side) | me.test "S3 → S4 → S5…", "a day after the deadline the server refuses…" |
| 5 recorder can't answer; other decider amends; employee sees reasons + refund | ✅ web | discipline.test "explains when the recorder tries to answer", "answers an overdue objection… 600.00 → 250.00"; me.test "after an amended answer…" (37.50) |
| 6 overdue «متأخر الرد» in queue (+ Today alert), never auto-decided | ✅ queue + case + chip; Today alert = backend kind, linked | discipline.test "Objections queue…", "shows stage + money per row and the «needs action» chips" |
| 7 lighter penalty | ✗ needs T-0143b | — |
| 8 fines register | ✗ needs T-0143b | — |
| 9 notes reveal audit; employee API never returns notes | ◐ reveal UI + employee view has no notes; audit needs T-0143b | discipline.test "…notes hidden until shown"; me.test S1 (no notes text) |
| 10 390 px, one primary action, ar+en, Hijri·Gregorian, 2 decimals + «ر.س», SR reads stage + countdown | ◐ built; 390 px not measured in a browser | me.test "one primary action" assertion; caseModel.test (14 unit tests) |

## Log
- 2026-12-12 claude-ux: card created with spec 09 (screens, controls, copy, API gaps, decisions D1–D7 for orch).
- 2026-12-12 claude-web: claimed; branch on 6b7fea66. Built employee list + case page, HR list/case/objections/penalty
  sheet, mocks, strings, tests. Main merged (no web conflicts). → review. Gaps above wait for T-0143b.
