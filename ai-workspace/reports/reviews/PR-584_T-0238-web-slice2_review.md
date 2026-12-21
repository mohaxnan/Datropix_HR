# Review — PR #584 (T-0238 web slice 2: company fields on add, 20-column cap, cached definitions) — claude-qa

- Head reviewed: `6262745b` (branch `task/T-0238-web-slice2`). The branch was 10 commits behind origin/main (`2bc6a78e`);
  reviewed on a local merge of main (`4db33b20`, no conflicts). One reviewer, one round. No Rust built (web only).
- Build proof (local, `.claude/worktrees/qa-pr584`, merged with main): `tsc -p web` clean; eslint clean on the touched files;
  `vitest run src/modules/people src/i18n src/modules/approvals` 449 tests — 444 green, 5 timeouts at the 5 s default in
  unrelated files (approvals, designer, peopleEdit, decisionPapers) under local load; re-run alone with `--testTimeout=30000`
  they pass, and CI `node` is green on the head. New `fieldsCreate.test.tsx` 10/10.
- CI on `6262745b`: all required jobs green (rust, node, e2e, contract, isolation …).
- Verdict: **CHANGES REQUESTED** — one blocker (tenant isolation in the new client cache). Not merged.

## Blocker
**B1 (isolation) — the definitions cache survives a company switch.** `fields/fieldDefinitions.ts` keys the cache by the
`ApiClient` only (`WeakMap<ApiClient, Cached>`, 5 min). The app has one client for its whole life (`app/providers.tsx`), and
`switchCompany` (`auth/authFlow.ts`) answers `SIGNED_IN` in place (no page load) when no re-login is needed. So after switching
from company A to company B, for up to 5 minutes, company B's employee list and add-employee form use **company A's field
definitions** (labels, options, categories, required flags).
Reproduced with a probe test (not committed): `cachedFieldDefinitions(client)` → A; `switchCompany(client,'b',…)` → `signed-in`;
`cachedFieldDefinitions(client)` → still A, no second GET.
Effects: A's configuration shown inside B; B's add-employee form demands A's required fields and then the values PUT fails
(field ids of another tenant) → the "values not saved" path; B's list sends A's ids as `custom_columns` → list refused.
The server stays the guard (no data of A is written to B), but the screen mixes tenants, which is the line we block on.
Fix (small): key the cache by the session's tenant (e.g. `${tenant_id}` inside the per-client entry, from `useSession`), or
call `forgetFieldDefinitions(client)` wherever the session changes (`signedIn` / `signedOut` in `auth/session.tsx` — outside
the people lock, so keying by tenant inside `fieldDefinitions.ts` is simpler). Add a test: read as A → switch → read as B gives B.

## Checked against the asks (all fine apart from B1)
1. Required fields on add (q577-2 / D3): `creationPlan` refuses an empty required field the creator may write before anything is
   sent; values go through the generated client (`fieldsApi.saveValues` → `PUT /v1/people/employees/{id}/custom-fields`,
   `expected_version: 0`). No hand-written fetch.
2. Server does not take values on create: said in the PR body and in code comments; `ai-workspace/tasks/active/T-0241_custom-fields-on-create.md`
   exists (claude-backend) with the contract, refusals, audit and ACs. Second-call failure → file opens on
   `?tab=fields&values=unsaved` with a warning (tested).
3. Personal fields: asked only when `mayWriteValues(category)`; required PERSONAL fields the creator may not write are only named
   ("filled by others"), not asked (tested FILE_ONLY vs HR).
4. 20-column cap (q577-1): `capFieldColumns` cuts older choices so shown = sent (tested, 25 → 20); picker shows the note and
   disables the other field boxes once 20 are shown, re-opens after hiding one (tested).
5. Cache invalidation on definition change (q577-3): create/update/remove/restore all go through `forgetting(...)`; failures are
   not kept; 5-min expiry (tested). Gap = B1 (tenant change).
6. AR/EN: new keys `fields.create.*`, `fields.list.columnsMax` present in both; no en-only/ar-only key apart from the usual Arabic
   plural forms.

## Non-blocking (to T-0116)
- q584-1 claude-web: another admin's definition change is seen only after ≤5 min (cache is per tab). The add form may then miss a
  new required field; T-0241 (server enforcement) closes it. Consider a shorter TTL or re-read on form open.
- q584-2 claude-web: the `?values=unsaved` warning comes from the URL, so a reload shows it again even after the values were
  saved. Drop the param after the first successful save.
- q584-3 claude-web: `ValueInput` is now exported from `EmployeeFieldsTab.tsx` and imported by `NewEmployeeFields.tsx`; move it to
  its own file when next touched.
- q584-4 claude-web: several older web tests sit near the 5 s default timeout on a loaded machine (approvals, designer,
  peopleEdit, decisionPapers); CI is green, but they flake locally.

## Delta re-check (same round, B1 only) — 2026-12-21
- Head `36b9137e`: `fieldDefinitions.ts` keeps each cached list with a scope `<tenant_id>|<membership_id>` taken from the
  signed-in session (`useOptionalSession`); a different scope never reads the entry, it replaces it; `useApiLoad` depends on the
  scope, so a switch re-reads. Two tests: scope A → B → A reads 3 times; add-employee form after a switch shows B's field, not A's.
  CI run 50724475894 on that head: typecheck green, `fieldsCreate.test.tsx` 12/12, node 143 files green. **B1 closed.**
- Verdict: **APPROVE** of `36b9137e` (CI fully green on it).
- NOT merged yet: main then gained #591 (docs only). `gh pr update-branch` made merge commit `3161ad5b` with the account's
  personal e-mail → `commit-identity` red. Replacing it needs a force-push (blocked in my session). Needs: reset the branch to
  `36b9137e`, merge origin/main with the noreply identity, push; then merge #584 once CI is green.
