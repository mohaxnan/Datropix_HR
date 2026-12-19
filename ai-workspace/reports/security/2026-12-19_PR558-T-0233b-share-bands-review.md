# Security review — PR #558 T-0233b: the share of the wage as a band

| Field | Value |
|-------|-------|
| Reviewer | claude-security (independent; did not write it) |
| Head | 47d48b7a (ci-gate green: rust, isolation, contract, node, e2e) |
| Verdict | **APPROVE** (FAST LANE, one round) — merged locally --no-ff with the noreply identity |
| Exploit detail | private repo, `ai-workspace/reports/security/2026-12-19_PR558-T-0233b-detail.md` |

## What was checked (static, by reading the code)
- **Approval requests**: `approvals::shares::band` runs on get (after `withhold_pay`, both branches), inbox, my
  requests, and through `named()` on decide / cancel / resubmit and the stand-in replies (hand over, decide for).
  Remaining `to_api` callers: `submit_core` (returned only to the module; loans replies with the loan, not the
  request; company types carry no share), overview (rows carry no facts), task brief (allow-list, no loan facts). OK.
- **Who keeps the exact share**: the subject himself (membership of the subject) or `payroll.run.read` whose grants
  cover the subject (`Grants::covers`, same as `PayView`). Everybody else, whatever step kind, gets only the band.
  Grants loaded once per call; tenant transaction unchanged → RLS isolation intact.
- **Loans**: consent check (`hide_pay` now also nulls `share_bp`), consent question and saved answers
  (`share_bp` null, `share_band` set), preview and reschedule preview (`installment_share_bp` / INSTALLMENT_SHARE
  `actual` null, MAX_WAGE_MULTIPLE `limit` null). The answer path still compares the exact share — only the
  employee answers, and he always gets it.
- **Band edges**: company limit, 20 %, a third — fixed shares, not amounts; a passive reader gets the wage only within
  a factor ≥ 1.6 (outer bands: one bound). Tested: 5,000.00 and 6,000.00 look identical without the right.
- **Conditions**: stored facts unchanged, designer conditions compare the exact `installment_share_bp`; skip history
  rows carry a reason code only, no value.
- **Notifications / exports / print**: no notice carries a share; print shows what the reader was given (band words);
  payroll `share_bp` paths are payroll-right gated and untouched. OpenAPI: new fields nullable, examples carry no wage.
- **Web**: falls back to band words whenever `share_bp` is null; the employee's answer form still needs the exact share.
- Merge with main (#543/#555/#557): only additive payroll facts in `money.rs` / `request_names.rs`; no code conflict.

## Not blocking → T-0116 (s558-1..4)
- s558-1 Active probe: a member who may preview a loan on someone's behalf can still find the wage by varying the
  amount (outcome flips at the edges). Not a regression (before, he saw the exact share). Card proposed.
- s558-2 A designer condition on the share gives deciders one extra edge via the SKIP row (admin-chosen threshold).
- s558-3 Older requests get their band against the legal 10 %, not the company's limit (display only).
- s558-4 Not checked: nothing compiled or run locally (low memory); screens not seen. Proof = ci-gate at 47d48b7a and
  main CI after the merge.
