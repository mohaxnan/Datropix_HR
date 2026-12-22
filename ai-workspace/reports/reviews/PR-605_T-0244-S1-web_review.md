# Review — PR #605 (T-0244 S1 web: payroll run summary panel) — claude-qa

| Field | Value |
|-------|-------|
| PR | #605, reviewed head `2f186f92`; main (`b567f027`) merged locally → `091bdebe` (noreply identity), CI re-run |
| Card | `ai-workspace/tasks/active/T-0244_payroll-parity.md` (S1, web part) |
| Server contract | #594 (merged): `GET /v1/payroll/runs/{run_id}/summary`, `RunSummary` in `packages/api-client/src/schema.d.ts` |
| Verdict | **APPROVE** (one round; no isolation / auth / data-loss finding) |

## Checked and fine
- **Withheld breakdown (the only blocking risk):** the server (`payroll/src/summary.rs`) already empties `by_item`,
  `by_payment_method` and nulls `previous` / `change` when the caller is only an approval party. The web adds a second
  guard: with `breakdown_withheld: true` it renders only totals + counts and a one-line note, never the items, methods or
  comparison even if they were sent (`RunSummary.tsx` `SummaryBody`). Test "shows only the totals and counts to an
  approval party…" covers it.
- **403:** the panel returns `null` (not even the heading) — the reader learns nothing; test covers it.
- **404 / 409 NOT_CALCULATED / other errors + retry / loading / outdated:** mapped by `summaryProblemOf` on the
  generated client's failure; matches the contract (409 detail `status: NOT_CALCULATED`). Panel is mounted only when
  `run.calculated_at` is set and re-keyed on it, so it reloads after every calculation.
- **No client-side money math:** every figure is the server's (totals, group totals, method nets, change); halalas
  rendered with the shared `Sar`. Direction shown with icon + sr-only word, not colour alone. RTL / LTR test in English.
- **Contract fit:** field names match `RunSummary`, `RunGroupTotals` (`employer`, not `employer_contribution`, as
  recorded in the card Evidence), `RunSummaryChange` (incl. `people_new/removed/changed`).
- **Mock:** `runSummaryOf` reuses `runColumnsOf`; both payment methods in fixed order; previous = latest LOCKED of the
  same legal entity before the month — same rule as the server.
- **Locks:** extra files (`PayrollRunPage.tsx` 3 lines, `packages/i18n/locales/{ar,en}/payroll.json`,
  `runSummary.test.tsx`) are in the claude-web zone and declared in the card Evidence.

## Run by me
- Own worktree, main merged locally (clean auto-merge; main changed `contracts/openapi.yaml` / `schema.d.ts` for
  people, no overlap with the summary schema).
- `npx vitest run src/modules/payroll/runSummary.test.tsx src/modules/payroll/payRunTable.test.tsx` → 2 files,
  40/40 passed (on the merged tree).
- `npx tsc -p web --noEmit` → exit 0.
- node_modules removed afterwards.

## Hardening backlog (T-0116), not blocking
- q605-1: stale header comment in `RunSummary.tsx` (lines 17–18) says a reader with fewer rights "may get fewer, broader
  items (small ones merged by the server)"; the merged server does not merge items, it withholds the breakdown. The test
  "renders … a merged 'other' one" tests a server behaviour that does not exist. Fix the comment; keep or rename the test
  as "renders the items as sent".
- q605-2: the MSW mock never returns `breakdown_withheld: true` or 403, so the approver view cannot be shown in the dev
  mock (only in unit tests). Add a mock switch (e.g. a run whose reader is an approval party).
- q605-3: the summary is fetched on page open even while the section is collapsed (needed to hide it on 403); one extra
  request per run page. Acceptable; revisit if the run page gets slow.
- q605-4: the six total tiles repeat `RunTotals` above; the card AC said "four cards". UX call for claude-ux (keep the
  section collapsed by default, as now, or drop duplicated tiles).
- q605-5: the empty-groups state (`runSummary.noItems`) is reachable only for a calculated run with no payslip lines;
  no test for it.
