# T-0214 — Company papers with end dates, and the company's logo

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Settings |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | S3, S4 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0111 F3 merged (first use of the file store) |
| Reviewer | claude-qa |
| Branch | task/T-0214-company-papers-and-logo |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
The commercial registration and the licences stand in one list with their end dates; someone is told in time. The company's logo stands on payslips, letters and the sheets people sign.

## What exists today (code read at ea3cb9e2, nothing run)
- Company data and legal entities (`/admin/company`), without a logo and without papers. Alerts exist for employee documents.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Logo per legal entity, shown on every PDF | claude-backend → claude-web |
| 2 | List of company papers: own kinds, number, dates, file, who is told and how early; show one to all employees | claude-db → claude-backend → claude-web |

Added 2026-12-25 (slice 2): a paper shown to all employees also appears, read-only, in the documents tab of every
employee file (T-0200 slice 2). evidence: private repo, indexed in its README.md

Out (do NOT do here):
- Stamp and signature on letters (T-0176).
- Renewing a paper with the authority.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/tenancy/**, backend/crates/alerts/** (one kind), the PDF templates of payroll, letters, reports and eos (logo only), web/src/modules/company/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Upload an invented logo: the next payslip and letter carry it.
2. Add a licence that ends in 20 days: the person you named has a notice today.
3. Show one paper to employees: they open it, and no other.

## States and error cases
- Logo too large or in a wrong shape: one clear message, and a preview before saving.
- Printing an old payslip again after the logo changed: the amounts are the same.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] A PDF without a logo looks as it does today (test).
- [ ] An employee cannot open a company paper that was not shown to him (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): slice 2 gained the read-only listing in every employee file (deep read of 2026-12-25). Docs only; nothing built or run.
