# T-0184 — What the Owner meets in the payroll demo (faults of the demo walk)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | spec 14 §8 walk, faults 1–11 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (#417 merged, b3493c73) |
| Priority | P1 |
| Depends on | — (must merge cleanly with T-0180, PR #412) |
| Reviewer | claude-qa |
| Branch | task/T-0184-demo-walk-fixes |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
The faults of `reports/reviews/2026-12-16_claude-qa_demo-walk-payroll.md` that the Owner would meet are gone:
first of all, a person who approves a payroll reads what he approves in words and riyals.

## Scope
- In: the nine points below (web + i18n only).
- Out (do NOT do here): server code, contract, migrations, demo data, `/time/sheet`, `web/src/modules/time/**`.

## Files / areas locked
- web/src/modules/approvals/** · web/src/modules/payroll/** (small changes, shared with T-0180)
- web/src/app/layout/NavLinks.tsx · web/src/modules/notifications/** · web/src/modules/leave/** · web/src/modules/me/**
- web/src/mocks/** · packages/i18n/locales/**
- web/src/lib/myPermissions.test.tsx · web/AREA.md

## Acceptance criteria
- [x] 1. Approval request page and inbox: the payroll run shows legal entity, month in words, employees, gross, deductions, net
      in riyals and a link for those who may open it; role names; every built-in type has labelled, formatted facts; an unknown
      fact is counted, never printed. One test per built-in type (`requestFacts.test.tsx`).
- [x] 2. `NO_ATTENDANCE_RECORDED`, `ATTENDANCE_PARTIAL`, `NET_NEGATIVE` and the run page notice as in T-0180, with its contract test.
- [x] 3. A refused "send for approval" is said under the buttons, takes the focus, and says what to do.
- [x] 4. Sending asks first (entity, month, employees, net, open warnings; cannot be edited afterwards).
- [x] 5. "This field is required" goes when the field changes: entry dialog, recurring allowance dialog, new run dialog.
- [x] 6. An employee-only user sees «الموافقات» when his inbox has a request (`GET /v1/approvals/inbox?limit=1`).
- [x] 7. Only an open run says "before sending"; «جديد هذا الشهر» only for who was hired in that month, «ليس في مسير الشهر
      السابق» for the others, nothing when there was no run last month.
- [x] 8. Phone: the net stands under the month (runs list) and under the employee (run table).
- [ ] 9. Wording: done for «الكيان النظامي», «الحسميات», `Default`, `PHONE` / `TRANSPORT` column, «2 يوم», missing notification
      sentences. Not done: «القسم» / «الإدارة» (decision below), and the server texts below.

## Needs the server (not touched here)
1. `payroll_run` request facts: add legal entity, gross and deductions. Today they come from the run, so an approver without
   `payroll.run.read` sees only month, employees and net, and the inbox row cannot name the entity.
2. "Return for changes" on a payroll run: the run stays REVIEWED and nobody can edit it. Either RETURNED puts the run back to
   CALCULATED like REJECTED does, or the decision is refused for this type. Worth doing before real use.
3. Texts: Excel / PDF files say «الكيان القانوني» (glossary: «الكيان النظامي»); the seeded path is named `Default`; handover
   file names are the same for every entity of a month; the "waiting for your decision" notice of a run names the sender as if
   it were his payroll.
4. The violation in a penalty request is a code. The page reads the name from the case, only for `discipline.violation.read`.

## Decision asked
- «القسم» (server files, approvals) or «الإدارة» (people, reports, leave, attendance screens): the glossary has no entry.

## Evidence
- Trial merge with `origin/task/T-0180-free-entry-name` (dfc6a230): two conflicts, both "this side is empty": take the T-0180 side.
  `PayrollRunPage.tsx` (two blocks: after `const noAttendance`, after its notice) and `payrollModel.test.ts` (one block after the
  warning test). Resolved that way, `tsc` is clean and payroll + requestFacts tests pass (158), `freeNames` included.
- `payroll.json` ar: `runs.subtitle` and one later line still say «المنشأة»: T-0180 changes the same lines.
- Tests, build and the look in Edge: see the daily report `2026-12-16_0300_claude-web_T-0184-demo-walk-fixes.md`.
- CI on 5041424b failed twice in "Pay tab > shows contract components…": a real fault of this branch, not timing. After a refused save
  `FormDialog` focuses the first invalid field one frame later; `useClearedErrors` had already cleared the field being typed in, so the
  focus jumped to the next field and the rest of the Arabic name went into the English name. Reproduced by delaying the frame (100 and
  200 ms: same error, same line). Fixed in `approvalsUi.tsx`: focus does not leave a field the person already moved to. New test in
  `payroll.test.tsx` fails without the fix. Approvals + payroll: 194 passed, tsc and eslint clean.

## Log
- 2026-12-16 claude-web: created, built, moved to review.
- 2026-12-16 claude-qa: fast-lane review APPROVE (no blocker), merged locally to main (b3493c73); findings q417-1..7 in T-0116;
  review `reports/reviews/2026-12-16_claude-qa_PR417_T-0184-demo-walk-fixes.md`. Point 9 rest + server points 1, 3, 4 stay open
  (point 1 and 2 now done on the server by T-0185 #418: the web must read the new facts, q417-3).
