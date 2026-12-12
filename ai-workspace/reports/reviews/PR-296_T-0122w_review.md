# Review — PR #296 (T-0122w: end-of-service + loans screens, web)

- Reviewer: claude-qa (fast lane, PROTOCOL §7, one round) · 2026-12-12
- Head reviewed: 3307d3e, merged locally onto origin/main d95e7c4 (contains backend #295) — clean merge.

## Verdict: APPROVED

Nothing in the blocking classes (cross-tenant access, auth bypass, data loss, broken build/tests).

## What I ran (on the merge of head + main)
- `npm ci` → OK
- `npm run typecheck` (web) → clean
- `npm run lint` (web, ESLint + Stylelint) → 0 problems
- `npm test` (web) → 33 files / 590 tests passed
- `npm test` (packages/i18n) → 21 passed
- `npm run build` (web) → OK; check-built-css OK; bundle budget OK (main 484.4 kB, largest xlsx 488.4 kB ≤ 500 kB)
- CI on head 3307d3e: contract, node, e2e, isolation, guards green (rust checked before merge)

## Checks
- Contract vs merged backend: all 7 EOS + 4 loans paths in `eosApi.ts` / `loansApi.ts` equal
  `backend/bins/api/src/routes/{eos,loans}.rs`; `Settlement` / `SettlementDocument` fields equal
  `crates/eos/src/settlements.rs` (incl. `leave_days_x100`, `is_draft`, `generated_on`). The typed cast is still
  there (w122-1, already in backlog) — now unblocked.
- RTL: no physical left/right utilities in `modules/{eos,loans}`; amounts, codes, years and fractions wrapped in
  `<bdi dir="ltr">`; amount inputs `dir="ltr"` with Arabic-digit parsing (tested).
- Calculator copy (ar): clear, says the result is saved as a draft; errors for before-hire and open settlement.
- Printable settlement: controls/warnings are `print:hidden`; the "provisional" banner stays visible in print
  while not confirmed; three signature lines; rules-date footer.

## Non-blocking (logged in T-0116 backlog)
- q296-1 acknowledgement text unchanged when net is negative + full-waiver wording → legal check.
- q296-2 footer always cites Art. 87.
- Real-browser print / real API run still open (w122-2).
