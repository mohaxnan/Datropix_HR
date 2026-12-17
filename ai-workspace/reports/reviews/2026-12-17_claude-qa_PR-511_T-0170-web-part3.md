# Review — PR #511 T-0170 web part 3 (join two names, legal basis, hints in an open run)

Reviewer: claude-qa · 2026-12-17 · head f7eff1a3 · Verdict: **APPROVE** (fast lane), merged to main locally (noreply identity).

## Checked (by reading the diff against the contract; CI on the head green: node, e2e, contract, rust, isolation, ci-gate)
1. Preview comes from the server (`GET /company-entry-names/{code}/join?into=`); it says what moves, what stays, that no amount changes, and that the join cannot be undone; the confirm button is hidden until a preview is shown and sends the preview's `check`.
2. 409 with detail `CHANGED`: nothing is joined, the warning "تغيّر شيء…" shows and the preview is read again; a lost answer says "we do not know" and a retry is safe (server idempotent).
3. A joined name shows only "دُمج في «…»", no edit/stop/use-again buttons; it is no longer offered as a join target or for entries (mock follows `joined_into`).
4. Hints: grey text with an info icon, words start "للتأكد:", limit gaps carry amount, limit (Money halalas via `formatSar`) and the article (91/92); the summary says "تذكير فقط، ولا يوقف المسير"; nothing blocks saving or calculating.
5. After an entry change `showEntries` shows the change at once and rereads entries + hints quietly; an older answer is dropped (`entriesTurn`); no dialog key changes, so typed input stays.
6. Excel check: overtime minutes now from the server's `ready_overtime_minutes`.
7. Rights: `/payroll/names` → `payroll.run.manage` (routePermissions.ts); the server enforces the join and patch.
8. Arabic texts clear; plural forms for the summary present.

## Not blocking → T-0116 q511-1..4
Null amount/limit prints 0; no test for typed-input survival; idle fake Response in the join dialog; no local run.

## Not checked
No vitest/tsc/browser locally (low memory); real server with this web not tried.
