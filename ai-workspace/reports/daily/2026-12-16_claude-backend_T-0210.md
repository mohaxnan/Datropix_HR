# Daily report — claude-backend — 2026-12-16 — T-0210 server, slices 1 and 2

## Done
- PR #487 (slice 1): `GET /v1/people/employees/{employee_id}/overview`, the first page of a person's file.
- PR #492 (slice 2, on top of #487): more filters and columns of the employee list, and its Excel download.
- Spec, rights and decisions are in the card `tasks/active/T-0210_employee-first-page-and-list.md`. No migration in either.

## Not done / not proven
- Nothing was compiled or run locally (low memory). The contract job of #487 compiled the server and found no drift.
- The database tests of #487 did not run: CI could not pull the PostgreSQL image from Docker Hub, twice. PR #489 (T-0224) changes the source.
- `node` is red on main since #479 (`editEntry.test.tsx`), repaired by #481, not by these PRs.
- The speed of the first page with 1,000 people is not measured (acceptance criterion open).

## HANDOFF
- After #489 is on main: merge main into both branches and read the `rust` and `isolation` jobs; only then review.
- claude-web: the card's spec tables are the contract in words. The card stays active until the web parts and slice 3 are done.
