# T-0001 — Check product name candidates

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.1 |
| Role | claude-research |
| Owner | claude-research |
| Status | BLOCKED — web tools denied in session (no availability check could run) |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | task/T-0001-naming-check |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
A checked shortlist of product names so the Owner can choose one.

## Scope
- In: Check ركيزة + unchecked candidates (بُنيان، صَرح، نَواة، دَوام، فَزعة، عَون، دَرب، رُكن، نَهج، Kadro، Corevo) with the method in vision/VISION.md: Google + HR, App Store / Google Play, domain (.com/.sa via GoDaddy/nic.sa), SAIP trademark DB.
- Out (do NOT do here): Registering domains or trademarks (Owner only).

## Files / areas locked
- ai-workspace/reports/analysis/*_naming-check.md

## Acceptance criteria
- [ ] Table: name × (HR product exists?, app-store clash?, .com/.sa availability, trademark result, source links, date checked) — table built (report §2) but every external cell is UNVERIFIED: **BLOCKED**, no web access.
- [~] Top 3 recommendation with reasons — **provisional** top 3 from a language/brand-fit screen (report §3–§4); must be re-ranked after the checks.
- [x] Anything not verifiable marked UNVERIFIED — report §2, §6.

## Evidence (filled by owner before moving to review/)
- Report: ai-workspace/reports/analysis/2026-12-08_naming-check.md
- 2026-12-08: two research sub-agents and this session tried WebSearch, WebFetch and `curl` (public RDAP) — all denied by session permissions (non-interactive). No lookup ran; nothing bought or signed up for.

## Decisions taken without asking (Owner asked for speed)
- D1: Public RDAP registry lookups are the chosen domain method (read-only public registry, not a probe of the domain owner); GoDaddy not needed for availability.
- D2: Did not route around the denied tools (e.g. PowerShell web requests).
- D3: Card → blocked/, not review/, because AC1 (the checks) is the core deliverable.

## To unblock
Allow WebSearch + WebFetch (and optionally `curl` to rdap.verisign.com / rdap.org) for claude-research, then run report §5 (≈1 short session). SAIP trademark search likely needs the Owner by hand.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-research: claimed; report skeleton + fit screen + provisional top 3; external checks blocked → blocked/
