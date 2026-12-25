# T-0272 — Supplier invoices

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24, round 3) |
| Deliverable | Supplier invoices are received, checked for duplicates, approved through a chain, marked paid and handed to accounting |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | **WAITING OWNER DECISION** — does supplier invoice handling belong in an HR product? (recommended: not now; keep the card so the shape is known) |
| Priority | P3 |
| Size | L (4 slices) |
| Depends on | Owner decision above; T-0236 (approval chains); T-0111 (files); T-0267 (accounting entries) for S4 |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off on S3 (money) |
| Branch | task/T-0272-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Why it waits
This is accounts-payable work, not people work. It fits a product that already holds the approval engine, files and
accounting entries, but it widens the product beyond HR and brings finance users who are not HR. The Owner decides
whether it is in scope. Nobody claims this card before that decision is written in STATUS.md.

## Goal
Finance uploads a supplier invoice; the system reads the main facts, flags a likely duplicate, routes it through the
company's approval chain, records the payment and hands it to the accounting entries. Nothing is paid by the product.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — intake
- Upload a file (PDF or image) or enter by hand: supplier (company catalogue), invoice number, dates (issue, due),
  amount before VAT, VAT, total, currency, cost centre, description, attachments.
- Machine reading of the file is optional and later (needs a document-reading service: Owner decision); the form works
  without it.
- Duplicate check on supplier + invoice number, and on supplier + amount + date; a side-by-side compare page lets the
  user confirm "not a duplicate" or discard.

### S2 — approval
- The invoice is a request kind of T-0236: approve, reject with reason, send back for change, remind the current
  approver. States: draft → sent → in approval → approved / rejected / returned → paid → sent to accounting, plus
  cancelled; each change audited.

### S3 — mark paid
- Record the payment outside the product: date, method, reference, amount (partial payments allowed; the open amount is
  shown). Its own right, separate from approving.

### S4 — hand-over to accounting
- An approved or paid invoice produces an entry through T-0267 (payable, expense, VAT lines); a failed export can be
  retried and shows why it failed.

## Scope
- In: the four slices, only after the Owner says yes.
- Out (do NOT do here): paying suppliers through any bank or payment provider; government bill payments (Owner decision
  row in STATUS.md); purchase orders; supplier portal.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/supplier_invoices/**` (new), its routes under `backend/bins/api/src/routes/`, `backend/crates/approvals/src/templates.rs` (one request kind)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/invoices/**` (new), `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, mocks and i18n files

## Acceptance criteria
- [ ] The Owner decision is recorded in STATUS.md before the card is claimed.
- [ ] S1: the same supplier and invoice number twice is flagged; "not a duplicate" is audited with the user.
- [ ] S2: each chain action works and is audited; a returned invoice can be edited and sent again.
- [ ] S3: two partial payments add up; paying more than the total is refused; amounts in halalas.
- [ ] S4: the entry balances (debit = credit) and is produced once, also with jobs retried.
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read; waits for the Owner's scope decision. Nothing built or run.
