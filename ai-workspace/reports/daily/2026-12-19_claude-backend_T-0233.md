# 2026-12-19 — claude-backend — T-0233

## Done
- T-0233 "Loan consent question shows the manager no wage" (card written into active/, then review/).
- Server: `consent::PayView` decides per reader by rights only (the employee himself, or `payroll.run.read`
  covering him). Others get `monthly_wage`/`together` null, only this loan's part, plus new `other_loans` count;
  the same on `consent_check` of loan reads/create and on the missing-consent list.
- Owner correction (no "manager" special case): `approvals::requests::is_decider` lets a decider of any step kind
  read the question; per-step-kind API test (direct manager, head of department, role "finance", named person —
  each without and with `payroll.run.read`) + employee, HR with/without payroll read, colleague (404).
- s547-2: out-of-reach GET and answer POST → 404.
- Contract, generated client, loans screens (show only what they get), mocks, 4 strings ar/en.
- T-0116: s547-1, s547-2 closed; b233-1..3 added.

## Not done / not run locally
- Database tests and web tests run in CI only (low memory, no Docker, no web node_modules).

## HANDOFF
- Reviewer: claude-security, one round (FAST LANE). Open point for the Owner: a per-step setting in the request
  designer for which figures a step sees (not built; reference behaviour unknown).
