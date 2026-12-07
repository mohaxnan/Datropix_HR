# PHASE 6 — CUTOVER AT THE PILOT COMPANY (then first external companies)

> Strategy: ADR-0006 (private). Each module moves only when its comparison report matches and the Owner approves.

> Status: DRAFT · Version 0.1 — 2026-12-07

## Objective
Prove the product with one or two real companies before growing.

## Deliverables (planned)
- Production environment (Saudi region), separate from staging, same CI/CD gate
- Minimal Excel import for initial data (employees, balances, salaries) + summary approved by the company
- Onboarding runbook, support channel, incident process (severity levels, response times)
- PDPL items applied for real customer data (consent, privacy notice, data processing agreement)
- Weekly pilot feedback → backlog cards

## Acceptance gates
- [ ] Each pilot company completes at least one full payroll cycle in the system
- [ ] No open P1 incident; monitoring + alerts live in production
- [ ] Production backup restore verified
- [ ] Owner decides: expand / fix first

## Out of scope
New big features — pilot findings first.
