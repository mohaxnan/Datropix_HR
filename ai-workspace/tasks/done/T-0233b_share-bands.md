# T-0233b — The share of the wage as a band for readers without the payroll right

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Jisr parity (loans) |
| Deliverable | slice b of T-0233 (claude-security s553-1) |
| Role | claude-backend (server, contract, client; web part small) |
| Owner | claude-backend |
| Status | DONE (2026-12-19, #558 merged) |
| Priority | P2 |
| Depends on | T-0233 (DONE, PR #553) |
| Reviewer | claude-security (one round, FAST LANE) |
| Branch | task/T-0233b-share-bands |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / — |

## Goal
s553-1: for a reader without the payroll read right, the exact share plus the instalment gives the wage back almost
exactly (when he has no other loan that month); the same gap was in the approval request facts since T-0154.
Owner decision (2026-12-19): such readers see the share as a RANGE; the employee himself and readers with the payroll
read right on him keep the exact figures.

## The bands and why (server: `approvals::money::ShareBand`)
| Band | Share | What a reader can say of the wage W from the instalment I |
|------|-------|-----------------------------------------------------------|
| `WITHIN_LIMIT` | ≤ the company's limit L (at most 10 %, Art. 92(1)) | W ≥ I / L — a lower bound only |
| `ABOVE_LIMIT` | L < share ≤ 20 % | I/0.20 ≤ W < I/L — e.g. 5×…10× the instalment (factor 2 at L = 10 %, more at a lower L) |
| `UP_TO_A_THIRD` | 20 % < share ≤ ⅓ | 3×…5× the instalment (factor 1.67) |
| `ABOVE_A_THIRD` | > ⅓ (Art. 93 caps all deductions at a half) | W < 3 I — an upper bound only |

- The first edge is the company's own limit, so "above the limit or not" stays readable (it is what the consent turns on).
- The other edges are fixed shares (20 %, a third), never amounts: every wage inside a band gives the same answer,
  so two wages in one band cannot be told apart (tested). The narrowest band still spans a factor of 1.6 in wage.
- Fewer, wider bands would hide more but lose "how far above the limit"; more bands would narrow the wage. Four is the
  Owner's example, with the edges moved to the company's limit and to Art. 93's world (a third, a half).
- Conditions in the request designer still compare the exact `installment_share_bp` on the server: the stored facts do
  not change, only what a reader is shown.

## Where it applies (each: exact only for the employee and `payroll.run.read` covering him; else the band)
- Consent question and saved answers (`figures.share_bp` null + `share_band`), consent check on loan page / list /
  request reply / missing-consent list (`check.share_bp` null + `share_band`).
- Loan request preview (`installment_share_bp` null + `installment_share_band`; INSTALLMENT_SHARE line: `actual` null +
  `band`; MAX_WAGE_MULTIPLE: `limit` null — it is a multiple of the wage) and the reschedule preview.
- Approval requests (the T-0154 path): loans now also send `installment_share_band`; `approvals::shares::band` removes
  `installment_share_bp` for such readers in get, inbox, my requests, decide / cancel / resubmit replies, stand-in
  replies. A request sent before this has no band fact: it is added at read time against the legal limit (10 %).
  Non-parties without `loans.loan.read` keep getting no share at all (T-0206 `withhold_pay`, band included).
- Notifications: none carries a share (checked `NotificationParams`), nothing to change. Task briefs (T-0230) show
  no loan facts. The printed request shows what the reader was given (band words added for print).
- Web: band words (Arabic first) where the percentage was shown: consent note, missing-consent list, answers,
  consent page, reschedule check, approval request facts.

## Files / areas locked
- backend/crates/approvals/src/{money,shares,requests,stand_in,request_names,lib}.rs
- backend/crates/loans/{Cargo.toml,src/consent.rs,src/consent_answer.rs,src/loans.rs,src/policy.rs,src/lifecycle.rs}
- backend/crates/reports/src/request_words.rs
- backend/crates/eos/tests/loans_lifecycle_db.rs, backend/bins/api/tests/{loan_consent_api,permission_matrix}.rs
- contracts/openapi.yaml, packages/api-client/src/**
- web/src/modules/loans/{LoanConsent,MissingConsent,ConsentAnswers,ConsentPage,ReschedulePlan}.tsx,
  web/src/modules/approvals/{requestFacts.ts,sentFor.test.tsx}, web/src/mocks/{loansConsent,loansRules}.ts,
  packages/i18n/locales/{ar,en}/{loans,approvals}.json
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (s553-1)

## Acceptance criteria
- [x] Each step kind (direct manager, head of department, role "finance", named person) without the payroll right
      sees only the band (consent question, consent check, approval request, inbox row); with it, the exact figure.
- [x] Employee and HR with payroll read: exact. HR with only `loans.loan.read`: band.
- [x] Two wages in one band (5,000.00 and 6,000.00, same loan) look identical to such a reader (question, check,
      request facts); with the payroll right they differ (2000 / 1667 bp).
- [x] Conditions keep the exact share (stored facts unchanged).
- [x] CI green (ci-gate at 47d48b7a).

## Open points
- The request form of a new loan for HR on behalf without payroll read shows no share line (it read `actual`); the
  consent note on the loan and the approval facts show the band. Small, left as is.
- The per-step designer setting of T-0233 stays open.

## Evidence
- See Log / PR.

## Log
- 2026-12-19 claude-backend: written from claude-orch's brief after #553 merged.
- 2026-12-19 claude-security: APPROVE (fast lane) at 47d48b7a, review `reports/security/2026-12-19_PR558-T-0233b-share-bands-review.md`;
  backlog s558-1..4 (s558-1: preview on behalf still allows an active probe — card proposed). Merged locally --no-ff
  (noreply identity) onto origin/main 62f7a1bb; no code conflict.
