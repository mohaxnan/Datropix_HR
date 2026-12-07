# Naming check — product name candidates (T-0001) — PARTIAL, web checks blocked

> Author: claude-research · Date: 2026-12-08 · Card: tasks/blocked/T-0001_naming-check.md

**Goal (one line):** a checked shortlist of product names so the Owner can choose one.

## 0. Status — read first
In this session every web tool was denied by the session permission settings (WebSearch,
WebFetch, and `curl` to public RDAP registries). **No external check was run.** So every
availability cell below is **UNVERIFIED**. What this report does give:
- the full candidate table, ready to be filled (§2);
- a language/brand-fit screen that needs no web access (§3) — this is analysis, not fact;
- a provisional top 3 (§4), which can change after the checks;
- the exact lookups to run (§5), so the next session (or the Owner by hand) finishes fast.

Nothing was bought, registered or signed up for. No site was probed.

## 1. Already known (from the repo, not re-checked today)
Source: vision/VISION.md §Name (written 2026-12-07).
- كوادر — taken (Kwadr). سند — competitor SANAD HR. Both out.
- ركيزة — "no HR product found"; rakeeza.com / rakeeza.sa availability unconfirmed.

## 2. Candidate table
Legend: UNVERIFIED = not checked (web tools denied). Date checked: — (none today).

| Name | Latin form(s) to check | HR product exists? | App Store / Play clash? | .com | .sa | SAIP trademark | Sources | Date checked |
|------|-----------------------|--------------------|-------------------------|------|-----|----------------|---------|--------------|
| ركيزة | rakeeza, rakiza | No HR product found (VISION.md, 2026-12-07); re-check UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | vision/VISION.md | — |
| بُنيان | bunyan | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| صَرح | sarh, sarhhr | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| نَواة | nawah, nawat | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| دَوام | dawam | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| فَزعة | fazaa | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| عَون | aoun, awn | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| دَرب | darb | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| رُكن | rukn | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| نَهج | nahj | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| Kadro | kadro | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |
| Corevo | corevo | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | UNVERIFIED | — | — |

## 3. Language and brand-fit screen (analysis, no web needed — not a fact check)
Criteria: meaning fits an HR system of record · easy to say and spell in Arabic **and** English ·
one obvious Latin spelling (matters for domains) · distinctive enough to register (very common
words are harder to protect — general trademark principle, to confirm with SAIP practice).

| Name | Meaning | Fit | Latin spelling | Distinctiveness risk | Screen |
|------|---------|-----|----------------|----------------------|--------|
| ركيزة | pillar, foundation | strong | 2+ spellings | medium (common word in business copy) | ✓ |
| بُنيان | structure, building | medium (sounds like construction/real estate) | clear | medium | ~ |
| صَرح | edifice | medium | hard (ص has no English sound) | medium | ✗ |
| نَواة | nucleus, core | strong ("core HR") | 2 spellings | medium | ✓ |
| دَوام | working hours / the workday | very strong | clear | **high** (everyday HR word; likely used by attendance apps) | ~ |
| فَزعة | rushing to help (Gulf) | weak for payroll; informal tone | unclear (fazaa / faz3a) | medium | ✗ |
| عَون | help, aid | medium | 2 spellings, ambiguous | high (very common word) | ~ |
| دَرب | path | weak for HR | clear | high (common in brand names) | ✗ |
| رُكن | corner, pillar | medium | clear but short/ambiguous in English | medium | ~ |
| نَهج | approach, method | medium | hard in English (nahj) | medium | ~ |
| Kadro | Latin play on كادر (staff) | strong | clear | **close to كوادر/Kwadr (taken)** — confusion risk | ~ |
| Corevo | invented ("core" + evolve) | medium | clear | low (invented words register best) | ✓ |

## 4. Provisional top 3 (to re-rank after §5 checks)
1. **نَواة (Nawah)** — "core" matches a core-HR system of record; easy in both languages.
2. **ركيزة (Rakeeza)** — "pillar"; one earlier search found no HR product (VISION.md).
3. **Corevo** — invented word, so the most likely to be free as domain + trademark; works as an
   English/international brand next to an Arabic name.
Watch: **دَوام** has the best HR meaning but the highest clash/registrability risk — keep it only if
§5 comes back clean.

## 5. Lookups to run (next session with web access, or the Owner by hand) — no purchases
For each name, record URL + date in §2:
1. Google: `"<name>" HR`, `"<arabic>" موارد بشرية`, `"<name>" app saudi`.
2. App stores: `site:apps.apple.com "<name>"`, `site:play.google.com "<name>"`.
3. Domains (public registry lookups):
   - .com: `https://rdap.verisign.com/com/v1/domain/<latin>.com` (HTTP 404 = not registered)
   - .sa / .com.sa: whois search on https://nic.sa (Saudi NIC)
4. Trademark: SAIP search portal (https://www.saip.gov.sa → trademark search) — interactive;
   likely needs a person. Also WIPO Global Brand Database: https://branddb.wipo.int (filter SA).

## 6. What I did NOT verify
Everything in §2 except the two VISION.md facts. §3 is my language judgement, not research.
