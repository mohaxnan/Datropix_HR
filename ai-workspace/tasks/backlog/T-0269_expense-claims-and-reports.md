# T-0269 — Expense claims and expense reports

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Expenses (reference parity, capture 2026-12-24, round 3) |
| Deliverable | Employees claim expenses with receipts, group them in reports, reviewers decide with the policy result in view |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P3 |
| Size | L (4 slices) |
| Depends on | T-0177 (claim, categories and payment: this card builds on its tables, it does not replace them); T-0268 S1 + S3 (policy check); T-0236 (approval chains); T-0111 (receipt files) |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off on S4 (money) |
| Branch | task/T-0269-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Goal
T-0177 lets one claim be approved and paid with the salary. After this card expenses work the way a finance team expects:
a claim is one receipt, a report groups several claims for one review, reviewers work a queue, the spend policy result
(T-0268) is shown on every claim, and categories carry the account the accountant needs. **Payment stays in T-0177**: this
card hands an approved claim or report to T-0177 and reads its paid state back.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — claims and reports
- Claim: date, category (and sub-category), amount, VAT if any, merchant, note, receipt file. Optional foreign currency
  with the rate used and the amount in the company currency (company switch, off by default).
- Report: a named group of the employee's own claims for one review; a claim belongs to at most one report. Totals and
  claim count on the report.
- States for both: draft → sent → approved / rejected / returned for change → paid (paid is read from T-0177).

### S2 — lists and review
- Three lists: mine, everything I may see (by reach), waiting for my review. Filters on the server: state, category,
  date range, amount range, employee, department.
- Reviewer actions: approve, reject with reason, return for change with a note; bulk approve on chosen rows. Each claim
  shows the T-0268 result (blocked never reaches review; warnings are shown with their message).
- Duplicate hint: same employee, date and amount, or the same receipt file twice.

### S3 — categories and the older single-policy setting
- Company categories with sub-categories, ar / en names and an account code for the accountant (used by T-0267 when
  accounting entries exist). Per-category limit and "receipt required" become T-0268 rules with a migration helper;
  no second limit store.
- Approval chain choice by report amount band uses T-0236 (amount as a routing fact); "approve automatically below N" is
  a chain option there, not here.

### S4 — hand-over to payment
- An approved claim or report is handed to T-0177 as one payable item (in the next pay run or paid outside payroll, as
  T-0177 decides). The claim shows where it is: approved, in the pay of a month, paid on a date.
- Reading receipts by machine is a later option (needs a document-reading service: Owner decision, not here).

## Scope
- In: the four slices.
- Out (do NOT do here): paying, entering the pay run, marking paid (T-0177); the rules engine (T-0268); company cards;
  work cash advances and their settlement against claims (later card); machine reading of receipts; supplier invoices (T-0272).

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/expenses/**` (created by T-0177; this card extends it), the expense routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/expenses/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: a claim cannot sit in two reports; report totals equal the sum of their claims to the halala (test).
- [ ] S1: a foreign-currency claim stores the rate and both amounts; switching the company option off hides the field and keeps old values.
- [ ] S2: a reviewer sees only claims within his reach; a blocked claim never reaches the review list; a warning is visible on the claim.
- [ ] S3: per-category limits are evaluated by T-0268 only (test proves no second check path).
- [ ] S4: an approved report is handed to T-0177 once, also with jobs retried; the paid state comes back from T-0177.
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read (new spend areas). Nothing built or run.
