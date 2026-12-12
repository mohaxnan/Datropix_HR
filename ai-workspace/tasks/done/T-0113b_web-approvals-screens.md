# T-0113b — Web: approvals screens (my requests, inbox, delegations, request types + approval chains)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113 approvals API (merged, PR #269); built on #266 (merged) |
| Reviewer | claude-qa (one round, FAST LANE PROTOCOL §7); area sign-off claude-ux |
| Branch | `task/T-0113b-web-approvals` |
| Worktree | `C:\dev\Datropix_HR\.claude\worktrees\web-t0113b` |
| File locks | `web/src/modules/approvals/**`, `web/src/mocks/approvalsHandlers.ts` + `mockApiClient.ts` (one line), `web/src/app/App.tsx` (routes), `web/src/app/layout/NavLinks.tsx` (nav), `web/src/lib/permissions.tsx` (codes), `packages/i18n/**` (approvals namespace + nav keys) |
| Created | 2026-12-11 (claude-web, on the Owner's direct written task via claude-orch) |

## Goal
Owner task 2026-12-11 (TASK B): approvals screens on the merged `/v1/approvals/*` API (T-0113):
"My requests" (submit, status + history timeline), "Approvals inbox" (approve / reject / return with
comment, delegation), admin pages for request types and approval chains (conditions, steps by person
or role). Arabic RTL first. One PR. UX source: `ai-workspace/specs/ux/05-approvals.md` (T-0039).

## Acceptance criteria
- [x] `/requests` My requests: open / closed filter, type · ref · submitted · status badge · current step; RETURNED rows carry "Edit and resubmit"; "New request" dialog (enabled types the user may submit, on-behalf subject picker when allowed, flat facts editor); server `NO_MATCHING_CHAIN` / `SUBMIT_MODE_NOT_ALLOWED` shown on the type field; paging ("show more")
- [x] `/requests/:id` detail: details + facts, approval-path stepper (`<ol>`, `aria-current="step"`, due date, overdue badge, current assignee), history timeline newest first (`<time datetime>`, actor / on-behalf / to, step + round, comment); actions: approve / return / reject (requester never sees them), cancel (confirm), resubmit (facts prefilled, new round); not-found and not-allowed look the same
- [x] `/approvals` inbox: waiting for me (oldest first), overdue filter, row buttons named per request ("Approve request #…"), approve with optional comment, reject / return need a reason, stale `activation` → conflict text, focus moves to the next row after a decision; "Decided" tab (`/history`); "Delegations" tab: list from/to me with state, delegate my approvals (person, optional type, date window ≤ 366 days), revoke
- [x] `/admin/request-types`: list (code, module/company, submitter, enabled), add (code immutable), edit (names, submit mode, enabled); denied state without `approvals.type.manage`
- [x] `/admin/request-types/:id`: chains by priority with condition sentence + steps; add / edit chain dialog: name, priority (new = top + 10), active, condition rows (field / operator / value, AND or OR), steps (direct manager L1–3 / department head / role / person, SLA days 0–90, on-timeout), move up / down (announced), delete; nested conditions from the API kept read-only; server field errors mapped (priority clash, `steps[i].*`)
- [x] Every screen: loading / empty / error / denied; ar + en (lazy `approvals` namespace, key parity + Arabic-script test); logical CSS + tokens (lint green)
- [x] MSW mock of the whole API (in-memory engine) for tests and `vite --mode mock`; synthetic data only

## Decisions (my defaults — Owner asked for speed)
1. **No names for memberships**: the approvals API carries membership ids only (names arrive with the identity directory, T-0096). UI shows "You" for the signed-in user, else "User #ABCD1234" (last 8 hex of the id — UUIDv7 ids share their first digits). Request "number" = same short ref (no request number in the API).
2. **Pickers** use `/v1/access/users` + `/v1/access/roles`. If refused (403 — `platform.user.read`), the picker becomes a text box for the reference / role code; the server still checks.
3. **Facts** = generic name/value rows (whole numbers → integers, `true`/`false` → booleans, else text; Arabic-Indic digits accepted). Module-specific forms come with each module (Phase 4).
4. **Decision buttons** show on any IN_APPROVAL request that is not mine; the server decides who may act (role pool, delegation) and its 403/409 is shown in the dialog.
5. **Chain priority** is a number field (new chain defaults above the others), not drag/↑↓ reordering of chains — swapping two active priorities needs two PUTs that would collide on the uniqueness rule. Steps DO have ↑/↓.
6. **Condition editor** handles one level (all AND / all OR) as the UX spec says; a deeper condition from the API is shown read-only and kept unless replaced.
7. Out of scope (per spec delta D1 / UX v1): request-type "Form" and "Test" tabs, bulk approve, mirrored (Jisr) requests, unsaved-changes guard, per-request delegate dialog (the API delegates by period, not by request).
8. Own `FormDialog` / `Badge` copies in the approvals module (the people ones load the people strings) — merge into `components/common` later (backlog line).

## Evidence — one run at the end, 2026-12-11
- `npm run typecheck --workspaces` → 0 errors
- `npm test --workspaces` → web 22 files **444 passed** (new: `approvalsForms.test.ts` 11, `approvals.test.tsx` 14); i18n 23 passed (incl. approvals ar/en parity + Arabic script); other packages 41 + 15 passed
- `npm run lint -w @datropix/web` → eslint + stylelint clean
- `npm run build -w @datropix/web` → main chunk 491.5 kB (≤ 500 kB budget; +2.3 kB for routes/nav); approvals pages are lazy chunks (`approvalsUi` 40 kB, `ApprovalsRoutePages` 22 kB)
- NOT run: real-browser pass (headless Edge) — screens covered by jsdom tests only; claude-ux sign-off welcome

## Follow-ups (→ T-0116 backlog)
- Show member names once the identity directory endpoint exists (T-0096); replace "User #…" refs.
- Move `FormDialog` / `Badge` into `components/common` (people + approvals share them); main chunk is at 491.5 / 500 kB.
- Bulk approve, request-type form/test tabs, mirrored requests (spec §6/§8) when the API supports them.
