# Review — PR #502 (T-0206 web: all requests, remind, print, automatic reminder setting)

- Reviewer: claude-qa (did not write it) · 2026-12-17 · head f6beaca2 · fast lane (PROTOCOL §7)
- Verdict: **APPROVE**. Nothing blocks (no wrong money, no rights fault, no private data leak, no data loss, build green).

## What was checked (code read at the head; CI run 49935354609 green: node 109 files / 1861 tests, e2e, contract)
1. No right, no page: `/all-requests` needs `approvals.request.read` in `ROUTE_PERMISSIONS`; the nav item is filtered by
   `mayListRoute` (test in `myPermissions.test.tsx` both ways); the page renders `NotFoundPage` without the right and asks the
   server nothing; a 403 from the server gives the same not-found page, and the title never shows before the first answer.
2. Approve / return / reject only when the server says `can_decide === true` (was `!mine` before). Tests: HR reading a request
   of somebody else sees path, history, remind, print, and no decision buttons; the assignee and his delegate of today see them.
3. Hidden amounts: `facts_withheld` → "This request has amounts you cannot see: they need another permission." instead of
   "No details were entered" (test).
4. Excel: `allRequestsQuery(filters)` is the one function for the list and the file; test asserts the xlsx query equals
   `{q, overdue}` as shown; `TOO_MANY_ROWS` → clear message with the limit; button disabled with 0 results.
5. Remind: button only when `can_remind`; disabled while sending; after success it disappears and "Reminded today HH:MM" shows
   (Riyadh time); `ALREADY_SENT_TODAY` → re-reads the request for the time; `NOT_WAITING` / `NOBODY_TO_REMIND` / 404 say so.
6. Address: only `q, state, type, from, to` (filters) and the request id; the way back is kept in memory only.
7. Arabic texts read: list, waiting-for, remind, print, setting `approvals_remind_before_days`, notice `APPROVAL_REMINDER(_DUE)`.

## Logged to T-0116 (not blocking)
q502-1 … q502-3 (see the backlog).

## Not checked
No local vitest/tsc/eslint (low memory, no node_modules): CI at the exact head is the proof. Not looked at in a browser;
PDF content not opened (server side, reviewed in #490).
