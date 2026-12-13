# T-0160 — No automatic approval of money requests; designer follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 2 — HR core (approvals hardening) |
| Deliverable | T-0116 backlog s383-1, s383-3, s383-4, s383-6..9 (from the T-0147 review) |
| Role | claude-backend (+ the small web edits of this card) |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 (s383-1 is an Owner rule: money is confirmed by a person) |
| Depends on | T-0147 / T-0147w (merged, PR #383) |
| Reviewer | claude-security or claude-qa (fast lane, one round) — never the owner |
| Branch | task/T-0160-approvals-no-auto-money |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / 2026-12-13 |

## Goal
Payroll, loan, end-of-service and final-settlement requests never reach APPROVED by a timeout (save, publish
and run time), and the designer/request screens close the open T-0147 follow-ups.

## Scope
- In: approvals crate (money rule, dry run, on-behalf lookup order), api test over all built-in types, web
  approvals step editor / resubmit / designer load, the flaky `schedule.test.tsx` and its real cause.
- Out: migrations (0035 belongs to T-0148), s383-2 (facts audience), s383-5 (claude-db), the tasks / leave / eos /
  payroll / access / settings hub code.

## Files / areas locked
- backend/crates/approvals/**, backend/bins/api/tests/money_types.rs
- web/src/modules/approvals/**, web/src/mocks/approvalsHandlers.ts, packages/i18n/locales/*/approvals.json
- web/src/modules/time/SpecialCasesPage.tsx, web/src/modules/time/schedule.test.tsx
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (s383 lines only)

## Acceptance criteria
- [x] s383-1 Money types are listed in ONE place (`approvals::money`: codes `payroll_run`, `loan`,
      `eos_settlement` + their modules). Every built-in type must be classified there, else
      `ensure_builtin_type` refuses it (500 + log) — a new module cannot forget.
- [x] s383-1 Save: create/update chain, designer create (copy), built-in default path → 400
      `steps[i].on_timeout` / `steps[i].if_no_actor` = `NOT_ALLOWED_FOR_MONEY` for AUTO_APPROVE on any step and
      AUTO_SKIP / SKIP on the last step. Publish check: blocking error `NOT_ALLOWED_FOR_MONEY` on such a stored path.
- [x] s383-1 Run time: a stored path (saved before the rule) escalates instead (request stays IN_APPROVAL) and the
      job writes the audit row `approvals.request.timeout_held` (actor SYSTEM, codes only).
- [x] s383-1 Test over all built-in types (`bins/api/tests/money_types.rs`): all classified, the money set is
      exactly payroll/loans/eos, no default path breaks the rule, no stale list entry.
- [x] s383-1 Designer: the step editor hides AUTO_APPROVE (and AUTO_SKIP on the last step) for money types and says
      why in Arabic and English (paths tab + path dialog); a stored forbidden choice stays visible so the server names it.
- [x] s383-3 Dry run of a subject who is not eligible returns only `eligible = false` (no chain, steps, approvers,
      limit, answer errors). The designer's test tab (`use_draft`, `approvals.type.manage`) still sees the path.
- [x] s383-4 On-behalf subject (submit, picker, dry run): the right is checked first, then the lookup; an unknown
      person answers 403 like one out of reach.
- [x] s383-6 Step editor: «إذا لم يوجد معتمِد» ESCALATE / SKIP on every step but the last (a stored SKIP is kept on
      edit — before this the dialog silently dropped it).
- [x] s383-7 Resubmit of a RETURNED designer request: the form of its own version, prefilled, client + server answer
      errors on the fields; the corrected `answers` are sent.
- [x] s383-8 Designer loads GET one type (`getRequestType`), not the list; 404 → "type not found".
- [x] s383-9 Real cause of the random failure (see Log) fixed in the page, and the test waits for the focus.

## Decisions (sensible defaults, Owner: speed)
- Money = by code OR owning module (strict). Codes: `payroll_run`, `loan` (loans + advances), `eos_settlement`
  (end of service AND final settlement — one type). No separate final-settlement type exists today.
- AUTO_SKIP on a NON-last step of a money type stays allowed: a person still decides the last step.
- At run time a held timeout is an ESCALATE (next manager → HR admin → owner; at OWNER it stays) + audit row.
- Unknown on-behalf subject → 403 (not 400 NOT_FOUND) for everyone, also an ALL-scope admin (ids come from pickers).
- The web keeps a mirror of the money list only to hide choices; the server is the authority.
- No OpenAPI change: no schema type or description changed (the new codes are values of existing fields).

## Evidence (filled by owner before moving to review/)
- Local (low memory, `-j 1`): `cargo fmt --all -- --check` OK; `cargo check -p approvals --tests` OK;
  `cargo clippy -p approvals --tests -- -D warnings` OK; `cargo test -p approvals --lib` 25/25 (3 new money tests).
  Web: `tsc --noEmit` OK; eslint on the changed files OK; vitest `schedule.test.tsx` 18/18,
  `approvals.test.tsx` + `designer.test.tsx` + `approvalsForms.test.ts` + `formModel.test.ts` 46/46.
- Not run locally (no Docker / memory): DB tests (`designer_db.rs`), `bins/api/tests/money_types.rs` (needs the whole
  api build) → CI `ci-gate`.
- Tests added: `approvals::money` unit tests (3); `designer_db.rs::a_timeout_never_approves_a_money_request`
  (save refusals ×3, unclassified built-in refused, stored path → Escalated + IN_APPROVAL + 1 audit row);
  dry-run assertions in `audience_is_enforced_on_submit_on_behalf_and_in_the_picker`;
  `bins/api/tests/money_types.rs`; web `approvals.test.tsx` "never offers automatic approval on a money type…";
  `schedule.test.tsx` now waits for focus.
- Not tested: s383-4 has no DB test (the test org fake answers every id); the resubmit-with-answers dialog has no
  new web test (mock handler updated).

## Log
- 2026-12-13 claude-backend: claimed (orch brief), branch from origin/main c79d5368.
- 2026-12-13 claude-backend: s383-9 cause — after a refused save `SpecialCasesPage` focused
  `querySelector('[aria-invalid="true"], input[type="checkbox"]')` in a requestAnimationFrame. A selector LIST matches
  in document order, so it always picked the first checkbox (above the invalid textarea). When that frame landed
  while the test typed the reason, the remaining keys (a space toggles the checkbox) went to the checkbox → POST body
  mismatch, timing-dependent. Fix: focus the first `[aria-invalid]`, the checkbox only for the flags error; the test
  waits for the focus before the next step. No timeout raised, nothing skipped.
- 2026-12-13 claude-backend: card to review; PR pushed once.
- 2026-12-13 claude-security: APPROVE (fast lane, one round) @ 85e8d2af, ci-gate green. No path brings a money type
  to APPROVED without a person: timeout (AUTO_APPROVE anywhere / AUTO_SKIP last → ESCALATE + audit), no approver on
  the last step (engine always falls back to HR_ADMIN/OWNER), self/subject excluded from decide + delegate +
  escalate, race guarded (row FOR UPDATE + activation), empty path refused, every chain writer validated, code OR
  module match (a squatted code stays money). Dry run / on-behalf: no names or existence leak. Resubmit: requester +
  RETURNED enforced server-side. schedule.test: real cause (selector list) fixed. Backlog s388-1..4 in T-0116.
  Merged locally (noreply identity) on fresh origin/main 0f3e2a99. Report
  `reports/security/2026-12-13_2359_pr388-t0160-and-t0156-cache.md`. Card → done.
