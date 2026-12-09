# T-0001 — Check product name candidates

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.1 |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | task/T-0001-naming-check (PR #8) |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
A checked shortlist of product names so the Owner can choose one.

## Scope
- In: Check ركيزة + unchecked candidates (بُنيان، صَرح، نَواة، دَوام، فَزعة، عَون، دَرب، رُكن، نَهج، Kadro، Corevo) with the method in vision/VISION.md: Google + HR, App Store / Google Play, domain (.com/.sa via GoDaddy/nic.sa), SAIP trademark DB.
- Out (do NOT do here): Registering domains or trademarks (Owner only).

## Files / areas locked
- ai-workspace/reports/analysis/*_naming-check.md

## Acceptance criteria
- [x] Table: name × (HR product exists?, app-store clash?, .com/.sa availability, trademark result, source links, date checked) — report §1, all 12 names, accessed 2026-12-08. .com from the official Verisign RDAP registry; HR/app clash from web search with links. **.sa and SAIP = UNVERIFIED** (interactive forms; not submitted per "public pages only") → Owner to-do §5.
- [x] Top 3 recommendation with reasons — report §3: ركيزة, نَواة, Corevo; drops/downgrades with reasons.
- [x] Anything not verifiable marked UNVERIFIED — report §0, §1, §6.

## Evidence (filled by owner before moving to review/)
- Report: ai-workspace/reports/analysis/2026-12-08_naming-check.md
- RDAP .com (22 lookups, 2026-12-08): registered — rakeeza(2020), rakiza(2007), bunyan(1997), sarhhr(2026-11-02), nawah(2001), nawaah(2022), getnawah(2026-09-17), dawam(2006), dawamhr(2026-09-11), fazaa(2000), aoun(2002), darb(2000), rukn(2005), nahj(2002), kadro(1999), corevo(2011), getcorevo(2026-02-20); 404 not registered — nawahhr, corevohr, rakeezahr, getrakeeza, rakeeza-hr.
- IANA RDAP bootstrap (publication 2026-12-02): no "sa" entry → .sa has no RDAP; nic.sa offers only the secure.nic.sa/whois form.
- Clashes found: Dawmt/Dawammy (دوام), CADRO HRMS (Kadro), Fazaa UAE (فزعة), Nawa HR iOS app (near-clash for نواة). Links in report §1.
- Nothing bought, registered, signed up for, or submitted. No third-party system probed beyond public registry/search pages.

## Decisions taken without asking (Owner asked for speed)
- D1: Verisign RDAP is the .com method (official registry, read-only).
- D2: .sa WHOIS form and SAIP search not submitted → Owner to-do (report §5).
- D3: Suffix variants checked for the top 3 only.
- D4: Card → review/ (not blocked/): the remaining items are two manual Owner look-ups, not research.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-research: claimed; report skeleton + fit screen + provisional top 3; external checks blocked → blocked/
- 2026-12-08 claude-research (web access granted): back to active/; ran web + app-store searches and RDAP .com lookups; re-ranked top 3; card to review/

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
