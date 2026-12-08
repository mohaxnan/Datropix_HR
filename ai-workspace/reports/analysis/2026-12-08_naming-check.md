# Naming check — product name candidates (T-0001)

> Author: claude-research · Date: 2026-12-08 · Card: tasks/review/T-0001_naming-check.md
> First pass (same day, earlier session) had no web access; this version adds the real web checks.

**Goal (one line):** a checked shortlist of product names so the Owner can choose one.

## 0. Method and limits — read first
All checks on **2026-12-08**, public pages only. Nothing was bought, registered, signed up for, or submitted.

| Check | How | Result quality |
|-------|-----|----------------|
| HR product exists? | Web search per name: Latin name + "HR"/"app"/"Saudi", and Arabic name + موارد بشرية | Good signal, not proof (the search engine is US-based; small Arabic products can be missed) |
| App Store / Play clash | Web search restricted to app-store results (apps.apple.com, play.google.com) | Same limit as above |
| .com | **Verisign RDAP** (official .com registry, read-only): `https://rdap.verisign.com/com/v1/domain/<name>.com`. Record = registered (creation date shown); HTTP 404 = not registered on 2026-12-08 | **Authoritative** for that day. "Not registered" ≠ guaranteed purchasable later |
| .sa | IANA RDAP bootstrap (`https://data.iana.org/rdap/dns.json`, publication 2026-12-02) has **no RDAP service for .sa**. Saudi NIC offers only an interactive WHOIS form at `https://secure.nic.sa/whois` (seen on https://nic.sa) | **UNVERIFIED** — form not submitted (no form submissions rule). Owner: 1 minute by hand, list in §5 |
| Trademark (SAIP) | SAIP search is an interactive e-service (current platform reported as eservices.saip.gov.sa; legacy tm.saip.gov.sa; a new search tool reported Feb 2026 — [WTR](https://www.worldtrademarkreview.com/regions/saudi-arabia?page=1), [analytix.sa guide](https://analytix.sa/?p=24891); not confirmed on SAIP's own site) | **UNVERIFIED** for every name — needs a person (Owner or a trademark agent). WIPO Brand DB (branddb.wipo.int, filter SA) is also interactive |

## 1. Results table (accessed 2026-12-08)

`.com` column: "taken (YYYY)" = registered, creation year from RDAP. Variants checked in brackets.

| Name | HR product / app found? | .com (RDAP) | .sa | SAIP TM | Key sources |
|------|-------------------------|-------------|-----|---------|-------------|
| **ركيزة / Rakeeza** | **None found** (English + Arabic searches). A Google Play developer "Rakeeza digital solutions" (1 app, 100+ installs, app/sector not visible) — UNVERIFIED what it is | rakeeza.com taken (2020) · rakiza.com taken (2007) · **rakeezahr.com free** · **getrakeeza.com free** · **rakeeza-hr.com free** | UNVERIFIED | UNVERIFIED | [AppBrain dev page](https://www.appbrain.com/dev/Rakeeza+digital+solutions/) · RDAP |
| **نَواة / Nawah** | **Near clash**: "Nawa HR" iOS app (attendance, leave, approvals; developer Mohamed Elblasy; no ratings yet). Also "Nawras HR" (Obeikan) | nawah.com taken (2001) · nawaah.com taken (2022) · getnawah.com taken (**Sep 2026**, on client hold) · **nawahhr.com free** | UNVERIFIED | UNVERIFIED | [Nawa HR](https://apps.apple.com/mx/app/nawa-hr/id6740435915) · [Nawras HR](https://apps.apple.com/us/app/id1664797193) · RDAP |
| **Corevo** | No HR product found. Non-HR companies use the name: Corevo Software (SharePoint, owned by Optimus BT), Corevo IT (US managed IT) | corevo.com taken (2011) · getcorevo.com taken (**Feb 2026**) · **corevohr.com free** | UNVERIFIED | UNVERIFIED | [ithistory](https://www.ithistory.org/db/companies/corevo-software) · [vaia](https://talents.vaia.com/companies/corevo-it/) · RDAP |
| بُنيان / Bunyan | None found | bunyan.com taken (1997) | UNVERIFIED | UNVERIFIED | RDAP |
| صَرح / Sarh | None found in search, **but sarhhr.com registered 2026-11-02** (someone may be building an HR brand with this name) | sarhhr.com taken (2026) | UNVERIFIED | UNVERIFIED | RDAP |
| دَوام / Dawam | **Crowded**: Dawmt / داومت (Riyadh HR + attendance, since 2019), Dawammy / دوامي (attendance), Dawamk, Dawamix apps | dawam.com taken (2006) · dawamhr.com taken (**Sep 2026**) | UNVERIFIED | UNVERIFIED | [Dawmt](https://apps.apple.com/us/app/dawmt/id1497531083) · [LinkedIn](https://linkedin.com/company/dawmt) · [Dawammy](https://apps.apple.com/us/app/id1458275875) · RDAP |
| فَزعة / Fazaa | **Clash**: Fazaa (UAE government-employee discount program, app by Fazaa LLC); "Fazah / فزعة" transport app | fazaa.com taken (2000) | UNVERIFIED | UNVERIFIED | [Fazaa](https://apps.apple.com/app/id1049790992) · [Fazah](https://apps.apple.com/ca/app/fazah/id1558104032) · RDAP |
| عَون / Aoun, Awn | None found | aoun.com taken (2002) | UNVERIFIED | UNVERIFIED | RDAP |
| دَرب / Darb | None found | darb.com taken (2000) | UNVERIFIED | UNVERIFIED | RDAP |
| رُكن / Rukn | None found | rukn.com taken (2005) | UNVERIFIED | UNVERIFIED | RDAP |
| نَهج / Nahj | None found | nahj.com taken (2002) | UNVERIFIED | UNVERIFIED | RDAP |
| Kadro | **Clash**: "CADRO HRMS" (HR software on Capterra/Product Hunt) — same sound; plus كوادر/Kwadr (taken, VISION.md) | kadro.com taken (1999) | UNVERIFIED | UNVERIFIED | [Capterra](https://www.capterra.com/p/10043787/CADRO-HRMS/) · [Kwadr iOS](https://apps.apple.com/us/app/kwadr/id6627344166) · RDAP |

Every exact-name .com is taken. That is normal for short Arabic words; the plan must be a **suffix/prefix .com** (`<name>hr.com`, `get<name>.com`) plus `.sa` / `.com.sa`.

## 2. Language and brand-fit screen (analysis, not a fact check — unchanged from first pass)

| Name | Meaning | Fit | Latin spelling | Distinctiveness risk |
|------|---------|-----|----------------|----------------------|
| ركيزة | pillar, foundation | strong | 2+ spellings | medium |
| بُنيان | structure | medium (construction feel) | clear | medium |
| صَرح | edifice | medium | hard | medium |
| نَواة | nucleus, core | strong ("core HR") | 2 spellings | medium |
| دَوام | the workday | very strong | clear | high |
| فَزعة | rushing to help | weak for payroll | unclear | medium |
| عَون | help | medium | ambiguous | high |
| دَرب | path | weak | clear | high |
| رُكن | corner, pillar | medium | short/ambiguous | medium |
| نَهج | approach | medium | hard | medium |
| Kadro | play on كادر | strong | clear | high (Kwadr, CADRO) |
| Corevo | invented | medium | clear | low |

## 3. Recommendation — top 3 (re-ranked after the checks)
1. **ركيزة (Rakeeza)** — no HR product or app found in either language; strong meaning; three clean .com
   variants free today (rakeezahr.com, getrakeeza.com, rakeeza-hr.com). Open: what the "Rakeeza digital
   solutions" Play developer publishes; .sa; SAIP.
2. **نَواة (Nawah)** — best "core HR" meaning, nawahhr.com free, **but** a small HR app "Nawa HR" exists
   (one letter apart). Confusion risk in app stores; a trademark agent should judge it. Also someone
   registered getnawah.com in Sep 2026.
3. **Corevo** — invented, so the strongest for trademark; only non-HR users of the name found; corevohr.com
   free. Weaker in Arabic (needs an Arabic companion name). getcorevo.com registered Feb 2026 by someone.

**Drop:** دَوام (crowded: Dawmt, Dawammy, dawamhr.com taken Sep 2026), Kadro (CADRO HRMS + Kwadr), فَزعة
(Fazaa UAE program). **Downgrade:** صَرح (sarhhr.com registered Nov 2026 — possible new HR entrant).
Others (بُنيان، عَون، دَرب، رُكن، نَهج): no clash found but weaker fit (§2).

## 4. Decisions taken without asking (Owner asked for speed)
- D1: Verisign RDAP = the .com availability method (official registry, read-only). No GoDaddy/registrar sites used.
- D2: .sa WHOIS form and SAIP search were **not submitted** (rule: read public pages only, no form submissions) → left for the Owner.
- D3: Checked suffix variants only for the top 3 candidates.

## 5. Owner to-do before choosing (≈10 minutes, by hand, no purchase needed)
1. https://secure.nic.sa/whois → `rakeeza.sa`, `rakeeza.com.sa`, `nawah.sa`, `nawah.com.sa`, `corevo.sa`.
2. SAIP trademark search (eservices.saip.gov.sa) → ركيزة / Rakeeza, نواة / Nawah, Corevo in class **9** (software)
   and **42** (SaaS) — classes per the Nice classification commonly used for software (UNVERIFIED for SAIP practice; a trademark agent confirms).
3. Optional: open the Play developer page "Rakeeza digital solutions" to see what its app is.
4. Domains are not reserved by this check: if the Owner picks a name, register the free .com variant and the .sa promptly.

## 6. What I did NOT verify
- .sa / .com.sa availability (no RDAP; form not submitted).
- Any SAIP or WIPO trademark record.
- Small Arabic-only products the search engine may not index; Huawei AppGallery and Saudi-only stores.
- Who owns the recently registered domains (sarhhr.com, dawamhr.com, getnawah.com, getcorevo.com) — not looked up (owner data is personal/irrelevant).
