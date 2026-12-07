# Saudi government HR integrations: Mudad, GOSI, Qiwa, Muqeem (+ Absher Business, National Address)

| Field | Value |
|-------|-------|
| Card | T-0005 (D0.5) |
| Author | claude-research |
| Written | 2026-12-07 |
| Sources checked | 2026-12-07 (all URLs below accessed that day) |
| Status | REVIEW |

**How to read this.** Official sources (government domains) are marked **[OFF]**. Vendor or third-party
sources are marked **[VND]** and show what integrators do, not what the government promises.
Anything I could not confirm is marked **UNVERIFIED**. No public developer documentation was found for
Mudad, GOSI, Qiwa or Muqeem, so every "how to integrate" claim needs confirmation with the operator
before Phase 6A design.

## 0. Sources

| ID | Type | Source | URL | Accessed |
|----|------|--------|-----|----------|
| G1 | [OFF] | HRSD, "Wage Protection File Upload Service" (released 8 Jan 2024) | https://hrsd.gov.sa/en/ministry-services/services/wage-protection-file-upload-service | 2026-12-07 |
| G2 | [OFF] | HRSD/MoL, "WPS Wages File Specification" (PDF, 21 pages, folder dated 2017-06) | https://www.hrsd.gov.sa/sites/default/files/2017-06/WPS%20Wages%20File%20Technical%20Specification.pdf | 2026-12-07 |
| G3 | [VND] | Menaitech, MoU with Mudad (2 Nov 2023) | https://menaitech.com/en/news/integration-of-mudad-platform-services-for-menaitech-ksa-clients | 2026-12-07 |
| G4 | [VND] | ZenHR, Mudad integration (Mudad auto-uploads WPS after payroll transfer) | https://blog.zenhr.com/en/zenhr-mudad-integrations-in-saudi-arabia-for-payroll-management | 2026-12-07 |
| G5 | [VND] | noqta.tn, "Mudad payroll integration developer guide 2026" (no sources cited) | https://noqta.tn/blog/mudad-payroll-integration-saudi-wps-developer-guide-2026 | 2026-12-07 |
| G6 | [VND] | Jisr Help Center, "Configuring of GOSI - Aamaly" (updated 21 Aug 2025) | https://jisr.zendesk.com/hc/en-sa/articles/13786844314897 | 2026-12-07 |
| G7 | [VND] | ZenHR KB, "GOSI Integration" (modified 4 Nov 2024) | https://zenhrsolutions.freshdesk.com/en/support/solutions/articles/43000696295-gosi-integration | 2026-12-07 |
| G8 | [VND] | ZenHR KB, "GOSI Contribution Rates Integration" | https://zenhrsolutions.freshdesk.com/en/support/solutions/articles/43000766003-general-organization-for-social-insurance-gosi-contribution-rates-integration | 2026-12-07 |
| G9 | [OFF] | GOSI Online, "Services for Establishment" (older portal; bulk add/exclude subscriber file) | https://www.gosi.gov.sa/GOSIOnline/Services-for-Establishment&locale=en_US | 2026-12-07 |
| G10 | [VND] | API360 listing, "Mofeed – GOSI Masdr Employment Services" | https://apis.io/providers/api360/ | 2026-12-07 |
| G11 | [OFF] | HRSD, "Contract Management" service (Qiwa) | https://www.hrsd.gov.sa/en/ministry-services/services/%D8%A5%D8%AF%D8%A7%D8%B1%D8%A9-%D8%A7%D9%84%D8%B9%D9%82%D9%88%D8%AF | 2026-12-07 |
| G12 | [OFF] | Qiwa services (business owners) | https://qiwa.sa/en/services?persona=businessowners | 2026-12-07 |
| G13 | [VND] | Sharikat Mubasher, "Takamol Holding launches Tazamon" (3 Sep 2026, LEAP 2026) | https://en.sharikatmubasher.com/media-hub/news/21572384/takamol-holding-launches-tazamon-to-automate-labor-market-procedures | 2026-12-07 |
| G14 | [VND] | noqta.tn, "Qiwa integration HR systems" (author "AI Bot", 9 Aug 2026; not reliable) | https://noqta.tn/blog/qiwa-integration-hr-systems-saudi-nitaqat-2026 | 2026-12-07 |
| G15 | [VND] | Jisr, "Integration with Muqeem" (12 Feb 2023) | https://www.jisr.net/en/product-updates/integration-with-muqeem | 2026-12-07 |
| G16 | [VND] | ZenHR KB, "Integrating with Muqeem - API" (updated 13 Dec 2022) | https://zenhrsolutions.freshdesk.com/en/support/solutions/articles/43000689493-integrating-with-muqeem-api | 2026-12-07 |
| G17 | [VND] | Bayzat Help, "Bayzat - Muqeem Integration". Quoted via search excerpt only; the page returned 404 when fetched | https://help.bayzat.com/en/articles/6960027-bayzat-muqeem-integration | 2026-12-07 |
| G18 | [OFF] | SPL National Address APIs portal | https://api.address.gov.sa/ | 2026-12-07 |
| G19 | [OFF] | SPL, "National Address API" product page | https://splonline.com.sa/en/national-address-api | 2026-12-07 |
| G20 | [OFF] | GASTAT, Saudi Standard Classification of Occupations (التصنيف السعودي الموحد للمهن) | https://stats.gov.sa/en/saudi-standard-classification-of-occupations | 2026-12-07 |
| G21 | [OFF] | HRSD occupation page showing 6-digit codes (e.g., 834301 crane operator) | https://www.hrsd.gov.sa/en/skills-occupations/occupations/plant-and-machine-operators-and-assemblers | 2026-12-07 |
| G22 | [OFF] | SAMA Rulebook, "Implementation of the Commercial Register Law and Trade Names Law" (Unified National Number starting with 7 becomes the sole establishment identifier) | https://rulebook.sama.gov.sa/en/node/10428 | 2026-12-07 |
| G23 | [VND] | Clyde & Co, "Saudi Arabia's new Commercial Registration Law" (CR has no expiry, annual confirmation instead) | https://www.clydeco.com/en/insights/2024/09/saudi-arabia-s-new-commercial-registration-law | 2026-12-07 |
| G24 | [VND] | PaySpace, "GOSI contribution rate increase, Saudi nationals hired from 3 July 2024" | https://support.payspace.com/portal/en/kb/articles/saudi-arabia-gosi-contribution-rate-increase-saudi-nationals-hired-from-3-july-2024 | 2026-12-07 |
| G25 | [VND] | Qoyod, "GOSI contribution wage" (basic + housing; min/max) | https://www.qoyod.com/en/learn/gosi-contribution-wage/ | 2026-12-07 |
| G26 | [VND] | noqta.tn, "Absher Business vs Muqeem eligibility 2026" | https://noqta.tn/en/blog/absher-business-vs-muqeem-saudi-platform-eligibility-2026 | 2026-12-07 |
| G27 | [VND] | Jisr feature pages (Qiwa listed as "coming soon"; GOSI, Mudad, Muqeem integrated) | https://www.jisr.net/en/saudi-compliance-management | 2026-12-07 |

## 1. Summary: real APIs vs portal/file only

| System | Operator | Public self-service API for software vendors? | How vendors actually integrate | Sandbox |
|--------|----------|-----------------------------------------------|--------------------------------|---------|
| **Mudad (مدد)** | Mudad platform under HRSD | **No public API found** | (a) **WPS file upload** in the Mudad Compliance system [G1]. (b) **Partner integration under an agreement/MoU** with Mudad (Menaitech MoU [G3]; ZenHR, Jisr, Qoyod, Bayzat advertise it [G4]). The API itself is not public | UNVERIFIED (none public) |
| **GOSI (التأمينات الاجتماعية)** | GOSI; integration product run by **Masdr (مصدر)**, a GOSI-owned company | **No public API found** | **Masdr "Amaly / أعمالي" HR integration**: the vendor is onboarded, then each establishment connects through the owner or authorized person (national ID + OTP) [G6, G7]. Portal and bulk file on GOSI Online as a fallback [G9] | UNVERIFIED |
| **Qiwa (قوى)** | HRSD, operated by Takamol | **No public API found.** Service channel listed as "web app" [G12] | Web portal. **Tazamon** (Takamol, launched Sep 2026) is described as an ERP ↔ Qiwa/Ajeer/Istiqdam/Musaned connectivity layer [G13]; technical details **UNVERIFIED**. Jisr itself lists Qiwa as "coming soon" [G27] | UNVERIFIED |
| **Muqeem (مقيم)** | Elm, for the Ministry of Interior / Jawazat | **API exists but not self-service**: it is a paid "Indirect API Package" that the establishment buys on Muqeem, choosing an approved integration partner [G16, G17] | Vendor must be an Elm-approved partner. Establishment needs a comprehensive subscription + API package | UNVERIFIED |
| Absher Business (أبشر أعمال) | MOI | No API found | Portal only. Reportedly for sole proprietorships, while companies use Muqeem [G26] (**UNVERIFIED** official rule) | — |
| **National Address (العنوان الوطني)** | SPL (Saudi Post) | **Yes, a real API portal for businesses** with an API key [G18, G19] | Address lookup and verification | Pricing and sandbox UNVERIFIED |

**Bottom line for architecture:** in Phase 6A, design file and portal paths first (WPS file export,
GOSI and Qiwa manual steps with checklists). Treat Masdr/Amaly (GOSI), Mudad partner and Muqeem partner status
as **business-development tracks** (contracts with operators), not engineering tasks. National Address
can be used as a normal API.

## 2. Mudad (مدد)

**What it does for an employer.** Mudad is the payroll and Wage Protection System (WPS, نظام حماية الأجور)
platform. The establishment uploads a monthly wage file. It is checked against GOSI records and the
establishment's compliance rate updates immediately. Owners can justify irregularities [G1]. Mudad
also offers payroll payment through banks (Mudad Business) [G3, G5].

**Integration options**
- **File upload (official):** "uploads are now possible only through the Compliance System on Mudad". Steps: sign up on Mudad, pick the establishment linked to your ID/iqama, Upload Files → choose wage type and month → upload → check Compliance Information. Free, processed immediately [G1].
- **Partner integration:** Menaitech signed a cooperation memorandum with Mudad's CEO (2 Nov 2023) to upload WPS files and transfer salaries from its system [G3]. ZenHR states that Mudad uploads the WPS file automatically after payroll transfers in ZenHR [G4]. G5 says there is no public API and partners get credentials from Mudad's technical team (**UNVERIFIED**, and G5 cites no sources).
- **Certified-vendor requirements:** not published. **UNVERIFIED.** The route seems to be an MoU or agreement with Mudad.

**WPS file format.** The official specification (G2, MoL era, possibly outdated):
- TAB-delimited text (`.txt`/CSV), one language per file, SAR only. The bank processes the file and digitally signs the output, which the establishment uploads to WPS.
- **Header:** establishment bank SARIE ID `[DEST-ID]`, establishment ID at bank `[ESTB-ID]`, establishment bank account `[BANK-ACC]`, currency `[32A-CCY]`, value date `[32A-VAL]` (YYYYMMDD, **Hijri or Gregorian**), total amount `[32A-AMT]`, debit date `[D-DATE]`, unique file reference `[FILE-REF]`, **MoL establishment ID `[MOL-ESTBID]` = labor office + sequential number**.
- **Per-employee row:** net amount `[32B-AMT]`, beneficiary account `[59-ACC]`, beneficiary name `[59-NAME]`, beneficiary bank code `[57-BANK]`, payment description `[70-DET]`, **basic salary `[MOL-BAS]`, housing allowance `[MOL-HAL]`, other earnings `[MOL-OEA]`, deductions `[MOL-DED]`**, **employee government ID (national ID / iqama) `[MOL-ID]`**, plus bank-filled transaction reference, status and date.
- G2 defines "other earnings" as anything other than basic and housing (transport, incentives, bonus, leave encashment) and "deductions" as e.g. GOSI share, unpaid leave, disciplinary deductions, iqama charges, loans.
- **The current Mudad upload template may differ from G2.** Download it from Mudad before building (**UNVERIFIED** current columns).

**Authentication.** Portal: individual login linked to national ID or iqama, then select establishment [G1]. Partner API: **UNVERIFIED**.
**Cost.** WPS upload: free [G1]. Mudad payroll and partner fees: **UNVERIFIED**.
**Deadlines.** Secondary sources conflict (upload window "30 days" vs "by the 10th") → **UNVERIFIED**, to be settled in T-0006.

## 3. GOSI (المؤسسة العامة للتأمينات الاجتماعية)

**What it does for an employer.** Registers the establishment and its contributors (Saudi and non-Saudi),
holds the contributory wage, collects monthly contributions (annuities, SANED unemployment insurance,
occupational hazards), and records joining and leaving. GOSI data feeds WPS compliance in Mudad [G1].

**Integration options**
- **Masdr "Amaly" (أعمالي) integration for HR systems [VND]:** Jisr's help center describes setup under "GOSI - Aamaly". The admin enters the establishment's CR, MOL and GOSI numbers, enters owner or authorized-person details, accepts an agreement, and confirms with an **OTP sent to the owner's/authorized person's mobile**. Activation "should be done ... by using the National Id info. of the owner or the authorized person only". Actions available: update wages, add Saudi employees, complete non-Saudi contributor data, terminate contributors [G6]. ZenHR's GOSI integration is completed "on Masdr", is set up per GOSI branch, and covers add/update/terminate contributors, approving pending non-Saudi contributors and updating salaries [G7]. ZenHR also pulls contribution rates from GOSI [G8].
- **How a vendor becomes an Amaly partner: UNVERIFIED.** Contact Masdr.
- **Portal and file:** GOSI Online offers an establishment file upload to add and exclude subscribers in bulk [G9] (older page; current status **UNVERIFIED**).
- Masdr also sells employment-verification APIs (by national ID or iqama) through marketplaces [G10]. These are not needed for our core product.

**Sandbox.** UNVERIFIED. **Authentication.** Delegated by the establishment owner or authorized person: national ID + OTP [G6]. Vendor-to-Masdr credentials: UNVERIFIED. **Cost.** UNVERIFIED.

**Data GOSI needs (as seen in vendor flows and secondary sources):** national ID or iqama, nationality, joining date, contributory wage, termination date and reason, GOSI establishment/branch number.
- Contributory wage is commonly described as **basic + housing allowance** (housing in kind valued differently), floor SAR 1,500 and cap SAR 45,000 per month [G25]. Not checked against a GOSI official text: **UNVERIFIED**.
- The new Social Insurance Law applies to contributors first registered from **3 July 2024**, with stepped annuity-rate increases. The rate depends on the contributor's registration date [G24], so we must store the **GOSI first-registration date / law regime**. Exact rates belong to T-0006.

## 4. Qiwa (قوى)

**What it does for an employer.** The labor-market platform of HRSD: establishment file, work permits,
Nitaqat (Saudization band), visas, transfers of expatriate workers, certificates (Nationalization,
Wage Protection), and **electronic employment contracts** [G12]. Contract management: the establishment
creates the contract (job title, contract duration, working hours, financial obligations, additional items), and the employee
approves, rejects or asks for an amendment in "Qiwa Afrad". If both agree, the contract is certified by HRSD.
Conditions: the establishment is operating, and the employee has no other valid contract on Qiwa [G11].

**Integration options**
- **Web portal** (official service channel "web app") [G12].
- **Tazamon** (Takamol Holding, launched at LEAP 2026, Sep 2026): "a cloud connectivity layer" that builds "a secure, direct bridge between ERP systems and national business platforms" (Qiwa, Ajeer, Istiqdam, Musaned). The article does not say whether it is an API, who may use it, or what it costs [G13]. **Follow-up: contact Takamol.**
- G14 claims a Qiwa REST API with OAuth 2.0 client credentials, a sandbox, and a Takamol-issued certificate. It is an auto-generated blog with no official reference: **UNVERIFIED, do not plan on it.**
- Jisr, the market leader, still listed Qiwa integration as "coming soon" [G27]. That suggests no open API is available to vendors.

**Sandbox / auth / cost.** UNVERIFIED. Portal login is per individual with establishment delegation (Qiwa "Subscriptions and User Management" exists; content did not load) [G12]. Qiwa establishment subscription fees: UNVERIFIED.

**Data Qiwa needs (contract):** employee ID (national ID/iqama), job title and **occupation code**, contract type and duration, start date, working hours, wage and allowances, work location [G11]. Field-level list **UNVERIFIED** beyond G11.
- Occupation codes follow the **Saudi Standard Classification of Occupations** (based on ISCO-08; 10 major groups, 43 sub-major, 130 minor, 432 units) [G20]. HRSD shows **6-digit** occupation codes [G21].

## 5. Muqeem (مقيم)

**What it does for an employer.** Elm's portal for establishments to manage expatriate residency: issue and renew
iqama, extend or renew passport data, exit/re-entry visas (issue, extend, cancel, reprint), final
exit (issue, cancel), Muqeem reports [G15].

**Integration options**
- **Indirect API Package** bought by the establishment inside Muqeem: Organization Management → Points and Packages → Add New Subscription → "Indirect API Package" → choose the integration partner from a list → subscribe. Muqeem verifies payment and activates it. The vendor then links with the company's Muqeem credentials [G16].
- **Prerequisites:** an active **comprehensive (شامل) Muqeem subscription** [G16, G17], and a Muqeem user with **API permission** granted by the main user [G17].
- **Vendor side:** the vendor must appear in Muqeem's partner list, which requires an agreement with Elm. Process: **UNVERIFIED**.

**Sandbox.** UNVERIFIED. **Authentication.** Establishment's Muqeem credentials + API-permitted user [G16, G17]. Elm-to-vendor credentials: UNVERIFIED.
**Cost.** API package priced as **12-20% of the pro-rata Muqeem subscription** per G17 (search excerpt; the page itself was unavailable): **UNVERIFIED**. Exact prices are shown inside the Muqeem portal [G16].

**Data Muqeem needs:** iqama number, iqama expiry, passport number and expiry, border number for new arrivals (UNVERIFIED as a required input), nationality, visa data (type, duration, travel dates), destination for exit/re-entry.

## 6. Absher Business (أبشر أعمال), optional

Secondary sources say Absher Business serves **sole proprietorships** and companies use Muqeem [G26].
No API found. **Relevance for us: low.** Treat it as a manual channel and do not model anything specific
beyond the residency fields already needed for Muqeem. Official eligibility rule: **UNVERIFIED**.

## 7. National Address (العنوان الوطني), optional but useful

- SPL runs an API portal for government and **businesses** with address search and validation [G18]. Product page: Address API (map-based identification) + Lookups API (regions, cities, districts) [G19].
- Address model: building number, street, district, city, postal code, **additional number**, and the 8-character **short address**. Exact API parameters and pricing: **UNVERIFIED** (only community libraries show the verify call).
- Relevance: the PDPL IR Art 10 lists "the national address" as a data-subject communication channel; contracts and government files carry addresses.

## 8. Fields our employee / contract / payroll model MUST store from day one

Conventions: money in **integer halalas** (QUALITY B); dates stored as Gregorian date + original calendar
flag + Hijri value where the source document is Hijri (T-0012); identifiers stored as **strings**
(leading zeros, fixed lengths). PDPL handling from `pdpl-checklist.md` applies (encryption, masking).

| # | Field | Type | Needed by | Notes |
|---|-------|------|-----------|-------|
| **Establishment (legal entity inside a tenant)** |||||
| 1 | Unified National Number (الرقم الوطني الموحد، 700) | string(10), starts with 7 | Banks, MHRSD, GOSI, Mudad | Becomes the sole establishment identifier under the new Commercial Register Law [G22] |
| 2 | Commercial Registration number (السجل التجاري), legacy | string, nullable | GOSI/Jisr setup screens [G6] | Legacy numbers still appear on older records. CR no longer expires; annual confirmation instead [G23]. Store a confirmation date, not an expiry |
| 3 | MHRSD establishment number (رقم المنشأة في وزارة الموارد البشرية) | string, "labor office–sequence" | WPS header `[MOL-ESTBID]` [G2], Qiwa, Mudad | Keep office and sequence as separate parts plus a display form |
| 4 | GOSI establishment registration number (+ branch) | string | GOSI/Amaly [G6, G7], Mudad matching | Per branch. ZenHR imports require file registration no. = branch [G7] |
| 5 | Muqeem / MOI establishment number | string, nullable | Muqeem | **UNVERIFIED** exact identifier. Nullable until confirmed |
| 6 | Establishment payroll bank account (IBAN) + bank SARIE ID | string(24) + string | WPS header `[BANK-ACC]`, `[DEST-ID]` [G2] | SARIE bank ID table in G2 appendix |
| 7 | Establishment national address | structured (see #16) | Contracts, government files | — |
| **Employee identity** |||||
| 8 | Identity document type | enum: national_id, iqama, border_number, gcc_id, passport | All | Drives validation and which systems apply |
| 9 | National ID / Iqama number (رقم الهوية / رقم الإقامة) | string(10) | WPS `[MOL-ID]` [G2], GOSI, Qiwa, Muqeem | Field-level encryption + masking (PDPL) |
| 10 | Iqama expiry date | date + Hijri value | Muqeem renewals [G15] | Iqama dates are commonly Hijri. Store both, calendar flag = source |
| 11 | Border number (رقم الحدود) | string, nullable | Muqeem (new arrivals before iqama) | UNVERIFIED as a required input. Cheap to keep |
| 12 | Passport number + passport expiry | string + date | Muqeem passport services [G15] | Store the number, not scans (PDPL Art 28) |
| 13 | Nationality | code (ISO 3166 + government code mapping) | GOSI, Qiwa/Nitaqat, Muqeem, WPS deduction rules [G2] | Government code list: UNVERIFIED |
| 14 | Full name Arabic + full name English | string ×2 | WPS `[59-NAME]` (one language per file) [G2], contracts | Store both. WPS needs one language consistently |
| 15 | Date of birth | date + Hijri value | GOSI, Muqeem | Saudis often have Hijri DOB |
| 16 | National address (building no., street, district, city, postal code, additional no., short address) | structured | National Address API [G18, G19]; PDPL IR Art 10 | Validate via SPL API (Phase 7) |
| 17 | Mobile number (Saudi E.164) | string | Qiwa Afrad/SMS contract flow [G11], Absher | Must match the number registered with government services: UNVERIFIED |
| 18 | Gender | enum | GOSI, Qiwa (contracts) | Exact use in Nitaqat weighting: UNVERIFIED. Store because it is on every government record |
| **Contract & position** |||||
| 19 | Occupation code (SSCO) + occupation title | string(6) + string | Qiwa contract and work permit [G20, G21] | Must be a code from the official list. Keep the list as reference data with a version |
| 20 | Job title (Arabic / English, internal) | string ×2 | Qiwa contract [G11] | Separate from the occupation code |
| 21 | Contract type | enum: fixed_term, indefinite (+ part-time / flexible flags) | Qiwa [G11] | Exact Qiwa enum: UNVERIFIED |
| 22 | Contract start date, end date / duration | dates | Qiwa [G11], GOSI joining | — |
| 23 | Working hours per week/day | number | Qiwa contract "working hours" [G11] | — |
| 24 | Qiwa contract reference + authentication status | string + enum (draft, sent, accepted, rejected, amendment_requested) | Qiwa [G11] | Filled manually until an integration exists |
| 25 | Work location / branch → establishment link | FK | GOSI branch [G7], WPS per establishment | — |
| **GOSI** |||||
| 26 | GOSI joining date (this establishment) | date | GOSI [G6] | — |
| 27 | GOSI first-registration date / law regime flag | date + enum (pre_2024_07_03, new_law) | GOSI contribution rates [G24] | Decides rate schedule. Rates in T-0006 |
| 28 | GOSI contributory wage | integer halalas (derived + stored snapshot) | GOSI [G6, G25] | Basic + housing (housing in kind valued differently); floor/cap per G25: **UNVERIFIED** official |
| 29 | Termination date + termination reason code | date + enum | GOSI terminate contributor [G6, G7] | GOSI reason code list: UNVERIFIED |
| **Pay components (per month, per employee)** |||||
| 30 | Basic salary (الراتب الأساسي) | integer halalas | WPS `[MOL-BAS]` [G2], GOSI | Must be separate from allowances |
| 31 | Housing allowance (بدل السكن) + "housing in kind" flag | integer halalas + bool | WPS `[MOL-HAL]` [G2], GOSI wage | Separate component |
| 32 | Other earnings by component (transport, overtime, bonus, leave encashment …) | list of {code, halalas} | WPS `[MOL-OEA]` = sum [G2] | Keep the detail. WPS needs only the sum |
| 33 | Deductions by component (GOSI share, unpaid leave, disciplinary, loans …) | list of {code, halalas} | WPS `[MOL-DED]` = sum [G2] | Keep the detail for payslips and audits |
| 34 | Net pay | integer halalas | WPS `[32B-AMT]` [G2] | Must equal the components. Validate |
| 35 | Employee IBAN | string(24), "SA" + 22 | WPS `[59-ACC]` [G2] | Field-level encryption |
| 36 | Employee bank (SARIE bank code) | string | WPS `[57-BANK]` [G2] | Derivable from IBAN. Store for audit |
| 37 | Pay period + value date + payment description | month + date + string | WPS `[32A-VAL]`, `[70-DET]` [G2] | — |
| 38 | WPS file reference (unique per establishment) + bank status/return per row | string + enum | WPS `[FILE-REF]`, `[TRN-STATUS]` [G2] | Duplicate reference = whole file rejected [G2] |
| **Residency events (expatriates)** |||||
| 39 | Exit/re-entry and final-exit visa records (type, number, issue, expiry, status) | records | Muqeem [G15] | Needed for leave and offboarding flows |
| 40 | Work permit expiry (رخصة العمل) | date | Qiwa (work permits) [G12] | Exact Qiwa field: UNVERIFIED |

**Count: 40 must-store fields** (7 establishment, 11 identity, 7 contract, 4 GOSI, 9 pay, 2 residency).

**Deliberately NOT in the day-one model (PDPL):** religion, criminal record, disability, medical details,
document scans by default. See `pdpl-checklist.md` §7.

## 9. Open items to confirm (before Phase 6A)
1. Mudad: partner program, current upload template columns, upload deadline, cost. Contact Mudad.
2. Masdr/Amaly: vendor onboarding, contract, fees, sandbox, exact API scope.
3. Qiwa/Tazamon: is it open to HR SaaS vendors, which operations it supports, price, sandbox. Contact Takamol.
4. Muqeem: Elm partner onboarding for the "Indirect API Package" list, pricing, sandbox.
5. Government code lists: nationality codes, GOSI termination reasons, Qiwa contract types, SSCO version used by Qiwa.
6. National Address API pricing and terms for SaaS use.
7. Whether any of these operators restrict data storage or require PDPL/NCA attestations from integrators (link to pdpl-checklist §12).

## 10. What I did NOT verify
- No government developer portal or API document was found for Mudad, GOSI, Qiwa or Muqeem. Integration mechanics come from vendor help pages.
- G2 (WPS spec) dates from the MoL era and may not match today's Mudad template.
- GOSI wage floor and cap and the rate schedule were not checked against a GOSI official page.
- Bayzat pages (G17) could not be fetched. The 12-20% API fee comes from a search excerpt.
- mudad.com.sa and muqeem.sa block automated fetching (bot challenge), so their own pages were not read.
