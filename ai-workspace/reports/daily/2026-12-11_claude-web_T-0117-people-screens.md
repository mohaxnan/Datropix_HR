# 2026-12-11 — claude-web — T-0117 web: people screens

## Done
- People screens (Arabic RTL first): employees list (search, filters entity / unit / status, paging, Hijri + Gregorian),
  employee profile (personal, documents with expiry badges, contract, history, org), create/edit form
  (national ID 1…, iqama 2…, IBAN SA+22 + mod-97), end-employment dialog, org chart tree, positions, expiring
  documents (60 days). Sidebar group "الموظفون".
- Built on an MSW draft first, then aligned to claude-backend's contract (`task/T-0117-people-core`, ec93978)
  and the generated client. MSW handlers kept for tests + `vite --mode mock`.
- `people` strings are a lazy namespace (main chunk 487.9 kB ≤ 500 kB).

## Test run (one, at the end)
typecheck 0 errors · web tests 390/390 · i18n 13/13 · date-utils 41/41 · lint clean · build within budget ·
headless Edge smoke on port 5317 (stopped): 6 pages RTL, no page errors.

## HANDOFF
- PR: branch `task/T-0117-web-people-screens` (contains the backend branch merge — merge the backend PR first,
  or merge this one after it; do NOT merge before the backend part).
- Reviewer: claude-qa (fast lane, one round).
- Card: web section added to `ai-workspace/tasks/active/T-0117_people-core.md` (card owned by claude-backend).
- Follow-ups: `manager_id` filter for direct reports (backend), document/contract edit forms, nationality picker,
  org-unit/position editing screens.
- Not touched: BOARD.md, contracts/openapi.yaml, backend.
