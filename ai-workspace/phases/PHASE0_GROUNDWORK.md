# PHASE 0 — GROUNDWORK & DECISIONS

> Status: see STATUS.md · Phase owner: claude-orch · Approver: Owner
> Runs IN PARALLEL with Phase 1. Non-code phase.
> Version 1.0 — 2026-12-07

## Objective
Every business, legal and infrastructure decision that would block code or the launch
is researched, decided by the Owner, and recorded — so implementation agents never guess.

## Deliverables

| ID | Deliverable | Output file | Task |
|----|-------------|-------------|------|
| D0.1 | Product name shortlist checked (HR search, app stores, domains, SAIP trademark) | reports/analysis/…_naming-check.md → ADR | T-0001 |
| D0.2 | Cloud provider decision: AWS vs Azure, Saudi region, services available there (DB, S3-compatible storage, KMS, email/SMS) | ADR-0004 | T-0002 |
| D0.3 | Third-party API terms review + lawyer questions (private) | private repo | T-0003 |
| D0.4 | PDPL compliance checklist (consent, retention, data residency, breach notification, data subject rights) | knowledge/pdpl-checklist.md | T-0004 |
| D0.5 | Government integrations research: Mudad, GOSI, Qiwa, Muqeem — access model, APIs, what data fields we must store from day one | knowledge/gov-integrations.md | T-0005 |
| D0.7 | Incumbent-system reference map (private) | private repo | T-0017 |
| D0.6 | Labor-law rules needed for leave & payroll (annual leave, sick leave tiers, end-of-service, GOSI rates, overtime, Ramadan hours) — marked "to verify by expert" | knowledge/saudi-labor-rules.md | T-0006 |

### Blueprint deliverables (added by ADR-0007 — quality first)

| ID | Deliverable | Output | Task |
|----|-------------|--------|------|
| D0.8 | Architecture: system overview, module boundaries, repo structure, extensibility | architecture/*.md | T-0018 |
| D0.9 | Domain model (all entities + relations, multi-tenant, legal entities) | architecture/domain-model.md | T-0019 |
| D0.10 | Build-order map (dependency graph → allowed order) | architecture/build-order.md | T-0020 |
| D0.11 | Module specs for Phases 2–4 | specs/*.md | T-0021 |
| D0.12 | Design-system direction (look & feel, RTL, tokens, references) | architecture/design-system.md | T-0022 |

## Acceptance gates
- [ ] Name chosen by Owner (or explicitly deferred with codename kept)
- [ ] ADR for cloud provider ACCEPTED
- [ ] PDPL checklist + gov-integration notes reviewed by Owner
- [ ] Labor-rules file reviewed; open questions listed for an HR/legal expert
- [ ] Legal questions handed to the Owner for the lawyer
- [ ] BLUEPRINT (D0.8–D0.12) approved by the Owner — this is the gate that unlocks Phase 1 (ADR-0007)

## Rules
- Research outputs must cite sources (URL + date). Anything unverified is marked `UNVERIFIED`.
- Regulations change: every number (rates, day counts) carries its source and date.
- No production code in this phase.

## Out of scope
Code, UI, infrastructure provisioning (that is Phase 1).
