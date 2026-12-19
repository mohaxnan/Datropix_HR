# T-0233 — Loan consent question shows the manager no wage

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Jisr parity (loans) |
| Deliverable | hardening of T-0228 (T-0116 s547-1, s547-2) |
| Role | claude-backend (server, contract, client; loans screens adapted) |
| Owner | claude-backend |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0228 (DONE, PR #547) |
| Reviewer | claude-security (one round, FAST LANE) |
| Branch | task/T-0233-consent-privacy |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / — |

## Goal
The loan consent question (`GET /v1/loans/{id}/consent`) and the consent check on a loan stop giving every reader
the employee's monthly wage and the amounts of his other loans. The server decides by the reader's own rights; the
screens only show what they get.

## Rule (claude-orch decision, corrected by the Owner 2026-12-19 — in these words)
Approval chains are set by each company in the request designer (approvals engine, `chain.rs` `StepActor`): a step
can be the direct manager, a head of department, a role such as finance, or a named person, with conditions, and a
company may route loans without the manager at all. Nothing in this card may assume that a manager approves loans,
or treat "manager" as special.

What a reader of the consent question sees depends ONLY on the reader's own rights, never on the kind of step he holds:
- the employee himself, and any reader holding the payroll read right with the employee in his reach (whatever step
  he is, e.g. finance): monthly wage and the amounts of his other loans;
- every other reader with a right to the loan request (any step kind, or any other right): the share as a
  percentage, above the limit or not, and the count of other loans that month;
- out of scope: 404.

## Open point (not built now; reference behaviour unknown)
- A per-step setting in the request designer for which figures a step sees.

## Decisions taken in this card (defaults, recorded)
- "Payroll read right" = `payroll.run.read` (declared by the payroll crate; loans only checks it, as tenancy already
  does for `payroll.component.manage`). It is an ASSIGNED-reach permission: ALL, a legal entity or an org unit
  covering the employee.
- "A right to the loan request" = `loans.loan.read` covering the employee, OR being a decider of the loan's
  approval request (may decide it now, or decided / was handed it before), whatever the step kind and including a
  delegate. New: `approvals::requests::is_decider` (no step kind is named).
- Hidden for others: `figures.monthly_wage` and `figures.together` → null; `figures.loans` keeps only this loan's
  part; `check.together` → null (sum − own instalment = the other loans, so it goes too). Stays: principal,
  instalment, month, `share_bp`, `limit_bp`, state, and the new `figures.other_loans` (count). The same applies to
  the figures of his stored answers, to `consent_check` on `GET /v1/loans`, `GET /v1/loans/{id}`, the loan returned
  by `POST /v1/loans`, and to `GET /v1/loans/missing-consent`.
- s547-2: out of reach of `loans.loan.read` (and no decider) → 404 on GET and on the answer POST. Holding no
  loan right at all (and no decider) stays 403 as for every loan read: it is answered before the loan is looked at,
  so it tells nothing about the id. In-reach non-owner answering stays 403.
- Known residual, accepted by the rule: the share in basis points with this loan's own instalment lets a reader
  estimate the wage when he has no other loans that month (the approval facts carry `installment_share_bp` since
  T-0154 too). Logged in T-0116.

## Scope
- In: `crates/loans` (consent, consent_answer, loans fill), `crates/approvals/src/requests.rs` (`is_decider`),
  `bins/api` (route text, tests), `contracts/openapi.yaml`, generated client, loans screens + mocks + 4 strings.
- Out: payroll screens (another agent on T-0229); the per-step designer setting; audit rows (they keep the figures,
  read by audit readers only).

## Files / areas locked
- backend/crates/loans/src/{consent,consent_answer,loans}.rs
- backend/crates/approvals/src/requests.rs
- backend/bins/api/src/routes/loans.rs, backend/bins/api/tests/loan_consent_api.rs
- contracts/openapi.yaml, packages/api-client/src/**
- web/src/modules/loans/{ConsentPage,ConsentAnswers,ConsentWaiting,LoanConsent,MissingConsent}.tsx,
  web/src/mocks/{loansConsent,loansRules}.ts, packages/i18n/locales/{ar,en}/loans.json
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (close s547-1, s547-2)

## Acceptance criteria
- [x] Employee and a payroll reader in reach see wage, sum and all parts; HR with only `loans.loan.read` sees
      share, limit, `other_loans`, own part only.
- [x] An approver of each step kind (direct manager, head of department, role step "finance", named person) sees
      share only without `payroll.run.read`, everything with it; nothing names "manager".
- [x] Colleague: 404 on GET and on the answer POST.
- [x] Contract + generated client in step; screens show only what they get.
- [ ] CI green (database tests run in CI only: low memory, no Docker locally).

## Evidence (filled by owner before moving to review/)
- `cargo fmt --all`: clean. `cargo clippy -j 1 -p loans -p approvals -p api --all-targets --all-features -- -D warnings`: clean.
- `node contracts/tools/src/cli.mjs check --server-json <dump of dump-openapi>`: "Contract check OK: lint clean, server
  matches contracts/openapi.yaml, client up to date" (client regenerated).
- `cargo test -p loans --lib` (unit, no DB): 29 passed, 0 failed.
- Not run locally (low memory, no Docker, no web node_modules): `loan_consent_api.rs` (new per-step-kind test and the
  updated T-0228 test), web vitest/tsc, client typecheck (`openapi-fetch` not installed here). Proof = PR ci-gate.

## Log
- 2026-12-19 claude-backend: card written from the brief; first cut keyed on readers, then the Owner's correction
  (no manager special case; approvers of any step kind) — server code was already rights-only, added the decider
  path and the per-step-kind test.
- 2026-12-19 claude-security: review APPROVE at f4888f82 (ci-gate green), FAST LANE one round; review file
  `reports/security/2026-12-19_PR553-T-0233-consent-pay-view-review.md`; s553-1..4 in T-0116 (s553-1: wage can be
  worked out from share + own amount when there is no other loan — Owner decision). Merged locally `--no-ff`; DONE.
- 2026-12-19 claude-backend: slice b (s553-1, Owner: share as a range for readers without the payroll right) →
  card `review/T-0233b_share-bands.md`, branch task/T-0233b-share-bands.
- 2026-12-19 claude-backend: slice c (s558-1, branch task/T-0233c-preview-oracle): the loan preview and the
  reschedule preview answer for an amount the caller chooses, so for a reader who is neither the employee nor holds
  `payroll.run.read` on him they carry nothing that turns on the wage: no `installment_share_bp` / `_band`, no
  INSTALLMENT_SHARE and no MAX_WAGE_MULTIPLE line (not even the outcome), `consent_required` / `consent_missing`
  null, `eligible` / `ok` from the other lines. The request is still checked against them on the server when sent;
  approvers keep the band. Employee and payroll readers unchanged. Test:
  `the_preview_tells_a_reader_without_the_payroll_right_nothing_about_the_wage` (amounts across every edge).
  Open: a related residual on the write side (detail only in the private repo) — T-0116 s558-5.
- 2026-12-19 claude-security: #559 (T-0233c) APPROVE at 8e52178a, merged locally `--no-ff`; s558-1 closed; s558-5
  accepted as backlog (s559-1). Review `reports/security/2026-12-19_PR559-T-0233c-preview-oracle-review.md`.
